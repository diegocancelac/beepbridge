//! The typing thread: one scan at a time, with the safety checks of SPEC P6 and the ledger
//! writes of SPEC §6.5 around each injection.
//!
//! Order for every scan: checks → ledger `typing` (durable) → inject → ledger `typed`,
//! `failed` or `uncertain`. A refused scan is guaranteed untyped and can be handed back as
//! `deferred`.
//!
//! Where the backend watches focus, the focused window is read again before every character
//! and key. Nothing is sent while it is not the expected one, and typing stops if it does not
//! become it again within [`FOCUS_GRACE`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bb_core::ident::DeviceId;
use bb_core::msg::{Reason, Status};
use bb_inject::{Action, BackendKind, InjectError, Injector, MAC_UNITS_PER_EVENT, Unavailable};
use tokio::sync::mpsc::UnboundedSender;

use crate::ledger::Ledger;
use crate::localtime::{self, Offset};
use crate::render::Rendered;

/// How long to wait for physical modifier keys to be released (SPEC §7).
pub const MODIFIER_WAIT: Duration = Duration::from_secs(2);

/// How long a focus read that is not the expected window is given to become it: a window
/// being activated, or an application slow to answer, is not a change of window.
pub const FOCUS_GRACE: Duration = Duration::from_millis(150);
const FOCUS_REREAD: Duration = Duration::from_millis(5);

#[derive(Debug, Default)]
enum ScanStart {
    #[default]
    Pending,
    Stopped(Reason),
    Typing,
}

/// Serializes a stop request with the durable transition to `typing`.
#[derive(Debug, Default)]
pub(crate) struct ScanControl(Mutex<ScanStart>);

impl ScanControl {
    pub fn stop(&self, reason: Reason) -> bool {
        let mut start = self.0.lock().unwrap_or_else(|e| e.into_inner());
        match *start {
            ScanStart::Pending => *start = ScanStart::Stopped(reason),
            ScanStart::Stopped(_) => {}
            ScanStart::Typing => return false,
        }
        true
    }

    pub fn stop_reason(&self) -> Option<Reason> {
        match *self.0.lock().unwrap_or_else(|e| e.into_inner()) {
            ScanStart::Stopped(reason) => Some(reason),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub device: DeviceId,
    pub seq: u64,
    pub rendered: Rendered,
    /// Global minimum delay between characters (Settings), combined with the profile's.
    pub char_delay_ms: u32,
    pub scan_delay_ms: u32,
    /// Focused window the scan was released into (SPEC §6.6 rule 6). If the window in focus
    /// is not this one when its turn comes, or while it is typed, it stops. `None` for live
    /// scans, which keep the window that has focus when they start, and where the OS exposes
    /// no focus.
    pub expect_focus: Option<String>,
    /// The row for the scan log, stored with `typing` if the log is on.
    pub log_row: Option<String>,
    pub(crate) control: Arc<ScanControl>,
}

/// The focused window as the injector sees it. Never logged: titles can hold anything.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FocusRead {
    pub id: Option<String>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Typed,
    Failed,
    /// The injector crashed mid-scan: it may or may not have typed.
    Uncertain,
    /// The focused window changed or could not be read after part of the scan was typed:
    /// the rest was not.
    Interrupted,
    /// Not typed; nothing was injected.
    Refused(Reason),
}

impl Outcome {
    pub fn status(self) -> (Status, Option<Reason>) {
        match self {
            Outcome::Typed => (Status::Typed, None),
            Outcome::Failed => (Status::Failed, None),
            Outcome::Uncertain => (Status::Uncertain, Some(Reason::Crashed)),
            Outcome::Interrupted => (Status::Uncertain, Some(Reason::FocusChanged)),
            Outcome::Refused(r) => (Status::Deferred, Some(r)),
        }
    }
}

#[derive(Debug)]
pub enum TypistEvent {
    Done {
        device: DeviceId,
        seq: u64,
        outcome: Outcome,
        at: i64,
        target: Option<String>,
    },
    Availability(Result<(), Unavailable>),
    /// Result of a profile test typed from the editor (no ledger entry involved).
    TestDone(Outcome),
    /// Answer to [`Typist::read_focus`].
    Focus(FocusRead),
}

enum Cmd {
    Type(Box<Job>),
    /// "Test in 5 s" of the profile editor: same safety checks, no ledger.
    Test(Box<Rendered>, u32),
    Prepare,
    ResetPermission,
    ReadFocus,
    Stop,
}

pub struct Typist {
    tx: mpsc::Sender<Cmd>,
    handle: Option<thread::JoinHandle<()>>,
}

pub fn unavailable_reason(u: Unavailable) -> Reason {
    match u {
        Unavailable::NoBackend => Reason::InjectionUnavailable,
        Unavailable::PermissionMissing => Reason::PermissionMissing,
    }
}

pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

impl Typist {
    pub fn spawn(
        mut injector: Box<dyn Injector>,
        ledger: Arc<Mutex<Ledger>>,
        self_focused: Arc<AtomicBool>,
        events: UnboundedSender<TypistEvent>,
        clock: Clock,
        offset: Offset,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<Cmd>();
        let handle = thread::Builder::new()
            .name("bb-typist".into())
            .spawn(move || {
                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        Cmd::Prepare => {
                            let r = injector.prepare();
                            let _ = events.send(TypistEvent::Availability(r));
                        }
                        Cmd::ResetPermission => {
                            injector.reset_permission();
                            let _ = events.send(TypistEvent::Availability(injector.ready()));
                        }
                        Cmd::Type(job) => {
                            let (outcome, target) = run(
                                &mut *injector,
                                &ledger,
                                &self_focused,
                                &job,
                                &clock,
                                &offset,
                                &events,
                            );
                            let _ = events.send(TypistEvent::Done {
                                device: job.device,
                                seq: job.seq,
                                outcome,
                                at: clock(),
                                target,
                            });
                            if outcome != Outcome::Refused(Reason::Paused) {
                                let d = job.scan_delay_ms.max(job.rendered.scan_delay_ms);
                                if d > 0 {
                                    thread::sleep(Duration::from_millis(u64::from(d)));
                                }
                            }
                        }
                        Cmd::Test(rendered, char_delay) => {
                            let outcome = run_test(
                                &mut *injector,
                                &self_focused,
                                &rendered,
                                char_delay,
                                &events,
                            );
                            let _ = events.send(TypistEvent::TestDone(outcome));
                        }
                        Cmd::ReadFocus => {
                            let read = FocusRead {
                                id: injector.focus_id(),
                                title: injector.focused_title(),
                            };
                            let _ = events.send(TypistEvent::Focus(read));
                        }
                        Cmd::Stop => break,
                    }
                }
            })
            .expect("spawn typist thread");
        Self {
            tx,
            handle: Some(handle),
        }
    }

    pub fn type_scan(&self, job: Job) {
        let _ = self.tx.send(Cmd::Type(Box::new(job)));
    }

    /// Types a profile test. Refused like any scan when typing is unsafe.
    pub fn type_test(&self, rendered: Rendered, char_delay_ms: u32) {
        let _ = self.tx.send(Cmd::Test(Box::new(rendered), char_delay_ms));
    }

    /// Asks for the focused window; the answer comes as [`TypistEvent::Focus`], after any
    /// scan being typed.
    pub fn read_focus(&self) {
        let _ = self.tx.send(Cmd::ReadFocus);
    }

    pub fn prepare(&self) {
        let _ = self.tx.send(Cmd::Prepare);
    }

    pub fn reset_permission(&self) {
        let _ = self.tx.send(Cmd::ResetPermission);
    }
}

impl Drop for Typist {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

/// The checks of SPEC P6 that need no wait: why the PC may not type at this moment.
fn unsafe_now(inj: &mut dyn Injector, self_focused: &AtomicBool) -> Option<Reason> {
    if inj.screen_locked() {
        Some(Reason::ScreenLocked)
    } else if inj.secure_input() {
        Some(Reason::SecureInput)
    } else if self_focused.load(Ordering::SeqCst) || inj.foreground_is_self() {
        Some(Reason::SelfFocused)
    } else {
        None
    }
}

/// The safety checks of SPEC P6, in order. `Ok` carries the focused window title (not on
/// Wayland); `Err` is the reason to refuse, and nothing was injected.
fn preflight(
    inj: &mut dyn Injector,
    self_focused: &AtomicBool,
    events: &UnboundedSender<TypistEvent>,
    stop_reason: impl Fn() -> Option<Reason>,
) -> Result<Option<String>, Reason> {
    if let Err(u) = inj.ready() {
        let _ = events.send(TypistEvent::Availability(Err(u)));
        return Err(unavailable_reason(u));
    }
    if let Some(reason) = unsafe_now(inj, self_focused) {
        return Err(reason);
    }
    let start = Instant::now();
    loop {
        if let Some(reason) = stop_reason() {
            return Err(reason);
        }
        if !inj.modifiers_held() {
            break;
        }
        if start.elapsed() >= MODIFIER_WAIT {
            return Err(Reason::ModifiersHeld);
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(inj.focused_title())
}

fn run_test(
    inj: &mut dyn Injector,
    self_focused: &AtomicBool,
    rendered: &Rendered,
    char_delay_ms: u32,
    events: &UnboundedSender<TypistEvent>,
) -> Outcome {
    if let Err(reason) = preflight(inj, self_focused, events, || None) {
        return Outcome::Refused(reason);
    }
    let expected = match focus_to_keep(inj, None, self_focused) {
        Ok(expected) => expected,
        Err(reason) => return Outcome::Refused(reason),
    };
    let char_delay = char_delay_ms.max(rendered.char_delay_ms);
    match catch_unwind(AssertUnwindSafe(|| {
        type_watched(inj, &rendered.actions, char_delay, expected.as_deref())
    })) {
        Ok(Ok(())) => Outcome::Typed,
        Ok(Err(stop)) => stop.outcome(),
        Err(_) => Outcome::Uncertain,
    }
}

/// The window a scan must stay in: the one it was released into, or else, where the backend
/// watches focus, the one in focus now. `None` where the OS exposes no focus.
fn focus_to_keep(
    inj: &mut dyn Injector,
    released_into: Option<&str>,
    self_focused: &AtomicBool,
) -> Result<Option<String>, Reason> {
    if let Some(expected) = released_into {
        return if focus_stays(inj, expected) {
            Ok(Some(expected.to_owned()))
        } else {
            Err(Reason::FocusChanged)
        };
    }
    if !inj.kind().watches_focus() {
        return Ok(None);
    }
    if let Some(id) = inj.focus_id() {
        return Ok(Some(id));
    }
    let id = reread_focus(inj, |_| true).ok_or(Reason::FocusChanged)?;
    // The checks of P6 ran while there was no window to look at: make them again.
    match unsafe_now(inj, self_focused) {
        Some(reason) => Err(reason),
        None => Ok(Some(id)),
    }
}

/// Whether `expected` has focus, now or within [`FOCUS_GRACE`]. No wait if it has it now.
fn focus_stays(inj: &mut dyn Injector, expected: &str) -> bool {
    inj.focus_id().as_deref() == Some(expected) || reread_focus(inj, |id| id == expected).is_some()
}

/// Reads the focus again until a read is `wanted` or [`FOCUS_GRACE`] is over. Always reads at
/// least once more, however long the reads take.
fn reread_focus(inj: &mut dyn Injector, wanted: impl Fn(&str) -> bool) -> Option<String> {
    let start = Instant::now();
    loop {
        thread::sleep(FOCUS_REREAD);
        let id = inj.focus_id().filter(|id| wanted(id));
        if id.is_some() || start.elapsed() >= FOCUS_GRACE {
            return id;
        }
    }
}

/// Why a scan stopped before its end.
enum Stop {
    /// `typed`: whether any character or key had gone out.
    Focus {
        typed: bool,
    },
    Failed(InjectError),
}

impl Stop {
    fn outcome(&self) -> Outcome {
        match self {
            Stop::Focus { typed: false } => Outcome::Refused(Reason::FocusChanged),
            Stop::Focus { typed: true } => Outcome::Interrupted,
            Stop::Failed(_) => Outcome::Failed,
        }
    }
}

/// Most UTF-16 units typed between two focus reads: one character. The exception is macOS
/// without a character delay, where text goes out in events of up to
/// [`MAC_UNITS_PER_EVENT`] units and each event is one piece.
fn piece_units(kind: BackendKind, char_delay_ms: u32) -> usize {
    if kind == BackendKind::Macos && char_delay_ms == 0 {
        MAC_UNITS_PER_EVENT
    } else {
        1
    }
}

/// `actions` with the text cut into pieces of at most `max_units` UTF-16 units, never inside
/// a character.
fn pieces(actions: &[Action], max_units: usize) -> Vec<Action> {
    let mut out = Vec::new();
    for action in actions {
        let Action::Text(text) = action else {
            out.push(action.clone());
            continue;
        };
        let mut piece = String::new();
        let mut units = 0;
        for c in text.chars() {
            if units > 0 && units + c.len_utf16() > max_units {
                out.push(Action::Text(std::mem::take(&mut piece)));
                units = 0;
            }
            piece.push(c);
            units += c.len_utf16();
        }
        if !piece.is_empty() {
            out.push(Action::Text(piece));
        }
    }
    out
}

/// Types `actions`. With an `expected` window, reads the focus before every piece of text
/// and every key, and stops if that window does not have it (see [`focus_stays`]).
fn type_watched(
    inj: &mut dyn Injector,
    actions: &[Action],
    char_delay_ms: u32,
    expected: Option<&str>,
) -> Result<(), Stop> {
    let Some(expected) = expected else {
        return inj
            .type_actions(actions, char_delay_ms)
            .map_err(Stop::Failed);
    };
    inj.check_actions(actions).map_err(Stop::Failed)?;
    let max_units = piece_units(inj.kind(), char_delay_ms);
    let mut typed = false;
    for (i, piece) in pieces(actions, max_units).iter().enumerate() {
        let keystroke = !matches!(piece, Action::Delay(_));
        if keystroke && !focus_stays(inj, expected) {
            return Err(Stop::Focus { typed });
        }
        let piece = std::slice::from_ref(piece);
        if i == 0 {
            inj.type_actions(piece, char_delay_ms)
        } else {
            inj.type_more(piece, char_delay_ms)
        }
        .map_err(Stop::Failed)?;
        typed |= keystroke;
    }
    Ok(())
}

fn run(
    inj: &mut dyn Injector,
    ledger: &Mutex<Ledger>,
    self_focused: &AtomicBool,
    job: &Job,
    clock: &Clock,
    offset: &Offset,
    events: &UnboundedSender<TypistEvent>,
) -> (Outcome, Option<String>) {
    let target = match preflight(inj, self_focused, events, || job.control.stop_reason()) {
        Ok(t) => t,
        Err(reason) => return (Outcome::Refused(reason), None),
    };
    // A released scan goes only to the window the countdown showed. Nothing is written to
    // the ledger and nothing is injected if the user has moved on.
    let expected = match focus_to_keep(inj, job.expect_focus.as_deref(), self_focused) {
        Ok(expected) => expected,
        Err(reason) => return (Outcome::Refused(reason), None),
    };

    // Durable `typing` before the first keystroke. If it cannot be written, do not type.
    let row;
    {
        let mut start = job.control.0.lock().unwrap_or_else(|e| e.into_inner());
        if let ScanStart::Stopped(reason) = *start {
            return (Outcome::Refused(reason), None);
        }
        let mut l = ledger.lock().unwrap_or_else(|e| e.into_inner());
        let now = clock();
        let stamp = localtime::rfc3339_local(now, offset);
        match l.begin_typing(&job.device, job.seq, job.log_row.as_deref(), &stamp, now) {
            Ok(id) => row = id,
            Err(e) => {
                tracing::error!("cannot record typing for seq {}: {e}", job.seq);
                return (Outcome::Refused(Reason::InjectionUnavailable), target);
            }
        }
        *start = ScanStart::Typing;
    }

    let char_delay = job.char_delay_ms.max(job.rendered.char_delay_ms);
    let result = catch_unwind(AssertUnwindSafe(|| {
        type_watched(inj, &job.rendered.actions, char_delay, expected.as_deref())
    }));
    let outcome = match result {
        Ok(Ok(())) => Outcome::Typed,
        Ok(Err(stop)) => {
            if let Stop::Failed(e) = &stop {
                tracing::warn!("seq {} failed: {e}", job.seq);
            }
            stop.outcome()
        }
        Err(_) => {
            tracing::error!("injector panicked during seq {}", job.seq);
            Outcome::Uncertain
        }
    };
    let mut l = ledger.lock().unwrap_or_else(|e| e.into_inner());
    // Stopped before the first keystroke: back to `received`, which the hub moves to
    // `deferred` as for every refusal.
    if matches!(outcome, Outcome::Refused(_)) {
        if let Err(e) = l.withdraw_typing(&job.device, job.seq, row, clock()) {
            // The entry stays `typing`: it is never typed again.
            tracing::error!("cannot withdraw seq {}: {e}", job.seq);
        }
        return (outcome, target);
    }
    let (status, reason) = outcome.status();
    let now = clock();
    let stamp = localtime::rfc3339_local(now, offset);
    if let Err(e) = l.finish_typing(&job.device, job.seq, row, status, reason, &stamp, now) {
        // The entry stays `typing` and becomes `uncertain` on the next start; the phone is
        // still told the truth now.
        tracing::error!("cannot record final status for seq {}: {e}", job.seq);
    }
    (outcome, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_inject::{Key, recording::RecordingInjector};

    /// Keeps the character delay the typist asked for.
    #[derive(Default)]
    struct DelayProbe(Option<u32>);

    impl Injector for DelayProbe {
        fn kind(&self) -> BackendKind {
            BackendKind::Recording
        }
        fn prepare(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn ready(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn focus_id(&mut self) -> Option<String> {
            Some("win".into())
        }
        fn type_actions(&mut self, _: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
            self.0 = Some(char_delay_ms);
            Ok(())
        }
    }

    #[test]
    fn the_character_delay_is_the_larger_of_the_setting_and_the_profile() {
        let device = DeviceId::of(&[1; 32]);
        let ledger = Mutex::new(Ledger::in_memory().unwrap());
        let self_focused = AtomicBool::new(false);
        let clock: Clock = Arc::new(|| 0);
        let offset: Offset = Arc::new(|_| 0);
        let (events, _rx) = tokio::sync::mpsc::unbounded_channel();

        let cases = [
            (0, 0, 0),
            (15, 0, 15),
            (0, 30, 30),
            (15, 30, 30),
            (30, 15, 30),
        ];
        for (seq, (setting, profile, expected)) in (1..).zip(cases) {
            let rendered = Rendered {
                actions: vec![Action::Text("1".into())],
                char_delay_ms: profile,
                scan_delay_ms: 0,
                fields: vec![],
            };

            let mut probe = DelayProbe::default();
            let outcome = run_test(&mut probe, &self_focused, &rendered, setting, &events);
            assert_eq!((outcome, probe.0), (Outcome::Typed, Some(expected)));

            ledger
                .lock()
                .unwrap()
                .insert_received(&device, seq, 0)
                .unwrap();
            let job = Job {
                device,
                seq,
                rendered,
                char_delay_ms: setting,
                scan_delay_ms: 0,
                expect_focus: None,
                log_row: None,
                control: Arc::default(),
            };
            let mut probe = DelayProbe::default();
            let (outcome, _) = run(
                &mut probe,
                &ledger,
                &self_focused,
                &job,
                &clock,
                &offset,
                &events,
            );
            assert_eq!((outcome, probe.0), (Outcome::Typed, Some(expected)));
        }
    }

    fn key(key: Key) -> Action {
        Action::Key { key, mods: vec![] }
    }

    fn text(t: &str) -> Action {
        Action::Text(t.into())
    }

    /// Types `actions` into a window that changes after `n` characters and keys.
    fn switch_after(
        inj: &mut RecordingInjector,
        actions: &[Action],
        n: usize,
        char_delay_ms: u32,
    ) -> (Outcome, String) {
        inj.with(|s| s.switch_focus_after_keys = Some((n, Some(("other".into(), "".into())))));
        let outcome = match type_watched(inj, actions, char_delay_ms, Some("win-1")) {
            Ok(()) => Outcome::Typed,
            Err(stop) => stop.outcome(),
        };
        (outcome, inj.with(|s| s.typed_text()))
    }

    #[test]
    fn the_focus_is_read_before_every_character_and_every_before_and_after_key() {
        let actions = [
            key(Key::Tab),
            text("ab"),
            Action::Delay(1),
            key(Key::Down),
            key(Key::Enter),
        ];
        let sent = ["<Tab>", "a", "b", "<Down>", "<Enter>"];
        for n in 1..sent.len() {
            let mut inj = RecordingInjector::new();
            assert_eq!(
                switch_after(&mut inj, &actions, n, 0),
                (Outcome::Interrupted, sent[..n].concat())
            );
        }
        // Moved before the first key: nothing at all.
        let mut inj = RecordingInjector::new();
        inj.with(|s| s.focus = Some(("other".into(), "".into())));
        let stop = type_watched(&mut inj, &actions, 0, Some("win-1")).unwrap_err();
        assert_eq!(stop.outcome(), Outcome::Refused(Reason::FocusChanged));
        assert_eq!(inj.with(|s| s.typed_text()), "");
    }

    #[test]
    fn the_expected_window_at_the_first_read_adds_no_read_and_no_wait() {
        let mut inj = RecordingInjector::new();
        let actions = [text("abc"), key(Key::Enter)];
        assert!(type_watched(&mut inj, &actions, 0, Some("win-1")).is_ok());
        assert_eq!(inj.with(|s| s.focus_reads), 4, "one read per keystroke");
    }

    #[test]
    fn a_focus_that_does_not_come_back_is_waited_for_and_then_given_up() {
        let mut inj = RecordingInjector::new();
        inj.with(|s| s.focus = None);
        let start = Instant::now();
        let stop = type_watched(&mut inj, &[text("abc")], 0, Some("win-1")).unwrap_err();
        assert!(start.elapsed() >= FOCUS_GRACE);
        assert_eq!(stop.outcome(), Outcome::Refused(Reason::FocusChanged));
        assert!(inj.with(|s| s.focus_reads) > 2, "it kept looking");
        assert_eq!(inj.with(|s| s.typed_text()), "");
    }

    /// Has no window at the first read and is this program's window after it.
    #[derive(Default)]
    struct TurnsIntoSelf(u32);

    impl Injector for TurnsIntoSelf {
        fn kind(&self) -> BackendKind {
            BackendKind::Recording
        }
        fn prepare(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn ready(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn foreground_is_self(&mut self) -> bool {
            self.0 > 1
        }
        fn focus_id(&mut self) -> Option<String> {
            self.0 += 1;
            (self.0 > 1).then(|| "beepbridge".into())
        }
        fn type_actions(&mut self, _: &[Action], _: u32) -> Result<(), InjectError> {
            panic!("nothing may be typed")
        }
    }

    #[test]
    fn a_window_that_turns_up_late_is_checked_like_any_other() {
        let self_focused = AtomicBool::new(false);
        let kept = focus_to_keep(&mut TurnsIntoSelf::default(), None, &self_focused);
        assert_eq!(kept, Err(Reason::SelfFocused));
    }

    #[test]
    fn a_backend_without_focus_watch_gets_the_whole_scan_in_one_call() {
        let mut inj = RecordingInjector::new();
        inj.with(|s| s.backend = Some(BackendKind::Portal));
        let actions = [text("abc"), key(Key::Enter)];
        assert!(type_watched(&mut inj, &actions, 0, None).is_ok());
        assert_eq!(
            inj.with(|s| (s.calls.clone(), s.focus_reads)),
            (vec![actions.to_vec()], 0)
        );
    }

    #[test]
    fn macos_without_a_character_delay_sends_events_of_up_to_twenty_units() {
        let code = "x".repeat(45);
        let actions = [text(&code), key(Key::Enter)];

        // The event on its way is typed whole; the next one and the Enter are not.
        let mut inj = RecordingInjector::new();
        inj.with(|s| s.backend = Some(BackendKind::Macos));
        assert_eq!(
            switch_after(&mut inj, &actions, 3, 0),
            (Outcome::Interrupted, "x".repeat(20))
        );

        // With a delay it is one character at a time, like everywhere else.
        let mut inj = RecordingInjector::new();
        inj.with(|s| s.backend = Some(BackendKind::Macos));
        assert_eq!(
            switch_after(&mut inj, &actions, 3, 1),
            (Outcome::Interrupted, "xxx".into())
        );
    }

    #[test]
    fn pieces_never_split_a_character() {
        let actions = [text("a\u{1f600}b"), Action::Delay(2)];
        assert_eq!(
            pieces(&actions, 1),
            vec![text("a"), text("\u{1f600}"), text("b"), Action::Delay(2)]
        );
        assert_eq!(
            pieces(&[text("abc\u{1f600}")], 4),
            vec![text("abc"), text("\u{1f600}")]
        );
    }

    /// A backend that knows before typing that it cannot type the whole scan.
    struct Unable;

    impl Injector for Unable {
        fn kind(&self) -> BackendKind {
            BackendKind::Macos
        }
        fn prepare(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn ready(&mut self) -> Result<(), Unavailable> {
            Ok(())
        }
        fn focus_id(&mut self) -> Option<String> {
            Some("win".into())
        }
        fn check_actions(&mut self, _: &[Action]) -> Result<(), InjectError> {
            Err(InjectError("no such key".into()))
        }
        fn type_actions(&mut self, _: &[Action], _: u32) -> Result<(), InjectError> {
            panic!("nothing may be typed")
        }
    }

    #[test]
    fn a_scan_the_backend_cannot_type_whole_fails_before_the_first_piece() {
        let stop = type_watched(&mut Unable, &[text("a")], 0, Some("win")).unwrap_err();
        assert_eq!(stop.outcome(), Outcome::Failed);
    }
}

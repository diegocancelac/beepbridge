//! The typing thread: one scan at a time, with the safety checks of SPEC P6 and the ledger
//! writes of SPEC §6.5 around each injection.
//!
//! Order for every scan: checks → ledger `typing` (durable) → inject → ledger `typed`,
//! `failed` or `uncertain`. A refusal happens before `typing` is written, so a refused scan
//! is guaranteed untyped and can be handed back as `deferred`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use bb_core::ident::DeviceId;
use bb_core::msg::{Reason, Status};
use bb_inject::{Injector, Unavailable};
use tokio::sync::mpsc::UnboundedSender;

use crate::ledger::Ledger;
use crate::render::Rendered;

/// How long to wait for physical modifier keys to be released (SPEC §7).
pub const MODIFIER_WAIT: Duration = Duration::from_secs(2);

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
    /// is not this one when its turn comes, it is refused with `focus_changed`. `None` for
    /// live scans and where the OS exposes no focus.
    pub expect_focus: Option<String>,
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
    /// Not typed; nothing was injected.
    Refused(Reason),
}

impl Outcome {
    pub fn status(self) -> (Status, Option<Reason>) {
        match self {
            Outcome::Typed => (Status::Typed, None),
            Outcome::Failed => (Status::Failed, None),
            Outcome::Uncertain => (Status::Uncertain, Some(Reason::Crashed)),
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
    if inj.screen_locked() {
        return Err(Reason::ScreenLocked);
    }
    if inj.secure_input() {
        return Err(Reason::SecureInput);
    }
    if self_focused.load(Ordering::SeqCst) || inj.foreground_is_self() {
        return Err(Reason::SelfFocused);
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
    let char_delay = char_delay_ms.max(rendered.char_delay_ms);
    match catch_unwind(AssertUnwindSafe(|| {
        inj.type_actions(&rendered.actions, char_delay)
    })) {
        Ok(Ok(())) => Outcome::Typed,
        Ok(Err(_)) => Outcome::Failed,
        Err(_) => Outcome::Uncertain,
    }
}

fn run(
    inj: &mut dyn Injector,
    ledger: &Mutex<Ledger>,
    self_focused: &AtomicBool,
    job: &Job,
    clock: &Clock,
    events: &UnboundedSender<TypistEvent>,
) -> (Outcome, Option<String>) {
    let target = match preflight(inj, self_focused, events, || job.control.stop_reason()) {
        Ok(t) => t,
        Err(reason) => return (Outcome::Refused(reason), None),
    };
    // A released scan goes only to the window the countdown showed. Nothing is written to
    // the ledger and nothing is injected if the user has moved on.
    if let Some(expected) = &job.expect_focus
        && inj.focus_id().as_deref() != Some(expected.as_str())
    {
        return (Outcome::Refused(Reason::FocusChanged), None);
    }

    // Durable `typing` before the first keystroke. If it cannot be written, do not type.
    {
        let mut start = job.control.0.lock().unwrap_or_else(|e| e.into_inner());
        if let ScanStart::Stopped(reason) = *start {
            return (Outcome::Refused(reason), None);
        }
        let mut l = ledger.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = l.set_status(&job.device, job.seq, Status::Typing, None, clock()) {
            tracing::error!("cannot record typing for seq {}: {e}", job.seq);
            return (Outcome::Refused(Reason::InjectionUnavailable), target);
        }
        *start = ScanStart::Typing;
    }

    let char_delay = job.char_delay_ms.max(job.rendered.char_delay_ms);
    let result = catch_unwind(AssertUnwindSafe(|| {
        inj.type_actions(&job.rendered.actions, char_delay)
    }));
    let outcome = match result {
        Ok(Ok(())) => Outcome::Typed,
        Ok(Err(e)) => {
            tracing::warn!("seq {} failed: {e}", job.seq);
            Outcome::Failed
        }
        Err(_) => {
            tracing::error!("injector panicked during seq {}", job.seq);
            Outcome::Uncertain
        }
    };
    let (status, reason) = outcome.status();
    let mut l = ledger.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = l.set_status(&job.device, job.seq, status, reason, clock()) {
        // The entry stays `typing` and becomes `uncertain` on the next start; the phone is
        // still told the truth now.
        tracing::error!("cannot record final status for seq {}: {e}", job.seq);
    }
    (outcome, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_inject::{Action, BackendKind, InjectError};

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
                control: Arc::default(),
            };
            let mut probe = DelayProbe::default();
            let (outcome, _) = run(&mut probe, &ledger, &self_focused, &job, &clock, &events);
            assert_eq!((outcome, probe.0), (Outcome::Typed, Some(expected)));
        }
    }
}

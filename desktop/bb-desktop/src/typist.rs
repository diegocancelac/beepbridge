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

#[derive(Debug, Clone)]
pub struct Job {
    pub device: DeviceId,
    pub seq: u64,
    pub rendered: Rendered,
    /// Global minimum delay between characters (Settings), combined with the profile's.
    pub char_delay_ms: u32,
    pub scan_delay_ms: u32,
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
}

enum Cmd {
    Type(Box<Job>),
    Prepare,
    ResetPermission,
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

fn run(
    inj: &mut dyn Injector,
    ledger: &Mutex<Ledger>,
    self_focused: &AtomicBool,
    job: &Job,
    clock: &Clock,
    events: &UnboundedSender<TypistEvent>,
) -> (Outcome, Option<String>) {
    if let Err(u) = inj.ready() {
        let _ = events.send(TypistEvent::Availability(Err(u)));
        return (Outcome::Refused(unavailable_reason(u)), None);
    }
    if inj.screen_locked() {
        return (Outcome::Refused(Reason::ScreenLocked), None);
    }
    if self_focused.load(Ordering::SeqCst) || inj.foreground_is_self() {
        return (Outcome::Refused(Reason::SelfFocused), None);
    }
    let start = Instant::now();
    while inj.modifiers_held() {
        if start.elapsed() >= MODIFIER_WAIT {
            return (Outcome::Refused(Reason::ModifiersHeld), None);
        }
        thread::sleep(Duration::from_millis(50));
    }
    let target = inj.focused_title();

    // Durable `typing` before the first keystroke. If it cannot be written, do not type.
    {
        let mut l = ledger.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = l.set_status(&job.device, job.seq, Status::Typing, None, clock()) {
            tracing::error!("cannot record typing for seq {}: {e}", job.seq);
            return (Outcome::Refused(Reason::InjectionUnavailable), target);
        }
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

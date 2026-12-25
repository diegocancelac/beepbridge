//! An injector that records what it would type. Used by tests and by the "dry run" mode.

use std::sync::{Arc, Mutex};

use crate::{Action, BackendKind, InjectError, Injector, Unavailable};

/// A focus that is something else for a while and then itself again: a window being
/// activated, or a query that gets no answer.
#[derive(Debug, Clone)]
pub struct FocusBlip {
    /// It starts once this many characters and keys have been typed in total.
    pub after_keys: usize,
    /// How many reads of the focus it lasts.
    pub reads: usize,
    /// What those reads return (`None`: the focus cannot be read).
    pub shows: Option<(String, String)>,
}

/// Shared, inspectable state of a [`RecordingInjector`].
#[derive(Debug, Default)]
pub struct Recorded {
    /// One entry per scan: a `type_actions` call and the `type_more` calls that follow it.
    pub calls: Vec<Vec<Action>>,
    pub locked: bool,
    /// Once this many characters and keys have been typed in total, the screen locks.
    pub lock_after_keys: Option<usize>,
    pub lock_checks: usize,
    /// How long each character or key takes to be typed.
    pub key_time: std::time::Duration,
    pub secure_input: bool,
    pub self_focused: bool,
    pub modifiers_held: bool,
    pub modifier_checks: usize,
    pub unavailable: Option<Unavailable>,
    /// Simulates another backend's capabilities when the hub starts.
    pub backend: Option<BackendKind>,
    pub focus_reads: usize,
    /// The focused window as `(id, title)`. Change it to simulate the user switching window;
    /// `None` means the backend has no window to report.
    pub focus: Option<(String, String)>,
    /// Once this many characters and keys have been typed in total, the focus moves to the
    /// given window (`None`: it cannot be read): the user switching window while the PC types.
    pub switch_focus_after_keys: Option<(usize, Option<(String, String)>)>,
    /// The same, once the focus has been read this many times in total.
    pub switch_focus_after_reads: Option<(usize, Option<(String, String)>)>,
    /// Characters and keys typed in total.
    pub keys: usize,
    /// Dropped once it is over.
    pub focus_blip: Option<FocusBlip>,
    /// Make the next `type_actions` fail.
    pub fail_next: bool,
    /// Panic inside the next `type_actions`, to simulate a crash mid-injection.
    pub panic_next: bool,
    /// With `Some(n)`, only `n` more calls to `type_actions` go ahead: the next one waits,
    /// having typed nothing, as a scan that takes long. It gives up waiting after 30 s, so
    /// that a test that fails can still end.
    pub allowed: Option<usize>,
    /// Whether a call is waiting for `allowed` to grow.
    pub waiting: bool,
}

impl Recorded {
    /// Concatenated text of every call, with keys as `<Name>`.
    pub fn typed_text(&self) -> String {
        self.calls
            .iter()
            .flatten()
            .map(|a| match a {
                Action::Text(t) => t.clone(),
                Action::Key { key, .. } => format!("<{key:?}>"),
                Action::Delay(_) => String::new(),
            })
            .collect()
    }

    /// Records keystroke by keystroke, so that the focus can move between any two.
    fn record(&mut self, actions: &[Action]) {
        for action in actions {
            let keys: Vec<Action> = match action {
                Action::Text(t) => t.chars().map(|c| Action::Text(c.into())).collect(),
                other => vec![other.clone()],
            };
            for key in keys {
                if !matches!(key, Action::Delay(_)) {
                    self.keys += 1;
                }
                let call = self.calls.last_mut().expect("a scan was begun");
                match (call.last_mut(), key) {
                    (Some(Action::Text(all)), Action::Text(c)) => all.push_str(&c),
                    (_, key) => call.push(key),
                }
                if let Some((n, to)) = self.switch_focus_after_keys.clone()
                    && self.keys >= n
                {
                    self.focus = to;
                    self.switch_focus_after_keys = None;
                }
                if self.lock_after_keys.is_some_and(|n| self.keys >= n) {
                    self.locked = true;
                    self.lock_after_keys = None;
                }
            }
        }
    }
}

#[derive(Clone, Default)]
pub struct RecordingInjector {
    pub state: Arc<Mutex<Recorded>>,
}

impl RecordingInjector {
    pub fn new() -> Self {
        let me = Self::default();
        me.with(|s| s.focus = Some(("win-1".into(), "Recording".into())));
        me
    }

    pub fn with<R>(&self, f: impl FnOnce(&mut Recorded) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }

    /// Records `actions` and takes as long as typing them takes.
    fn send(&self, actions: &[Action], begins: bool) {
        let (keys, each) = self.with(|s| {
            if begins {
                s.calls.push(Vec::new());
            }
            let before = s.keys;
            s.record(actions);
            (s.keys - before, s.key_time)
        });
        std::thread::sleep(each * u32::try_from(keys).unwrap_or(u32::MAX));
    }
}

impl Injector for RecordingInjector {
    fn kind(&self) -> BackendKind {
        self.with(|s| s.backend.unwrap_or(BackendKind::Recording))
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        self.ready()
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        self.with(|s| s.unavailable.map_or(Ok(()), Err))
    }

    fn screen_locked(&mut self) -> bool {
        self.with(|s| {
            s.lock_checks += 1;
            s.locked
        })
    }

    fn secure_input(&mut self) -> bool {
        self.with(|s| s.secure_input)
    }

    fn foreground_is_self(&mut self) -> bool {
        self.with(|s| s.self_focused)
    }

    fn modifiers_held(&mut self) -> bool {
        self.with(|s| {
            s.modifier_checks += 1;
            s.modifiers_held
        })
    }

    fn focused_title(&mut self) -> Option<String> {
        self.with(|s| s.focus.as_ref().map(|f| f.1.clone()))
    }

    fn focus_id(&mut self) -> Option<String> {
        self.with(|s| {
            s.focus_reads += 1;
            if let Some(blip) = &mut s.focus_blip
                && s.keys >= blip.after_keys
            {
                let shown = blip.shows.as_ref().map(|f| f.0.clone());
                blip.reads = blip.reads.saturating_sub(1);
                if blip.reads == 0 {
                    s.focus_blip = None;
                }
                return shown;
            }
            let id = s.focus.as_ref().map(|f| f.0.clone());
            if let Some((n, to)) = s.switch_focus_after_reads.clone()
                && s.focus_reads >= n
            {
                s.focus = to;
                s.switch_focus_after_reads = None;
            }
            id
        })
    }

    fn type_actions(&mut self, actions: &[Action], _char_delay_ms: u32) -> Result<(), InjectError> {
        let since = std::time::Instant::now();
        while self.with(|s| {
            s.waiting = s.allowed == Some(0) && since.elapsed().as_secs() < 30;
            if !s.waiting {
                s.allowed = s.allowed.map(|n| n.saturating_sub(1));
            }
            s.waiting
        }) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let (fail, panic) = self.with(|s| {
            let r = (s.fail_next, s.panic_next);
            s.fail_next = false;
            s.panic_next = false;
            r
        });
        if panic {
            panic!("simulated crash during injection");
        }
        if fail {
            return Err(InjectError("simulated failure".into()));
        }
        self.send(actions, true);
        Ok(())
    }

    fn type_more(&mut self, actions: &[Action], _char_delay_ms: u32) -> Result<(), InjectError> {
        self.send(actions, false);
        Ok(())
    }
}

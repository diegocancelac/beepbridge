//! An injector that records what it would type. Used by tests and by the "dry run" mode.

use std::sync::{Arc, Mutex};

use crate::{Action, BackendKind, InjectError, Injector, Unavailable};

/// Shared, inspectable state of a [`RecordingInjector`].
#[derive(Debug, Default)]
pub struct Recorded {
    /// One entry per `type_actions` call.
    pub calls: Vec<Vec<Action>>,
    pub locked: bool,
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
    /// After this many `type_actions` calls, the focus moves to the given window: the user
    /// switching window in the middle of a release.
    pub switch_focus_after: Option<(usize, (String, String))>,
    /// Make the next `type_actions` fail.
    pub fail_next: bool,
    /// Panic inside the next `type_actions`, to simulate a crash mid-injection.
    pub panic_next: bool,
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
        self.with(|s| s.locked)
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
            s.focus.as_ref().map(|f| f.0.clone())
        })
    }

    fn type_actions(&mut self, actions: &[Action], _char_delay_ms: u32) -> Result<(), InjectError> {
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
        self.with(|s| {
            s.calls.push(actions.to_vec());
            if let Some((n, to)) = s.switch_focus_after.clone()
                && s.calls.len() >= n
            {
                s.focus = Some(to);
                s.switch_focus_after = None;
            }
        });
        Ok(())
    }
}

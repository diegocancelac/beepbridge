//! Keystroke injection (SPEC §7).
//!
//! A scan is rendered (by `bb-desktop`) into a list of [`Action`]s and handed to one
//! [`Injector`]. Backends: Windows `SendInput`, macOS `CGEventPost`, X11 XTest, the Wayland
//! RemoteDesktop portal and, only when the user picks it, a `uinput` virtual keyboard. X11 injection is
//! never used inside a Wayland session.
//!
//! The safety checks of SPEC P6 are exposed as separate queries so the caller can refuse to
//! type and hand the scan back before anything is injected.

use thiserror::Error;

mod keys;
mod mackeys;
pub mod recording;

#[cfg(target_os = "linux")]
mod linux_lock;
#[cfg(target_os = "macos")]
pub mod macos;
#[cfg(target_os = "linux")]
pub mod portal;
#[cfg(target_os = "linux")]
pub mod uinput;
#[cfg(windows)]
pub mod windows;
#[cfg(target_os = "linux")]
pub mod x11;

pub use keys::{Key, Modifier, char_keysym};
pub use mackeys::MAX_UNITS as MAC_UNITS_PER_EVENT;

/// One step of a rendered scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Text typed as characters, independent of the keyboard layout where the OS allows it.
    Text(String),
    /// A named key, optionally with modifiers held.
    Key { key: Key, mods: Vec<Modifier> },
    /// Pause, in milliseconds.
    Delay(u32),
}

/// Why the injector cannot be used right now. Maps to protocol reasons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum Unavailable {
    #[error("no injection backend works in this session")]
    NoBackend,
    #[error("the user has not granted permission to inject input")]
    PermissionMissing,
}

/// Injection failed after it may have started. The scan is reported as `failed`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("injection failed: {0}")]
pub struct InjectError(pub String);

/// Which backend is in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendKind {
    Windows,
    X11,
    Portal,
    Uinput,
    Macos,
    Recording,
    None,
}

impl BackendKind {
    /// Whether this backend can identify the focused window.
    pub fn watches_focus(self) -> bool {
        matches!(
            self,
            Self::Windows | Self::X11 | Self::Macos | Self::Recording
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            BackendKind::Windows => "windows",
            BackendKind::X11 => "x11",
            BackendKind::Portal => "portal",
            BackendKind::Uinput => "uinput",
            BackendKind::Macos => "macos",
            BackendKind::Recording => "recording",
            BackendKind::None => "none",
        }
    }
}

/// An input injection backend. All methods are called from one typing thread.
pub trait Injector: Send {
    fn kind(&self) -> BackendKind;

    /// Prepares the backend. May block while the OS shows a permission dialog, so it is only
    /// called at start and when the user asks for it, never while a scan waits.
    fn prepare(&mut self) -> Result<(), Unavailable>;

    /// Whether [`Injector::type_actions`] can run now without asking the user anything.
    fn ready(&mut self) -> Result<(), Unavailable>;

    /// True if the session is locked. Errors count as unlocked only when the OS offers no way
    /// to know; backends document their source.
    fn screen_locked(&mut self) -> bool {
        false
    }

    /// True if the OS has "secure input" on (a password field is focused, macOS): typing
    /// there would be swallowed or land somewhere unexpected, so the scan is deferred.
    fn secure_input(&mut self) -> bool {
        false
    }

    /// True if a window of this process has keyboard focus, where the OS exposes it.
    fn foreground_is_self(&mut self) -> bool {
        false
    }

    /// True if a physical modifier key (Ctrl, Alt, Shift, Meta) is held, where detectable.
    fn modifiers_held(&mut self) -> bool {
        false
    }

    /// Title of the focused window, where the OS exposes it (not on Wayland).
    fn focused_title(&mut self) -> Option<String> {
        None
    }

    /// Stable identity of the focused window, where the OS gives one: an
    /// opaque token that is equal for the same window and does not change when its title
    /// does. `None` where the OS exposes no focus (Wayland), or when no window has focus.
    /// Used to stop a release when the user switches window (SPEC §6.6); never logged.
    fn focus_id(&mut self) -> Option<String> {
        None
    }

    /// Forgets a stored OS permission (the Wayland restore token), so the next
    /// [`Injector::prepare`] asks again. No-op where there is nothing to forget.
    fn reset_permission(&mut self) {}

    /// Injects the actions in order. `char_delay_ms` is waited between characters.
    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError>;

    /// Injects more of the scan begun by the last [`Injector::type_actions`]. A scan is sent in
    /// pieces, so that the focus or the screen lock can be looked at between them: this must
    /// not wait or release keys as for the start of a scan.
    fn type_more(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        self.type_actions(actions, char_delay_ms)
    }

    /// Fails, without typing anything, if the backend already knows that it cannot type all of
    /// `actions`. Asked before a scan is sent in pieces, so that it does not fail half way.
    fn check_actions(&mut self, _actions: &[Action]) -> Result<(), InjectError> {
        Ok(())
    }
}

/// Backend selection policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preference {
    #[default]
    Auto,
    X11,
    Portal,
    /// A virtual keyboard through `/dev/uinput`. Never chosen by `Auto`.
    Uinput,
}

/// Options shared by the backends that need them.
pub struct Options {
    pub preference: Preference,
    /// Wayland portal restore token from a previous run.
    pub portal_restore_token: Option<String>,
    /// Called when the portal hands out a new restore token, to persist it.
    pub on_portal_token: Box<dyn FnMut(Option<String>) + Send>,
    /// Keyboard layout `uinput` types with (xkb names); the system's when empty.
    pub uinput_layout: String,
    pub uinput_variant: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            preference: Preference::Auto,
            portal_restore_token: None,
            on_portal_token: Box::new(|_| {}),
            uinput_layout: String::new(),
            uinput_variant: String::new(),
        }
    }
}

/// True inside a Wayland session.
pub fn is_wayland_session() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
        || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Creates the injector for this platform and session.
pub fn create(opts: Options) -> Box<dyn Injector> {
    #[cfg(windows)]
    {
        let _ = opts;
        Box::new(windows::WindowsInjector::new())
    }
    #[cfg(target_os = "linux")]
    {
        if opts.preference == Preference::Uinput {
            return Box::new(uinput::UinputInjector::new(uinput::Layout::new(
                &opts.uinput_layout,
                &opts.uinput_variant,
            )));
        }
        let wayland = is_wayland_session();
        let use_portal = match opts.preference {
            Preference::Portal => true,
            // Never use X11 inside a Wayland session: it would only reach XWayland windows.
            Preference::X11 => wayland,
            Preference::Auto | Preference::Uinput => wayland,
        };
        if use_portal {
            Box::new(portal::PortalInjector::new(
                opts.portal_restore_token,
                opts.on_portal_token,
            ))
        } else {
            match x11::X11Injector::connect() {
                Ok(i) => Box::new(i),
                Err(e) => {
                    tracing::warn!("X11 injector unavailable: {e}");
                    Box::new(NoInjector)
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        let _ = opts;
        Box::new(macos::MacInjector::new())
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = opts;
        Box::new(NoInjector)
    }
}

/// Placeholder when no backend works. Every scan is deferred as `injection_unavailable`.
pub struct NoInjector;

impl Injector for NoInjector {
    fn kind(&self) -> BackendKind {
        BackendKind::None
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        Err(Unavailable::NoBackend)
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        Err(Unavailable::NoBackend)
    }

    fn type_actions(&mut self, _: &[Action], _: u32) -> Result<(), InjectError> {
        Err(InjectError("no backend".into()))
    }
}

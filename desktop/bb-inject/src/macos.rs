//! macOS backend: `CGEventPost` for typing, the Accessibility API for the permission and the
//! focused window (SPEC §7, §15.2).
//!
//! Text goes out as Unicode strings attached to keyboard events (`CGEventKeyboardSetUnicodeString`),
//! so it does not depend on the keyboard layout; special keys use fixed virtual key codes.
//! Everything needs the Accessibility permission, which is checked with `AXIsProcessTrusted`.
//! The focused window comes from the Accessibility API only (never window lists, which would
//! ask for Screen Recording): its identity is the process and the window element, and its
//! title, or the application's name when the window has none, is shown to the user.
//!
//! This file cannot be compiled on the development machine; CI builds it on macOS.

use std::ffi::c_void;
use std::thread::sleep;
use std::time::Duration;

use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::CFString;
use core_graphics::event::{CGEvent, CGEventFlags, CGEventTapLocation};
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};

use crate::mackeys::{AX_NO_VALUE, FLAGS_ANY_MODIFIER, Step, focus_identity, plan};
use crate::{Action, BackendKind, InjectError, Injector, Unavailable};

type CFTypeRef = *const c_void;

const MAX_TITLE_CHARS: usize = 256;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
    fn AXUIElementCreateSystemWide() -> CFTypeRef;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        attribute: CFTypeRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementGetPid(element: CFTypeRef, pid: *mut i32) -> i32;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGSessionCopyCurrentDictionary() -> CFTypeRef;
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFHash(cf: CFTypeRef) -> usize;
    fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
    fn CFBooleanGetValue(value: CFTypeRef) -> u8;
}

/// `kCGEventSourceStateCombinedSessionState`: what the user is holding down, hardware or not.
const COMBINED_SESSION_STATE: i32 = 0;

fn trusted() -> bool {
    // SAFETY: no arguments.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Like [`trusted`], and when not trusted asks macOS to show its "would like to control this
/// computer" dialog, which leads the user to the Accessibility pane.
fn trusted_asking() -> bool {
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
    // SAFETY: `options` is a valid dictionary that outlives the call.
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef() as CFTypeRef) != 0 }
}

/// An Accessibility attribute of `element`, owned, or the `AXError` (no such attribute, no
/// value, or the application did not answer in time).
fn attribute(element: CFTypeRef, name: &'static str) -> Result<CFType, i32> {
    let name = CFString::from_static_string(name);
    let mut out: CFTypeRef = std::ptr::null();
    // SAFETY: `element` is a live AX element, `name` a valid CFString and `out` a valid slot.
    let err = unsafe {
        AXUIElementCopyAttributeValue(element, name.as_concrete_TypeRef() as CFTypeRef, &mut out)
    };
    if err != 0 {
        return Err(err);
    }
    if out.is_null() {
        return Err(AX_NO_VALUE);
    }
    // SAFETY: the Copy function returned a +1 reference.
    Ok(unsafe { CFType::wrap_under_create_rule(out) })
}

fn text_attribute(element: CFTypeRef, name: &'static str) -> Option<String> {
    attribute(element, name)
        .ok()?
        .downcast_into::<CFString>()
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

/// The focused window as the Accessibility API reports it.
struct Focus {
    pid: i32,
    /// Hash of the window element (equal for the same window, whatever its title does), or
    /// the `AXError` of the query for it.
    window: Result<usize, i32>,
    /// The window's title, or the application's name when the window has none.
    title: Option<String>,
}

fn focus(with_title: bool) -> Option<Focus> {
    if !trusted() {
        return None;
    }
    // SAFETY: no arguments; the result is a +1 reference.
    let system = unsafe { CFType::wrap_under_create_rule(AXUIElementCreateSystemWide()) };
    // An application that does not answer must not stall typing for long.
    // SAFETY: `system` is a live AX element.
    unsafe { AXUIElementSetMessagingTimeout(system.as_CFTypeRef(), 0.5) };
    let app = attribute(system.as_CFTypeRef(), "AXFocusedApplication").ok()?;
    let mut pid: i32 = 0;
    // SAFETY: `app` is a live AX element and `pid` a valid slot.
    if unsafe { AXUIElementGetPid(app.as_CFTypeRef(), &mut pid) } != 0 {
        return None;
    }
    let window = attribute(app.as_CFTypeRef(), "AXFocusedWindow");
    // SAFETY: `w` is a live CF object.
    let hash = window
        .as_ref()
        .map(|w| unsafe { CFHash(w.as_CFTypeRef()) })
        .map_err(|&e| e);
    // The identity is read before every character of a scan: skip the title queries there.
    let mut title = with_title
        .then(|| {
            window
                .as_ref()
                .ok()
                .and_then(|w| text_attribute(w.as_CFTypeRef(), "AXTitle"))
                .or_else(|| text_attribute(app.as_CFTypeRef(), "AXTitle"))
        })
        .flatten();
    if let Some(title) = &mut title
        && let Some((end, _)) = title.char_indices().nth(MAX_TITLE_CHARS)
    {
        title.truncate(end);
    }
    Some(Focus {
        pid,
        window: hash,
        title,
    })
}

pub struct MacInjector {
    /// The system prompt is shown once per run; after that `prepare` only checks.
    prompted: bool,
}

impl Default for MacInjector {
    fn default() -> Self {
        Self::new()
    }
}

impl MacInjector {
    pub fn new() -> Self {
        Self { prompted: false }
    }
}

impl Injector for MacInjector {
    fn kind(&self) -> BackendKind {
        BackendKind::Macos
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        let ok = if self.prompted {
            trusted()
        } else {
            self.prompted = true;
            trusted_asking()
        };
        if ok {
            Ok(())
        } else {
            Err(Unavailable::PermissionMissing)
        }
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        if trusted() {
            Ok(())
        } else {
            Err(Unavailable::PermissionMissing)
        }
    }

    fn screen_locked(&mut self) -> bool {
        // SAFETY: no arguments; the result is a +1 reference or null (no GUI session).
        let raw = unsafe { CGSessionCopyCurrentDictionary() };
        if raw.is_null() {
            return false;
        }
        // SAFETY: `raw` is a +1 reference.
        let dict = unsafe { CFType::wrap_under_create_rule(raw) };
        let key = CFString::from_static_string("CGSSessionScreenIsLocked");
        // SAFETY: `dict` is a dictionary and `key` a CFString; the value is borrowed.
        let value = unsafe {
            CFDictionaryGetValue(dict.as_CFTypeRef(), key.as_concrete_TypeRef() as CFTypeRef)
        };
        // SAFETY: when present the value is a CFBoolean.
        !value.is_null() && unsafe { CFBooleanGetValue(value) != 0 }
    }

    fn secure_input(&mut self) -> bool {
        // SAFETY: no arguments.
        unsafe { IsSecureEventInputEnabled() != 0 }
    }

    fn foreground_is_self(&mut self) -> bool {
        focus(false).is_some_and(|f| u32::try_from(f.pid).is_ok_and(|p| p == std::process::id()))
    }

    fn modifiers_held(&mut self) -> bool {
        // SAFETY: plain query of the session state.
        unsafe { CGEventSourceFlagsState(COMBINED_SESSION_STATE) & FLAGS_ANY_MODIFIER != 0 }
    }

    fn focused_title(&mut self) -> Option<String> {
        focus(true).and_then(|f| f.title)
    }

    fn focus_id(&mut self) -> Option<String> {
        focus(false).and_then(|f| focus_identity(f.pid, f.window))
    }

    fn check_actions(&mut self, actions: &[Action]) -> Result<(), InjectError> {
        plan(actions, 0).map(drop).map_err(InjectError)
    }

    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        // All of it is resolved first: a key a Mac does not have fails the scan untouched.
        let steps = plan(actions, char_delay_ms).map_err(InjectError)?;
        let source = CGEventSource::new(CGEventSourceStateID::HIDSystemState)
            .map_err(|()| InjectError("cannot create a keyboard event source".into()))?;
        for step in steps {
            match step {
                Step::Wait(ms) => sleep(Duration::from_millis(u64::from(ms))),
                Step::Unicode(units) => {
                    post(&source, 0, true, 0, Some(&units))?;
                    post(&source, 0, false, 0, Some(&units))?;
                }
                Step::Key { code, flags } => {
                    post(&source, code, true, flags, None)?;
                    post(&source, code, false, flags, None)?;
                }
            }
            // Some applications drop events that arrive back to back.
            sleep(Duration::from_millis(2));
        }
        Ok(())
    }
}

/// Posts one key event to the HID system, with exactly `flags` as modifiers (so a modifier
/// the user may be holding never leaks into typed text).
fn post(
    source: &CGEventSource,
    code: u16,
    down: bool,
    flags: u64,
    text: Option<&[u16]>,
) -> Result<(), InjectError> {
    let event = CGEvent::new_keyboard_event(source.clone(), code, down)
        .map_err(|()| InjectError("cannot create a keyboard event".into()))?;
    event.set_flags(CGEventFlags::from_bits_truncate(flags));
    if let Some(units) = text {
        event.set_string_from_utf16_unchecked(units);
    }
    event.post(CGEventTapLocation::HID);
    Ok(())
}

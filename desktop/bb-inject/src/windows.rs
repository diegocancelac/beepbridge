//! Windows backend: `SendInput` (SPEC §7).
//!
//! Text uses `KEYEVENTF_UNICODE`, so it does not depend on the keyboard layout. Special keys
//! use virtual-key codes. Windows of elevated processes cannot receive input from a
//! non-elevated BeepBridge (UIPI); `SendInput` then reports fewer events and the scan fails.

use std::mem::size_of;
use std::thread::sleep;
use std::time::Duration;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY,
    KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, VIRTUAL_KEY, VK_BACK, VK_CONTROL, VK_DELETE,
    VK_DOWN, VK_END, VK_ESCAPE, VK_F1, VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU,
    VK_LSHIFT, VK_LWIN, VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

use crate::{Action, BackendKind, InjectError, Injector, Key, Modifier, Unavailable};

pub struct WindowsInjector;

impl WindowsInjector {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsInjector {
    fn default() -> Self {
        Self::new()
    }
}

fn kbd(vk: VIRTUAL_KEY, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), InjectError> {
    if inputs.is_empty() {
        return Ok(());
    }
    // SAFETY: `inputs` is a valid slice of INPUT structures and cbSize matches.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        return Err(InjectError(format!(
            "SendInput accepted {sent} of {} events (blocked by UIPI or the secure desktop?)",
            inputs.len()
        )));
    }
    Ok(())
}

fn vk(key: Key) -> (VIRTUAL_KEY, bool) {
    match key {
        Key::Enter => (VK_RETURN, false),
        Key::Tab => (VK_TAB, false),
        Key::Escape => (VK_ESCAPE, false),
        Key::Backspace => (VK_BACK, false),
        Key::Delete => (VK_DELETE, true),
        Key::Insert => (VK_INSERT, true),
        Key::Home => (VK_HOME, true),
        Key::End => (VK_END, true),
        Key::PageUp => (VK_PRIOR, true),
        Key::PageDown => (VK_NEXT, true),
        Key::Up => (VK_UP, true),
        Key::Down => (VK_DOWN, true),
        Key::Left => (VK_LEFT, true),
        Key::Right => (VK_RIGHT, true),
        Key::Space => (VK_SPACE, false),
        Key::F(n) => (VK_F1 + VIRTUAL_KEY::from(n) - 1, false),
    }
}

fn mod_vk(m: Modifier) -> VIRTUAL_KEY {
    match m {
        Modifier::Ctrl => VK_LCONTROL,
        Modifier::Alt => VK_LMENU,
        Modifier::Shift => VK_LSHIFT,
        Modifier::Meta => VK_LWIN,
    }
}

fn foreground_pid() -> Option<u32> {
    // SAFETY: plain Win32 queries without pointers we own beyond `pid`.
    unsafe {
        let w = GetForegroundWindow();
        if w.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, &mut pid);
        Some(pid)
    }
}

impl Injector for WindowsInjector {
    fn kind(&self) -> BackendKind {
        BackendKind::Windows
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        Ok(())
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        Ok(())
    }

    /// Locked when the input desktop cannot be opened or is not "Default" (the lock screen
    /// and UAC prompts run on the "Winlogon" secure desktop).
    fn screen_locked(&mut self) -> bool {
        // SAFETY: the handle is checked and closed; the buffer outlives the call.
        unsafe {
            let desk = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
            if desk.is_null() {
                return true;
            }
            let mut buf = [0u16; 64];
            let mut needed = 0u32;
            let ok = GetUserObjectInformationW(
                desk as HANDLE,
                UOI_NAME,
                buf.as_mut_ptr().cast(),
                (buf.len() * 2) as u32,
                &mut needed,
            );
            CloseDesktop(desk);
            if ok == 0 {
                return true;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            !String::from_utf16_lossy(&buf[..len]).eq_ignore_ascii_case("Default")
        }
    }

    fn foreground_is_self(&mut self) -> bool {
        // SAFETY: trivial Win32 call.
        foreground_pid() == Some(unsafe { GetCurrentProcessId() })
    }

    fn modifiers_held(&mut self) -> bool {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            // SAFETY: trivial Win32 call.
            .any(|&k| unsafe { GetAsyncKeyState(i32::from(k)) } as u16 & 0x8000 != 0)
    }

    fn focused_title(&mut self) -> Option<String> {
        // SAFETY: the buffer outlives the call and its length is passed.
        unsafe {
            let w = GetForegroundWindow();
            if w.is_null() {
                return None;
            }
            let mut buf = [0u16; 256];
            let n = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
            (n > 0).then(|| String::from_utf16_lossy(&buf[..n as usize]))
        }
    }

    fn focus_id(&mut self) -> Option<String> {
        // SAFETY: trivial Win32 call.
        let w = unsafe { GetForegroundWindow() };
        (!w.is_null()).then(|| format!("{:x}", w as usize))
    }

    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        let delay = Duration::from_millis(u64::from(char_delay_ms));
        for a in actions {
            match a {
                Action::Text(t) => {
                    for c in t.chars() {
                        let mut units = [0u16; 2];
                        let mut events = Vec::with_capacity(4);
                        for &u in c.encode_utf16(&mut units).iter() {
                            events.push(kbd(0, u, KEYEVENTF_UNICODE));
                            events.push(kbd(0, u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                        }
                        send(&events)?;
                        if !delay.is_zero() {
                            sleep(delay);
                        }
                    }
                }
                Action::Key { key, mods } => {
                    let (code, extended) = vk(*key);
                    let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
                    let mut events = Vec::new();
                    for m in mods {
                        events.push(kbd(mod_vk(*m), 0, 0));
                    }
                    events.push(kbd(code, 0, ext));
                    events.push(kbd(code, 0, ext | KEYEVENTF_KEYUP));
                    for m in mods.iter().rev() {
                        events.push(kbd(mod_vk(*m), 0, KEYEVENTF_KEYUP));
                    }
                    send(&events)?;
                }
                Action::Delay(ms) => sleep(Duration::from_millis(u64::from(*ms))),
            }
        }
        Ok(())
    }
}

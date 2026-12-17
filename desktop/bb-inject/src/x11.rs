//! X11 backend: XTest via `x11rb` (SPEC §7).
//!
//! Characters are typed with the keycode that already produces them (with Shift when it is
//! on level 2). Characters missing from the keymap are typed by temporarily binding a spare
//! keycode to their keysym, as `xdotool` does, and the binding is removed afterwards.
//! Never used inside a Wayland session (see [`crate::create`]).

use std::collections::HashMap;
use std::thread::sleep;
use std::time::Duration;

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, KEY_PRESS_EVENT, KEY_RELEASE_EVENT, KeyButMask, Keycode,
    Window,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use crate::keys::char_keysym;
use crate::linux_lock::{LockWatch, runtime};
use crate::{Action, BackendKind, InjectError, Injector, Modifier, Unavailable};

const NO_SYMBOL: u32 = 0;
/// Time for clients to pick up a remapped keycode before it is pressed.
const REMAP_SETTLE: Duration = Duration::from_millis(20);

pub struct X11Injector {
    conn: RustConnection,
    root: Window,
    min_keycode: Keycode,
    per_keycode: u8,
    /// keysym → (keycode, level 0 or 1)
    map: HashMap<u32, (Keycode, u8)>,
    spare: Option<Keycode>,
    atoms: Atoms,
    rt: tokio::runtime::Runtime,
    lock: LockWatch,
}

struct Atoms {
    active_window: Atom,
    wm_pid: Atom,
    wm_name: Atom,
    utf8_string: Atom,
}

type XResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

fn err(e: impl std::fmt::Display) -> InjectError {
    InjectError(e.to_string())
}

impl X11Injector {
    pub fn connect() -> XResult<Self> {
        let (conn, screen) = x11rb::connect(None)?;
        conn.extension_information(x11rb::protocol::xtest::X11_EXTENSION_NAME)?
            .ok_or("the XTEST extension is missing")?;
        let setup = conn.setup();
        let root = setup.roots[screen].root;
        let (min_keycode, max_keycode) = (setup.min_keycode, setup.max_keycode);
        let intern =
            |name: &[u8]| -> XResult<Atom> { Ok(conn.intern_atom(false, name)?.reply()?.atom) };
        let atoms = Atoms {
            active_window: intern(b"_NET_ACTIVE_WINDOW")?,
            wm_pid: intern(b"_NET_WM_PID")?,
            wm_name: intern(b"_NET_WM_NAME")?,
            utf8_string: intern(b"UTF8_STRING")?,
        };
        let mut me = Self {
            conn,
            root,
            min_keycode,
            per_keycode: 0,
            map: HashMap::new(),
            spare: None,
            atoms,
            rt: runtime(),
            lock: LockWatch::new(),
        };
        me.load_keymap(max_keycode)?;
        Ok(me)
    }

    fn load_keymap(&mut self, max_keycode: Keycode) -> XResult<()> {
        let count = max_keycode - self.min_keycode + 1;
        let reply = self
            .conn
            .get_keyboard_mapping(self.min_keycode, count)?
            .reply()?;
        self.per_keycode = reply.keysyms_per_keycode;
        self.map.clear();
        self.spare = None;
        let per = usize::from(reply.keysyms_per_keycode.max(1));
        for (i, syms) in reply.keysyms.chunks(per).enumerate() {
            let kc = self.min_keycode + i as u8;
            if syms.iter().all(|&s| s == NO_SYMBOL) {
                // Prefer the highest free keycode, the one least likely to be used.
                self.spare = Some(kc);
                continue;
            }
            for (level, &sym) in syms.iter().take(2).enumerate() {
                if sym != NO_SYMBOL {
                    self.map.entry(sym).or_insert((kc, level as u8));
                }
            }
        }
        Ok(())
    }

    fn fake(&self, press: bool, kc: Keycode) -> Result<(), InjectError> {
        let kind = if press {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        self.conn
            .xtest_fake_input(kind, kc, x11rb::CURRENT_TIME, self.root, 0, 0, 0)
            .map_err(err)?;
        Ok(())
    }

    fn sync(&self) -> Result<(), InjectError> {
        // A round trip guarantees the server processed every request.
        self.conn
            .get_input_focus()
            .map_err(err)?
            .reply()
            .map_err(err)?;
        Ok(())
    }

    fn keycode_for(&self, keysym: u32) -> Option<Keycode> {
        self.map
            .get(&keysym)
            .filter(|(_, level)| *level == 0)
            .map(|(kc, _)| *kc)
    }

    fn pointer_mask(&self) -> Option<KeyButMask> {
        Some(self.conn.query_pointer(self.root).ok()?.reply().ok()?.mask)
    }

    fn tap_char(&mut self, c: char) -> Result<(), InjectError> {
        let sym = char_keysym(c);
        let shift_kc = self.keycode_for(Modifier::Shift.keysym());
        if let Some(&(kc, level)) = self.map.get(&sym) {
            // With Caps Lock on, letters come out with the opposite case.
            let caps = self
                .pointer_mask()
                .is_some_and(|m| m.contains(KeyButMask::LOCK));
            let flips = caps && c.is_alphabetic() && c.to_lowercase().ne(c.to_uppercase());
            let need_shift = (level == 1) != flips;
            match (need_shift, shift_kc) {
                (true, Some(s)) => {
                    self.fake(true, s)?;
                    self.fake(true, kc)?;
                    self.fake(false, kc)?;
                    self.fake(false, s)?;
                }
                (false, _) => {
                    self.fake(true, kc)?;
                    self.fake(false, kc)?;
                }
                (true, None) => return self.tap_remapped(sym),
            }
            return self.sync();
        }
        self.tap_remapped(sym)
    }

    fn tap_remapped(&mut self, sym: u32) -> Result<(), InjectError> {
        let kc = self
            .spare
            .ok_or_else(|| InjectError("no spare keycode to type this character".into()))?;
        let per = usize::from(self.per_keycode.max(1));
        let mut syms = vec![NO_SYMBOL; per];
        syms[0] = sym;
        if per > 1 {
            syms[1] = sym;
        }
        self.conn
            .change_keyboard_mapping(1, kc, self.per_keycode, &syms)
            .map_err(err)?;
        self.sync()?;
        sleep(REMAP_SETTLE);
        self.fake(true, kc)?;
        self.fake(false, kc)?;
        self.sync()?;
        sleep(REMAP_SETTLE);
        let blank = vec![NO_SYMBOL; per];
        self.conn
            .change_keyboard_mapping(1, kc, self.per_keycode, &blank)
            .map_err(err)?;
        self.sync()
    }

    fn tap_key(&mut self, sym: u32, mods: &[Modifier]) -> Result<(), InjectError> {
        let kc = self
            .keycode_for(sym)
            .ok_or_else(|| InjectError(format!("no keycode for keysym {sym:#x}")))?;
        let mod_kcs: Vec<Keycode> = mods
            .iter()
            .map(|m| {
                self.keycode_for(m.keysym())
                    .ok_or_else(|| InjectError(format!("no keycode for {m:?}")))
            })
            .collect::<Result<_, _>>()?;
        for &m in &mod_kcs {
            self.fake(true, m)?;
        }
        self.fake(true, kc)?;
        self.fake(false, kc)?;
        for &m in mod_kcs.iter().rev() {
            self.fake(false, m)?;
        }
        self.sync()
    }

    fn active_window(&self) -> Option<Window> {
        let r = self
            .conn
            .get_property(
                false,
                self.root,
                self.atoms.active_window,
                AtomEnum::WINDOW,
                0,
                1,
            )
            .ok()?
            .reply()
            .ok()?;
        r.value32()?.next().filter(|&w| w != 0)
    }
}

impl Injector for X11Injector {
    fn kind(&self) -> BackendKind {
        BackendKind::X11
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        Ok(())
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        Ok(())
    }

    fn screen_locked(&mut self) -> bool {
        self.lock.locked(&self.rt)
    }

    fn foreground_is_self(&mut self) -> bool {
        let Some(w) = self.active_window() else {
            return false;
        };
        let pid = self
            .conn
            .get_property(false, w, self.atoms.wm_pid, AtomEnum::CARDINAL, 0, 1)
            .ok()
            .and_then(|c| c.reply().ok())
            .and_then(|r| r.value32().and_then(|mut v| v.next()));
        pid == Some(std::process::id())
    }

    fn modifiers_held(&mut self) -> bool {
        self.pointer_mask().is_some_and(|m| {
            m.intersects(
                KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4,
            )
        })
    }

    fn focused_title(&mut self) -> Option<String> {
        let w = self.active_window()?;
        let r = self
            .conn
            .get_property(false, w, self.atoms.wm_name, self.atoms.utf8_string, 0, 256)
            .ok()?
            .reply()
            .ok()?;
        String::from_utf8(r.value).ok().filter(|s| !s.is_empty())
    }

    fn focus_id(&mut self) -> Option<String> {
        self.active_window().map(|w| format!("{w:x}"))
    }

    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        let delay = Duration::from_millis(u64::from(char_delay_ms));
        for a in actions {
            match a {
                Action::Text(t) => {
                    for c in t.chars() {
                        self.tap_char(c)?;
                        if !delay.is_zero() {
                            sleep(delay);
                        }
                    }
                }
                Action::Key { key, mods } => self.tap_key(key.keysym(), mods)?,
                Action::Delay(ms) => sleep(Duration::from_millis(u64::from(*ms))),
            }
        }
        Ok(())
    }
}

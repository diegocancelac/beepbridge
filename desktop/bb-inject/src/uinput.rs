//! Manual Linux backend: a virtual keyboard through `/dev/uinput` (SPEC §7).
//!
//! It works in any session (Wayland, X11, a console) because the kernel, not the display
//! server, receives the keys. The price is that keys are *keys*, not characters: which key
//! types `ñ` or `@` depends on the keyboard layout the session uses. The character table is
//! therefore built from the system's own layouts with libxkbcommon, for whatever layout is
//! configured, with no table of ours.
//!
//! Access needs a udev rule that gives the logged-in user the device (`TAG+="uaccess"`);
//! nothing here suggests adding the user to a group. The backend is never chosen by
//! `Auto`.
//!
//! All text of a scan is resolved to keys before the first key goes out, so a character the
//! layout cannot type fails the scan without typing anything.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::thread::sleep;
use std::time::Duration;

use xkbcommon::xkb;
use xkbcommon::xkb::keysyms;

use crate::linux_lock::{LockWatch, runtime};
use crate::{Action, BackendKind, InjectError, Injector, Key, Modifier, Unavailable};

/// A keyboard layout in the names xkb uses (`es`, `us` + `dvorak`…).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layout {
    pub layout: String,
    pub variant: String,
}

impl Layout {
    pub fn new(layout: &str, variant: &str) -> Self {
        Self {
            layout: layout.trim().to_owned(),
            variant: variant.trim().to_owned(),
        }
    }

    pub fn label(&self) -> String {
        if self.variant.is_empty() {
            self.layout.clone()
        } else {
            format!("{}({})", self.layout, self.variant)
        }
    }
}

/// The first layout of a `locale1` style list: `"es,us"` and `",dvorak"` give `es` with an
/// empty variant.
pub fn first_layout(layouts: &str, variants: &str) -> Option<Layout> {
    let layout = layouts.split(',').next()?.trim();
    if layout.is_empty() {
        return None;
    }
    let variant = variants.split(',').next().unwrap_or("").trim();
    Some(Layout::new(layout, variant))
}

/// The layout of the session: systemd's `org.freedesktop.locale1` (`X11Layout`,
/// `X11Variant`), then the `XKB_DEFAULT_*` environment, then `us`.
pub fn detect_layout() -> Layout {
    from_locale1()
        .or_else(|| {
            first_layout(
                &std::env::var("XKB_DEFAULT_LAYOUT").unwrap_or_default(),
                &std::env::var("XKB_DEFAULT_VARIANT").unwrap_or_default(),
            )
        })
        .unwrap_or_else(|| Layout::new("us", ""))
}

fn from_locale1() -> Option<Layout> {
    let rt = runtime();
    rt.block_on(async {
        tokio::time::timeout(Duration::from_millis(800), async {
            let conn = zbus::Connection::system().await.ok()?;
            let proxy = zbus::Proxy::new(
                &conn,
                "org.freedesktop.locale1",
                "/org/freedesktop/locale1",
                "org.freedesktop.locale1",
            )
            .await
            .ok()?;
            let layout: String = proxy.get_property("X11Layout").await.ok()?;
            let variant: String = proxy.get_property("X11Variant").await.unwrap_or_default();
            first_layout(&layout, &variant)
        })
        .await
        .ok()
        .flatten()
    })
}

// Linux evdev key codes (linux/input-event-codes.h) of the named keys and modifiers.
fn evdev_key(k: Key) -> u16 {
    match k {
        Key::Escape => 1,
        Key::Backspace => 14,
        Key::Tab => 15,
        Key::Enter => 28,
        Key::Space => 57,
        Key::Home => 102,
        Key::Up => 103,
        Key::PageUp => 104,
        Key::Left => 105,
        Key::Right => 106,
        Key::End => 107,
        Key::Down => 108,
        Key::PageDown => 109,
        Key::Insert => 110,
        Key::Delete => 111,
        Key::F(n) if n <= 10 => 58 + u16::from(n),
        Key::F(11) => 87,
        Key::F(12) => 88,
        // F13–F24 are 183–194.
        Key::F(n) => 183 + u16::from(n) - 13,
    }
}

fn evdev_mod(m: Modifier) -> u16 {
    match m {
        Modifier::Ctrl => 29,
        Modifier::Shift => 42,
        Modifier::Alt => 56,
        Modifier::Meta => 125,
    }
}

/// How to type one character: keys held (in order) and the key to tap, as evdev codes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stroke {
    pub mods: Vec<u16>,
    pub code: u16,
}

/// Character → keys for one layout.
pub struct CharMap {
    layout: Layout,
    map: HashMap<char, Stroke>,
}

impl CharMap {
    /// Compiles the layout and learns which key (with Shift and/or AltGr) types each
    /// character. The modifier keys are found in the layout itself and pressed on a real
    /// xkb state, so nothing depends on the layout's name.
    pub fn compile(layout: &Layout) -> Result<Self, String> {
        let ctx = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let keymap = xkb::Keymap::new_from_names(
            &ctx,
            "",
            "",
            layout.layout.as_str(),
            layout.variant.as_str(),
            None,
            xkb::KEYMAP_COMPILE_NO_FLAGS,
        )
        .ok_or_else(|| format!("the keyboard layout '{}' does not exist", layout.label()))?;

        let (min, max) = (keymap.min_keycode().raw(), keymap.max_keycode().raw());
        let keycodes: Vec<xkb::Keycode> = (min..=max).map(xkb::Keycode::new).collect();
        // The key to press for a modifier: the first that gives one of the symbols, but a
        // key a keyboard really has (the right Alt for AltGr) before the layout's spare ones.
        let finds = |wanted: &[u32], preferred: u16| {
            let all: Vec<xkb::Keycode> = keycodes
                .iter()
                .copied()
                .filter(|k| {
                    keymap
                        .key_get_syms_by_level(*k, 0, 0)
                        .iter()
                        .any(|s| wanted.contains(&s.raw()))
                })
                .collect();
            all.iter()
                .copied()
                .find(|k| to_evdev(*k) == preferred)
                .or_else(|| all.first().copied())
        };
        let shift = finds(&[keysyms::KEY_Shift_L, keysyms::KEY_Shift_R], 42);
        let level3 = finds(
            &[keysyms::KEY_ISO_Level3_Shift, keysyms::KEY_Mode_switch],
            100,
        );

        // Fewest modifiers first, so the plain key wins over an AltGr alternative.
        let mut combos: Vec<Vec<xkb::Keycode>> = vec![vec![]];
        if let Some(s) = shift {
            combos.push(vec![s]);
        }
        if let Some(l) = level3 {
            combos.push(vec![l]);
        }
        if let (Some(s), Some(l)) = (shift, level3) {
            combos.push(vec![s, l]);
        }

        let mut map = HashMap::new();
        for combo in combos {
            let mut state = xkb::State::new(&keymap);
            for m in &combo {
                state.update_key(*m, xkb::KeyDirection::Down);
            }
            for k in &keycodes {
                if combo.contains(k) {
                    continue;
                }
                let Some(c) = char::from_u32(state.key_get_utf32(*k)) else {
                    continue;
                };
                if c == '\0' || c.is_control() {
                    continue;
                }
                let code = to_evdev(*k);
                // Only keys the virtual device declares; media and spare keys above 255
                // would be dropped by the kernel.
                if !(1..=MAX_KEY).contains(&code) {
                    continue;
                }
                map.entry(c).or_insert_with(|| Stroke {
                    mods: combo.iter().map(|m| to_evdev(*m)).collect(),
                    code,
                });
            }
        }
        Ok(Self {
            layout: layout.clone(),
            map,
        })
    }

    pub fn stroke(&self, c: char) -> Option<&Stroke> {
        self.map.get(&c)
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }
}

/// xkb key codes are evdev codes plus 8.
fn to_evdev(k: xkb::Keycode) -> u16 {
    k.raw().saturating_sub(8).min(u32::from(u16::MAX)) as u16
}

/// Where key events go. The real one is the uinput device; tests record them.
pub trait Sink {
    fn key(&mut self, code: u16, down: bool) -> io::Result<()>;
    fn sync(&mut self) -> io::Result<()>;
}

/// One resolved step of a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    Tap(Stroke),
    /// Pause between characters.
    Wait(u32),
}

fn resolve(
    map: &CharMap,
    actions: &[Action],
    char_delay_ms: u32,
) -> Result<Vec<Step>, InjectError> {
    let mut steps = Vec::new();
    for a in actions {
        match a {
            Action::Text(t) => {
                for c in t.chars() {
                    // The character itself is not named: it is scanned data.
                    let s = map.stroke(c).ok_or_else(|| {
                        InjectError(format!(
                            "a character of the code has no key in the keyboard layout '{}'",
                            map.layout().label()
                        ))
                    })?;
                    steps.push(Step::Tap(s.clone()));
                    if char_delay_ms > 0 {
                        steps.push(Step::Wait(char_delay_ms));
                    }
                }
            }
            Action::Key { key, mods } => steps.push(Step::Tap(Stroke {
                mods: mods.iter().map(|m| evdev_mod(*m)).collect(),
                code: evdev_key(*key),
            })),
            Action::Delay(ms) => steps.push(Step::Wait(*ms)),
        }
    }
    Ok(steps)
}

/// Types the actions on [`Sink`]. Everything is resolved first; on a write error the keys
/// still held are released so none stays stuck.
pub fn type_on<S: Sink>(
    sink: &mut S,
    map: &CharMap,
    actions: &[Action],
    char_delay_ms: u32,
    pause: &mut dyn FnMut(u32),
) -> Result<(), InjectError> {
    let steps = resolve(map, actions, char_delay_ms)?;
    for step in steps {
        match step {
            Step::Wait(ms) => pause(ms),
            Step::Tap(s) => tap(sink, &s).map_err(|e| InjectError(format!("uinput: {e}")))?,
        }
    }
    Ok(())
}

fn tap<S: Sink>(sink: &mut S, s: &Stroke) -> io::Result<()> {
    let mut held: Vec<u16> = Vec::new();
    let result = (|| {
        for m in &s.mods {
            sink.key(*m, true)?;
            held.push(*m);
        }
        sink.key(s.code, true)?;
        held.push(s.code);
        sink.sync()?;
        sink.key(s.code, false)?;
        held.pop();
        for m in s.mods.iter().rev() {
            sink.key(*m, false)?;
            held.pop();
        }
        sink.sync()
    })();
    if result.is_err() {
        // Best effort: never leave a key down.
        for k in held.iter().rev() {
            let _ = sink.key(*k, false);
        }
        let _ = sink.sync();
    }
    result
}

// The kernel interface ------------------------------------------------------------------

const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const BUS_VIRTUAL: u16 = 0x06;
/// Highest key code the virtual keyboard declares.
const MAX_KEY: u16 = 255;

/// `_IOC` for Linux on x86_64, aarch64 and the other generic-ioctl architectures.
const fn ioc(dir: u32, ty: u8, nr: u8, size: usize) -> libc::c_ulong {
    ((dir << 30) | ((size as u32) << 16) | ((ty as u32) << 8) | nr as u32) as libc::c_ulong
}

#[repr(C)]
struct InputId {
    bustype: u16,
    vendor: u16,
    product: u16,
    version: u16,
}

#[repr(C)]
struct UinputSetup {
    id: InputId,
    name: [u8; 80],
    ff_effects_max: u32,
}

const UI_DEV_CREATE: libc::c_ulong = ioc(0, b'U', 1, 0);
const UI_DEV_DESTROY: libc::c_ulong = ioc(0, b'U', 2, 0);
const UI_DEV_SETUP: libc::c_ulong = ioc(1, b'U', 3, std::mem::size_of::<UinputSetup>());
const UI_SET_EVBIT: libc::c_ulong = ioc(1, b'U', 100, std::mem::size_of::<libc::c_int>());
const UI_SET_KEYBIT: libc::c_ulong = ioc(1, b'U', 101, std::mem::size_of::<libc::c_int>());

struct Device {
    file: File,
}

impl Device {
    fn open() -> io::Result<Self> {
        let open = |path: &str| {
            OpenOptions::new()
                .write(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(path)
        };
        // Older kernels and some distributions use the second path.
        let file = open("/dev/uinput").or_else(|e| match e.kind() {
            io::ErrorKind::NotFound => open("/dev/input/uinput").map_err(|_| e),
            _ => Err(e),
        })?;
        let fd = file.as_raw_fd();
        let ctl = |req: libc::c_ulong, arg: libc::c_int| {
            // SAFETY: `fd` is an open uinput descriptor and these requests take an int.
            if unsafe { libc::ioctl(fd, req as _, arg) } < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        };
        ctl(UI_SET_EVBIT, libc::c_int::from(EV_KEY))?;
        ctl(UI_SET_EVBIT, libc::c_int::from(EV_SYN))?;
        for code in 1..=libc::c_int::from(MAX_KEY) {
            ctl(UI_SET_KEYBIT, code)?;
        }
        let mut setup = UinputSetup {
            id: InputId {
                bustype: BUS_VIRTUAL,
                vendor: 0,
                product: 0,
                version: 1,
            },
            name: [0; 80],
            ff_effects_max: 0,
        };
        let name = b"BeepBridge virtual keyboard";
        setup.name[..name.len()].copy_from_slice(name);
        // SAFETY: `setup` is a valid `uinput_setup` that outlives the call.
        if unsafe { libc::ioctl(fd, UI_DEV_SETUP as _, &setup) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: no argument.
        if unsafe { libc::ioctl(fd, UI_DEV_CREATE as _) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { file })
    }

    fn event(&mut self, ty: u16, code: u16, value: i32) -> io::Result<()> {
        let ev = libc::input_event {
            time: libc::timeval {
                tv_sec: 0,
                tv_usec: 0,
            },
            type_: ty,
            code,
            value,
        };
        // SAFETY: `input_event` is plain old data; the slice covers exactly one value.
        let bytes = unsafe {
            std::slice::from_raw_parts(
                (&ev as *const libc::input_event).cast::<u8>(),
                std::mem::size_of::<libc::input_event>(),
            )
        };
        self.file.write_all(bytes)
    }
}

impl Sink for Device {
    fn key(&mut self, code: u16, down: bool) -> io::Result<()> {
        self.event(EV_KEY, code, i32::from(down))
    }

    fn sync(&mut self) -> io::Result<()> {
        self.event(EV_SYN, 0, 0)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: no argument; the descriptor is still open.
        unsafe { libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY as _) };
    }
}

pub struct UinputInjector {
    rt: tokio::runtime::Runtime,
    layout: Layout,
    map: Option<CharMap>,
    dev: Option<Device>,
    refused: Option<Unavailable>,
    lock: LockWatch,
}

impl UinputInjector {
    /// `layout` is the one to type with; empty means "the system's".
    pub fn new(layout: Layout) -> Self {
        let layout = if layout.layout.trim().is_empty() {
            detect_layout()
        } else {
            layout
        };
        Self {
            rt: runtime(),
            layout,
            map: None,
            dev: None,
            refused: None,
            lock: LockWatch::new(),
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }
}

impl Injector for UinputInjector {
    fn kind(&self) -> BackendKind {
        BackendKind::Uinput
    }

    fn prepare(&mut self) -> Result<(), Unavailable> {
        if self.dev.is_some() && self.map.is_some() {
            return Ok(());
        }
        let fail = |this: &mut Self, e: Unavailable| {
            this.refused = Some(e);
            Err(e)
        };
        if self.map.is_none() {
            match CharMap::compile(&self.layout) {
                Ok(m) => self.map = Some(m),
                Err(e) => {
                    tracing::warn!("uinput: {e}");
                    return fail(self, Unavailable::NoBackend);
                }
            }
        }
        match Device::open() {
            Ok(d) => {
                // The compositor needs a moment to notice a new device before it listens.
                sleep(Duration::from_millis(400));
                self.dev = Some(d);
                self.refused = None;
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                tracing::info!("uinput: no permission on /dev/uinput");
                fail(self, Unavailable::PermissionMissing)
            }
            Err(e) => {
                tracing::warn!("uinput unavailable: {e}");
                fail(self, Unavailable::NoBackend)
            }
        }
    }

    fn ready(&mut self) -> Result<(), Unavailable> {
        if self.dev.is_some() && self.map.is_some() {
            Ok(())
        } else {
            Err(self.refused.unwrap_or(Unavailable::PermissionMissing))
        }
    }

    fn screen_locked(&mut self) -> bool {
        self.lock.locked(&self.rt)
    }

    fn type_actions(&mut self, actions: &[Action], char_delay_ms: u32) -> Result<(), InjectError> {
        let (Some(dev), Some(map)) = (self.dev.as_mut(), self.map.as_ref()) else {
            return Err(InjectError("uinput device not ready".into()));
        };
        let r = type_on(dev, map, actions, char_delay_ms, &mut |ms| {
            sleep(Duration::from_millis(u64::from(ms)))
        });
        if r.as_ref().is_err_and(|e| e.0.starts_with("uinput:")) {
            // The device is gone: ask for a new one on the next prepare.
            self.dev = None;
        }
        r
    }

    fn check_actions(&mut self, actions: &[Action]) -> Result<(), InjectError> {
        let map = self
            .map
            .as_ref()
            .ok_or_else(|| InjectError("uinput device not ready".into()))?;
        resolve(map, actions, 0).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // evdev codes used below.
    const KEY_2: u16 = 3;
    const KEY_5: u16 = 6;
    const KEY_E: u16 = 18;
    const KEY_A: u16 = 30;
    const KEY_SEMICOLON: u16 = 39;
    const SHIFT: u16 = 42;
    const RIGHT_ALT: u16 = 100;

    fn map(layout: &str, variant: &str) -> CharMap {
        CharMap::compile(&Layout::new(layout, variant)).expect("the layout compiles")
    }

    #[derive(Default)]
    struct Rec {
        events: Vec<(u16, bool)>,
        syncs: usize,
        fail_after: Option<usize>,
    }

    impl Sink for Rec {
        fn key(&mut self, code: u16, down: bool) -> io::Result<()> {
            if self.fail_after.is_some_and(|n| self.events.len() >= n) {
                // Releases still go through so the cleanup can be seen.
                if down {
                    return Err(io::Error::other("gone"));
                }
            }
            self.events.push((code, down));
            Ok(())
        }

        fn sync(&mut self) -> io::Result<()> {
            self.syncs += 1;
            Ok(())
        }
    }

    fn typed(map: &CharMap, actions: &[Action]) -> (Result<(), InjectError>, Rec, Vec<u32>) {
        let mut rec = Rec::default();
        let mut pauses = vec![];
        let r = type_on(&mut rec, map, actions, 0, &mut |ms| pauses.push(ms));
        (r, rec, pauses)
    }

    #[test]
    fn us_layout_letters_digits_and_shifted_symbols() {
        let us = map("us", "");
        assert_eq!(
            us.stroke('a'),
            Some(&Stroke {
                mods: vec![],
                code: KEY_A
            })
        );
        assert_eq!(
            us.stroke('A'),
            Some(&Stroke {
                mods: vec![SHIFT],
                code: KEY_A
            })
        );
        assert_eq!(
            us.stroke('@'),
            Some(&Stroke {
                mods: vec![SHIFT],
                code: KEY_2
            })
        );
        assert_eq!(us.stroke('5').unwrap().code, KEY_5);
        assert_eq!(us.stroke(' ').unwrap().code, 57);
        assert!(
            us.stroke('漢').is_none(),
            "no Western layout types a Han character"
        );
        assert!(
            us.stroke('\n').is_none(),
            "control characters are never typed as text"
        );
    }

    #[test]
    fn spanish_layout_has_n_tilde_and_altgr_characters() {
        let es = map("es", "");
        assert_eq!(
            es.stroke('ñ'),
            Some(&Stroke {
                mods: vec![],
                code: KEY_SEMICOLON
            })
        );
        assert_eq!(
            es.stroke('Ñ'),
            Some(&Stroke {
                mods: vec![SHIFT],
                code: KEY_SEMICOLON
            })
        );
        assert_eq!(
            es.stroke('@'),
            Some(&Stroke {
                mods: vec![RIGHT_ALT],
                code: KEY_2
            })
        );
        assert_eq!(
            es.stroke('€'),
            Some(&Stroke {
                mods: vec![RIGHT_ALT],
                code: KEY_E
            })
        );
        assert_eq!(es.stroke('5').unwrap().mods, Vec::<u16>::new());
        // `"` is Shift+2 there, not Shift+'.
        assert_eq!(
            es.stroke('"').unwrap(),
            &Stroke {
                mods: vec![SHIFT],
                code: KEY_2
            }
        );
    }

    #[test]
    fn the_same_character_is_typed_by_different_keys_on_different_layouts() {
        let us = map("us", "").stroke('z').cloned().unwrap();
        let de = map("de", "").stroke('z').cloned().unwrap();
        assert_ne!(us.code, de.code, "QWERTZ puts z where QWERTY has y");
    }

    #[test]
    fn a_layout_that_does_not_exist_is_an_error_not_a_guess() {
        let e = CharMap::compile(&Layout::new("zz-nope", "")).err().unwrap();
        assert!(e.contains("zz-nope"));
    }

    #[test]
    fn events_press_and_release_in_matching_order_with_modifiers_around_the_key() {
        let es = map("es", "");
        let (r, rec, _) = typed(&es, &[Action::Text("Ña@".into())]);
        r.unwrap();
        assert_eq!(
            rec.events,
            vec![
                (SHIFT, true),
                (KEY_SEMICOLON, true),
                (KEY_SEMICOLON, false),
                (SHIFT, false),
                (KEY_A, true),
                (KEY_A, false),
                (RIGHT_ALT, true),
                (KEY_2, true),
                (KEY_2, false),
                (RIGHT_ALT, false),
            ]
        );
        assert_eq!(rec.syncs, 6, "two syncs per character");
    }

    #[test]
    fn named_keys_use_fixed_evdev_codes_whatever_the_layout() {
        for layout in ["us", "es", "de"] {
            let m = map(layout, "");
            let (r, rec, pauses) = typed(
                &m,
                &[
                    Action::Key {
                        key: Key::Enter,
                        mods: vec![],
                    },
                    Action::Key {
                        key: Key::Tab,
                        mods: vec![Modifier::Shift],
                    },
                    Action::Delay(30),
                    Action::Key {
                        key: Key::F(5),
                        mods: vec![Modifier::Ctrl, Modifier::Alt],
                    },
                    Action::Key {
                        key: Key::F(13),
                        mods: vec![],
                    },
                ],
            );
            r.unwrap();
            assert_eq!(pauses, vec![30]);
            let downs: Vec<u16> = rec.events.iter().filter(|e| e.1).map(|e| e.0).collect();
            assert_eq!(downs, vec![28, 42, 15, 29, 56, 63, 183]);
        }
    }

    #[test]
    fn a_text_with_one_untypable_character_types_nothing_at_all() {
        let us = map("us", "");
        let (r, rec, _) = typed(
            &us,
            &[
                Action::Key {
                    key: Key::Tab,
                    mods: vec![],
                },
                Action::Text("price 漢".into()),
                Action::Key {
                    key: Key::Enter,
                    mods: vec![],
                },
            ],
        );
        let e = r.unwrap_err();
        assert!(rec.events.is_empty(), "atomic: not even the Tab went out");
        assert!(e.0.contains("'us'"));
        assert!(
            !e.0.contains('漢') && !e.0.contains("price"),
            "scanned data is not in messages"
        );
    }

    #[test]
    fn an_untypable_character_is_found_before_the_first_piece_is_sent() {
        let mut inj = UinputInjector::new(Layout::new("us", ""));
        inj.map = Some(map("us", ""));
        inj.check_actions(&[Action::Text("a".into())]).unwrap();
        let e = inj
            .check_actions(&[Action::Text("a".into()), Action::Text("漢".into())])
            .unwrap_err();
        assert!(e.0.contains("'us'"));
    }

    #[test]
    fn typing_in_pieces_sends_the_same_keys_and_pauses() {
        let es = map("es", "");
        let whole = [Action::Text("Ña@".into())];
        let pieces = ["Ñ", "a", "@"].map(|c| Action::Text(c.into()));
        let send = |calls: &[&[Action]]| {
            let mut rec = Rec::default();
            let mut pauses = vec![];
            for actions in calls {
                type_on(&mut rec, &es, actions, 7, &mut |ms| pauses.push(ms)).unwrap();
            }
            (rec.events, rec.syncs, pauses)
        };
        let [a, b, c] = &pieces;
        assert_eq!(
            send(&[&whole]),
            send(&[
                std::slice::from_ref(a),
                std::slice::from_ref(b),
                std::slice::from_ref(c)
            ])
        );
    }

    #[test]
    fn a_failing_device_leaves_no_key_held() {
        let es = map("es", "");
        let mut rec = Rec {
            // Shift goes down, then the device fails on the key.
            fail_after: Some(1),
            ..Rec::default()
        };
        let r = type_on(&mut rec, &es, &[Action::Text("Ñ".into())], 0, &mut |_| {});
        assert!(r.unwrap_err().0.starts_with("uinput:"));
        let mut down = std::collections::HashSet::new();
        for (c, d) in &rec.events {
            if *d {
                down.insert(*c);
            } else {
                down.remove(c);
            }
        }
        assert!(down.is_empty(), "stuck keys: {down:?}");
    }

    #[test]
    fn per_character_delay_goes_between_characters() {
        let us = map("us", "");
        let mut rec = Rec::default();
        let mut pauses = vec![];
        type_on(&mut rec, &us, &[Action::Text("ab".into())], 7, &mut |ms| {
            pauses.push(ms)
        })
        .unwrap();
        assert_eq!(pauses, vec![7, 7]);
    }

    #[test]
    fn locale1_lists_give_the_first_layout() {
        assert_eq!(
            first_layout("es,us", ",dvorak"),
            Some(Layout::new("es", ""))
        );
        assert_eq!(
            first_layout("us,es", "dvorak,"),
            Some(Layout::new("us", "dvorak"))
        );
        assert_eq!(first_layout("", ""), None);
        assert_eq!(
            first_layout(" de ", "nodeadkeys").unwrap().label(),
            "de(nodeadkeys)"
        );
    }

    #[test]
    fn the_ioctl_numbers_are_the_kernels() {
        // From linux/uinput.h on x86_64 and aarch64.
        assert_eq!(UI_DEV_CREATE, 0x5501);
        assert_eq!(UI_DEV_DESTROY, 0x5502);
        assert_eq!(UI_DEV_SETUP, 0x405c_5503);
        assert_eq!(UI_SET_EVBIT, 0x4004_5564);
        assert_eq!(UI_SET_KEYBIT, 0x4004_5565);
        assert_eq!(std::mem::size_of::<UinputSetup>(), 92);
    }
}

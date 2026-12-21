//! The parts of the macOS backend that need no macOS: virtual key codes, modifier flags,
//! UTF-16 chunks and the plan of a scan. They live apart so the tests run everywhere.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::{Action, Key, Modifier};

/// `CGEventFlags` masks (Quartz `CGEventTypes.h`).
pub(crate) const FLAG_SHIFT: u64 = 0x0002_0000;
pub(crate) const FLAG_CONTROL: u64 = 0x0004_0000;
pub(crate) const FLAG_ALTERNATE: u64 = 0x0008_0000;
pub(crate) const FLAG_COMMAND: u64 = 0x0010_0000;

/// Every physical modifier that must be up before typing.
pub(crate) const FLAGS_ANY_MODIFIER: u64 =
    FLAG_SHIFT | FLAG_CONTROL | FLAG_ALTERNATE | FLAG_COMMAND;

/// Most UTF-16 units one keyboard event carries reliably.
pub const MAX_UNITS: usize = 20;

/// `AXError` values (`AXError.h`) that say there is nothing to return, rather than that the
/// query failed.
pub(crate) const AX_ATTRIBUTE_UNSUPPORTED: i32 = -25205;
pub(crate) const AX_NOT_IMPLEMENTED: i32 = -25208;
pub(crate) const AX_NO_VALUE: i32 = -25212;

/// The identity of what has focus: the process, and the hash of its focused window as the
/// query for it answered (`Err` holds the `AXError`). An application with no window to report
/// has an identity of its own, so it can be typed into. A query that failed (no answer in
/// time, above all) gives `None`: unknown, which is not the same as another window.
pub(crate) fn focus_identity(pid: i32, window: Result<usize, i32>) -> Option<String> {
    match window {
        Ok(hash) => Some(format!("{pid}:{hash:x}")),
        Err(AX_NO_VALUE | AX_ATTRIBUTE_UNSUPPORTED | AX_NOT_IMPLEMENTED) => {
            Some(format!("{pid}:-"))
        }
        Err(_) => None,
    }
}

/// Virtual key code (`kVK_*`) of a profile key, or `None` if a Mac keyboard has no such key.
pub(crate) fn virtual_key(k: Key) -> Option<u16> {
    Some(match k {
        Key::Enter => 0x24,
        Key::Tab => 0x30,
        Key::Space => 0x31,
        Key::Backspace => 0x33,
        Key::Escape => 0x35,
        Key::Delete => 0x75,
        // There is no Insert key; the Help key sits in its place on extended keyboards.
        Key::Insert => 0x72,
        Key::Home => 0x73,
        Key::PageUp => 0x74,
        Key::End => 0x77,
        Key::PageDown => 0x79,
        Key::Left => 0x7b,
        Key::Right => 0x7c,
        Key::Down => 0x7d,
        Key::Up => 0x7e,
        Key::F(n) => {
            const F: [u16; 20] = [
                0x7a, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64, 0x65, 0x6d, 0x67, 0x6f, 0x69, 0x6b,
                0x71, 0x6a, 0x40, 0x4f, 0x50, 0x5a,
            ];
            return F.get(usize::from(n).checked_sub(1)?).copied();
        }
    })
}

pub(crate) fn mod_flags(mods: &[Modifier]) -> u64 {
    mods.iter().fold(0, |acc, m| {
        acc | match m {
            Modifier::Shift => FLAG_SHIFT,
            Modifier::Ctrl => FLAG_CONTROL,
            Modifier::Alt => FLAG_ALTERNATE,
            Modifier::Meta => FLAG_COMMAND,
        }
    })
}

/// Splits `text` into pieces of at most `max` UTF-16 units, never inside a character (and so
/// never inside a surrogate pair).
pub(crate) fn utf16_chunks(text: &str, max: usize) -> Vec<Vec<u16>> {
    let mut out: Vec<Vec<u16>> = Vec::new();
    let mut cur: Vec<u16> = Vec::new();
    let mut buf = [0u16; 2];
    for c in text.chars() {
        let units = c.encode_utf16(&mut buf);
        if !cur.is_empty() && cur.len() + units.len() > max {
            out.push(std::mem::take(&mut cur));
        }
        cur.extend_from_slice(units);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// One step of a scan on macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Step {
    /// Text typed as Unicode, whatever the keyboard layout.
    Unicode(Vec<u16>),
    Key {
        code: u16,
        flags: u64,
    },
    Wait(u32),
}

/// The whole scan as steps, or the reason it cannot be typed. Nothing is typed before this
/// succeeds, so a profile with a key a Mac does not have fails the scan with nothing typed.
pub(crate) fn plan(actions: &[Action], char_delay_ms: u32) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for a in actions {
        match a {
            Action::Text(t) if char_delay_ms == 0 => {
                steps.extend(utf16_chunks(t, MAX_UNITS).into_iter().map(Step::Unicode));
            }
            Action::Text(t) => {
                for chunk in utf16_chunks(t, 2) {
                    // One character at a time (two units at most), with the pause after it.
                    for piece in single_chars(&chunk) {
                        steps.push(Step::Unicode(piece));
                        steps.push(Step::Wait(char_delay_ms));
                    }
                }
            }
            Action::Key { key, mods } => {
                let code = virtual_key(*key).ok_or_else(|| {
                    format!("the key {} does not exist on a Mac keyboard", key.name())
                })?;
                steps.push(Step::Key {
                    code,
                    flags: mod_flags(mods),
                });
            }
            Action::Delay(ms) => steps.push(Step::Wait(*ms)),
        }
    }
    Ok(steps)
}

/// The characters of a UTF-16 slice, one `Vec` each (a surrogate pair stays together).
fn single_chars(units: &[u16]) -> Vec<Vec<u16>> {
    char::decode_utf16(units.iter().copied())
        .filter_map(Result::ok)
        .map(|c| {
            let mut b = [0u16; 2];
            c.encode_utf16(&mut b).to_vec()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_without_a_window_is_told_from_a_query_that_failed() {
        assert_eq!(focus_identity(7, Ok(0xab)).as_deref(), Some("7:ab"));
        for nothing in [-25212, -25205, -25208] {
            assert_eq!(focus_identity(7, Err(nothing)).as_deref(), Some("7:-"));
        }
        // Cannot complete (the app did not answer), invalid element, API disabled, failure.
        for failed in [-25204, -25202, -25211, -25200] {
            assert_eq!(focus_identity(7, Err(failed)), None);
        }
        assert_ne!(focus_identity(7, Ok(0)), focus_identity(7, Err(-25212)));
    }

    #[test]
    fn chunks_are_at_most_20_units_and_never_split_a_character() {
        let text = "a".repeat(45);
        let chunks = utf16_chunks(&text, MAX_UNITS);
        assert_eq!(
            chunks.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![20, 20, 5]
        );
        let joined: Vec<u16> = chunks.concat();
        assert_eq!(String::from_utf16(&joined).unwrap(), text);

        // 19 units, then an emoji of 2 units: it must start a new chunk, not be cut.
        let text = format!("{}😀z", "b".repeat(19));
        let chunks = utf16_chunks(&text, MAX_UNITS);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].len(), 19);
        assert_eq!(String::from_utf16(&chunks[1]).unwrap(), "😀z");
        for c in &chunks {
            assert!(String::from_utf16(c).is_ok(), "every chunk is valid UTF-16");
        }
        assert!(utf16_chunks("", MAX_UNITS).is_empty());
    }

    #[test]
    fn text_with_accents_and_symbols_is_one_unicode_step() {
        let steps = plan(&[Action::Text("Ñandú €5 a@b.es".into())], 0).unwrap();
        assert_eq!(steps.len(), 1);
        let Step::Unicode(u) = &steps[0] else {
            panic!()
        };
        assert_eq!(String::from_utf16(u).unwrap(), "Ñandú €5 a@b.es");
    }

    #[test]
    fn a_character_delay_types_one_character_at_a_time() {
        let steps = plan(&[Action::Text("a😀".into())], 4).unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Unicode(vec![0x61]),
                Step::Wait(4),
                Step::Unicode("😀".encode_utf16().collect()),
                Step::Wait(4),
            ]
        );
    }

    #[test]
    fn keys_use_virtual_codes_and_modifiers_become_flags() {
        let steps = plan(
            &[
                Action::Key {
                    key: Key::Enter,
                    mods: vec![],
                },
                Action::Key {
                    key: Key::Tab,
                    mods: vec![Modifier::Shift],
                },
                Action::Delay(15),
                Action::Key {
                    key: Key::F(5),
                    mods: vec![Modifier::Ctrl, Modifier::Meta],
                },
            ],
            0,
        )
        .unwrap();
        assert_eq!(
            steps,
            vec![
                Step::Key {
                    code: 0x24,
                    flags: 0
                },
                Step::Key {
                    code: 0x30,
                    flags: FLAG_SHIFT
                },
                Step::Wait(15),
                Step::Key {
                    code: 0x60,
                    flags: FLAG_CONTROL | FLAG_COMMAND
                },
            ]
        );
    }

    #[test]
    fn a_key_a_mac_does_not_have_fails_the_whole_scan_before_anything_is_typed() {
        for n in [21u8, 24] {
            let r = plan(
                &[
                    Action::Text("A".into()),
                    Action::Key {
                        key: Key::F(n),
                        mods: vec![],
                    },
                ],
                0,
            );
            assert!(r.unwrap_err().contains(&format!("F{n}")));
        }
        assert!(virtual_key(Key::F(20)).is_some());
        assert!(virtual_key(Key::F(0)).is_none());
    }

    #[test]
    fn every_named_key_has_a_distinct_code() {
        let keys = [
            Key::Enter,
            Key::Tab,
            Key::Escape,
            Key::Backspace,
            Key::Delete,
            Key::Insert,
            Key::Home,
            Key::End,
            Key::PageUp,
            Key::PageDown,
            Key::Up,
            Key::Down,
            Key::Left,
            Key::Right,
            Key::Space,
        ];
        let mut codes: Vec<u16> = keys.iter().filter_map(|k| virtual_key(*k)).collect();
        codes.extend((1..=20).filter_map(|n| virtual_key(Key::F(n))));
        let n = codes.len();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), n);
        assert_eq!(virtual_key(Key::Enter), Some(0x24));
        assert_eq!(virtual_key(Key::Backspace), Some(0x33));
    }
}

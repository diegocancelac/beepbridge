//! Named keys and modifiers, with their X keysyms (used by X11 and the Wayland portal).

/// Keys a profile can press (SPEC §8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Enter,
    Tab,
    Escape,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    PageUp,
    PageDown,
    Up,
    Down,
    Left,
    Right,
    Space,
    /// F1–F24.
    F(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

impl Key {
    /// Parses the profile name of a key (`"Enter"`, `"F5"`…).
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "Enter" => Key::Enter,
            "Tab" => Key::Tab,
            "Escape" => Key::Escape,
            "Backspace" => Key::Backspace,
            "Delete" => Key::Delete,
            "Insert" => Key::Insert,
            "Home" => Key::Home,
            "End" => Key::End,
            "PageUp" => Key::PageUp,
            "PageDown" => Key::PageDown,
            "Up" => Key::Up,
            "Down" => Key::Down,
            "Left" => Key::Left,
            "Right" => Key::Right,
            "Space" => Key::Space,
            f if f.starts_with('F') => {
                let n: u8 = f[1..].parse().ok()?;
                if !(1..=24).contains(&n) || f[1..].starts_with('0') {
                    return None;
                }
                Key::F(n)
            }
            _ => return None,
        })
    }

    /// The profile name of the key (`"Enter"`, `"F5"`…), the inverse of [`Key::parse`].
    pub fn name(self) -> String {
        match self {
            Key::Enter => "Enter".into(),
            Key::Tab => "Tab".into(),
            Key::Escape => "Escape".into(),
            Key::Backspace => "Backspace".into(),
            Key::Delete => "Delete".into(),
            Key::Insert => "Insert".into(),
            Key::Home => "Home".into(),
            Key::End => "End".into(),
            Key::PageUp => "PageUp".into(),
            Key::PageDown => "PageDown".into(),
            Key::Up => "Up".into(),
            Key::Down => "Down".into(),
            Key::Left => "Left".into(),
            Key::Right => "Right".into(),
            Key::Space => "Space".into(),
            Key::F(n) => format!("F{n}"),
        }
    }

    /// X keysym.
    pub fn keysym(self) -> u32 {
        match self {
            Key::Enter => 0xff0d,
            Key::Tab => 0xff09,
            Key::Escape => 0xff1b,
            Key::Backspace => 0xff08,
            Key::Delete => 0xffff,
            Key::Insert => 0xff63,
            Key::Home => 0xff50,
            Key::End => 0xff57,
            Key::PageUp => 0xff55,
            Key::PageDown => 0xff56,
            Key::Left => 0xff51,
            Key::Up => 0xff52,
            Key::Right => 0xff53,
            Key::Down => 0xff54,
            Key::Space => 0x0020,
            Key::F(n) => 0xffbe + u32::from(n) - 1,
        }
    }
}

impl Modifier {
    pub fn name(self) -> &'static str {
        match self {
            Modifier::Ctrl => "Ctrl",
            Modifier::Alt => "Alt",
            Modifier::Shift => "Shift",
            Modifier::Meta => "Meta",
        }
    }

    /// X keysym of the left variant.
    pub fn keysym(self) -> u32 {
        match self {
            Modifier::Ctrl => 0xffe3,
            Modifier::Alt => 0xffe9,
            Modifier::Shift => 0xffe1,
            Modifier::Meta => 0xffeb,
        }
    }
}

/// X keysym for a character: Latin-1 maps directly, everything else uses the Unicode range.
pub fn char_keysym(c: char) -> u32 {
    let cp = c as u32;
    if (0x20..=0x7e).contains(&cp) || (0xa0..=0xff).contains(&cp) {
        cp
    } else {
        0x0100_0000 | cp
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_all_profile_keys() {
        for name in [
            "Enter",
            "Tab",
            "Escape",
            "Backspace",
            "Delete",
            "Insert",
            "Home",
            "End",
            "PageUp",
            "PageDown",
            "Up",
            "Down",
            "Left",
            "Right",
            "Space",
            "F1",
            "F12",
            "F24",
        ] {
            assert!(Key::parse(name).is_some(), "{name}");
        }
        for bad in ["F0", "F25", "F01", "enter", "Hyper", ""] {
            assert!(Key::parse(bad).is_none(), "{bad}");
        }
        for name in ["Enter", "PageDown", "Space", "F1", "F24"] {
            assert_eq!(Key::parse(name).unwrap().name(), name);
        }
        assert_eq!(Key::F(1).keysym(), 0xffbe);
        assert_eq!(Key::F(24).keysym(), 0xffd5);
    }

    #[test]
    fn char_keysyms() {
        assert_eq!(char_keysym('A'), 0x41);
        assert_eq!(char_keysym('ñ'), 0xf1);
        assert_eq!(char_keysym('€'), 0x0100_20ac);
        assert_eq!(char_keysym('😀'), 0x0101_f600);
    }
}

//! Profile data model (SPEC §8). Profiles are defined on the PC and pushed to phones as a
//! read-only cache. Rendering a scan into keystrokes happens on the PC only.

use serde::{Deserialize, Serialize};

/// ID of the built-in profile.
pub const DEFAULT_PROFILE_ID: &str = "default";
/// Default `max_len` in characters.
pub const DEFAULT_MAX_LEN: u32 = 512;
/// Hard cap for `max_len`.
pub const HARD_MAX_LEN: u32 = 4096;
/// Longest profile or field ID, in bytes.
pub const MAX_ID_BYTES: usize = 64;
/// Largest allowed delay token or per-character delay, in milliseconds.
pub const MAX_DELAY_MS: u32 = 10_000;
/// Longest profile name, in characters.
pub const MAX_NAME_CHARS: usize = 64;
/// Most tokens in `before` or in `after`.
pub const MAX_TOKENS: usize = 64;
/// Longest `text` token, in characters.
pub const MAX_TEXT_CHARS: usize = 256;

/// Named keys a profile may press.
pub const KEYS: &[&str] = &[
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
    "F2",
    "F3",
    "F4",
    "F5",
    "F6",
    "F7",
    "F8",
    "F9",
    "F10",
    "F11",
    "F12",
    "F13",
    "F14",
    "F15",
    "F16",
    "F17",
    "F18",
    "F19",
    "F20",
    "F21",
    "F22",
    "F23",
    "F24",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modifier {
    Ctrl,
    Alt,
    Shift,
    Meta,
}

/// One element of `before` / `after`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Token {
    Text {
        text: String,
    },
    Key {
        key: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        mods: Vec<Modifier>,
    },
    Field {
        field: String,
    },
    Delay {
        delay_ms: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldType {
    Text,
    Number,
    Choice,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldMode {
    Each,
    Batch,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDef {
    pub id: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: FieldType,
    pub mode: FieldMode,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
}

/// How control characters (U+0000–U+001F, U+007F–U+009F) in scanned values are handled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ControlPolicy {
    #[default]
    Strip,
    Space,
    Map,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Charset {
    Digits,
    Alnum,
    AsciiPrintable,
    #[default]
    Unicode,
}

/// Replacement for one control character when the policy is `map`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ControlMapping {
    Key { key: String },
    Text { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodeRules {
    #[serde(default)]
    pub control: ControlPolicy,
    /// Only used with `control: map`. Keys are control characters as `U+001D` style names.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub map: std::collections::BTreeMap<String, ControlMapping>,
    #[serde(default)]
    pub charset: Charset,
    #[serde(default = "default_max_len")]
    pub max_len: u32,
    #[serde(default = "default_true")]
    pub trim: bool,
}

fn default_max_len() -> u32 {
    DEFAULT_MAX_LEN
}

fn default_true() -> bool {
    true
}

impl Default for CodeRules {
    fn default() -> Self {
        Self {
            control: ControlPolicy::Strip,
            map: Default::default(),
            charset: Charset::Unicode,
            max_len: DEFAULT_MAX_LEN,
            trim: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub before: Vec<Token>,
    #[serde(default)]
    pub after: Vec<Token>,
    #[serde(default)]
    pub fields: Vec<FieldDef>,
    #[serde(default)]
    pub code: CodeRules,
    #[serde(default)]
    pub char_delay_ms: u32,
    #[serde(default)]
    pub scan_delay_ms: u32,
}

/// The full profile set with its global revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileSet {
    pub rev: u64,
    pub items: Vec<Profile>,
}

impl Default for ProfileSet {
    fn default() -> Self {
        Self {
            rev: 1,
            items: vec![Profile::builtin_default()],
        }
    }
}

impl ProfileSet {
    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.items.iter().find(|p| p.id == id)
    }

    /// Checks every profile, that IDs are unique and that the built-in profile is present.
    pub fn validate(&self) -> Result<(), String> {
        for (i, p) in self.items.iter().enumerate() {
            p.validate()?;
            if self.items[..i].iter().any(|q| q.id == p.id) {
                return Err("duplicate profile id".into());
            }
        }
        if self.get(DEFAULT_PROFILE_ID).is_none() {
            return Err("the default profile is missing".into());
        }
        Ok(())
    }
}

impl Profile {
    /// Built-in "Default" profile: the code followed by Enter. Cannot be deleted.
    pub fn builtin_default() -> Self {
        Self {
            id: DEFAULT_PROFILE_ID.into(),
            name: "Default".into(),
            before: vec![],
            after: vec![Token::Key {
                key: "Enter".into(),
                mods: vec![],
            }],
            fields: vec![],
            code: CodeRules::default(),
            char_delay_ms: 0,
            scan_delay_ms: 0,
        }
    }

    /// True when the profile asks for fields. Phones before phase 3 cannot fill them in, so
    /// they list such profiles without letting the user pick them.
    pub fn needs_fields(&self) -> bool {
        !self.fields.is_empty()
    }

    /// Checks internal consistency. Returns a human-readable problem.
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() || self.id.len() > MAX_ID_BYTES {
            return Err("profile id must have 1 to 64 bytes".into());
        }
        if self.name.trim().is_empty() {
            return Err("profile name is empty".into());
        }
        if self.name.chars().count() > MAX_NAME_CHARS || self.name.chars().any(char::is_control) {
            return Err(format!(
                "profile name must have at most {MAX_NAME_CHARS} printable characters"
            ));
        }
        if self.before.len() > MAX_TOKENS || self.after.len() > MAX_TOKENS {
            return Err(format!(
                "at most {MAX_TOKENS} tokens before and after the code"
            ));
        }
        if self.code.max_len == 0 || self.code.max_len > HARD_MAX_LEN {
            return Err(format!("max_len must be 1..={HARD_MAX_LEN}"));
        }
        if self.char_delay_ms > MAX_DELAY_MS || self.scan_delay_ms > MAX_DELAY_MS {
            return Err("delay too long".into());
        }
        for f in &self.fields {
            if f.id.is_empty() || f.id.len() > MAX_ID_BYTES {
                return Err("field id must have 1 to 64 bytes".into());
            }
            if f.kind == FieldType::Choice && f.options.is_empty() {
                return Err(format!("choice field {:?} has no options", f.id));
            }
        }
        for t in self.before.iter().chain(&self.after) {
            match t {
                Token::Key { key, .. } if !KEYS.contains(&key.as_str()) => {
                    return Err(format!("unknown key {key:?}"));
                }
                Token::Field { field } if !self.fields.iter().any(|f| &f.id == field) => {
                    return Err(format!("token refers to unknown field {field:?}"));
                }
                Token::Delay { delay_ms } if *delay_ms > MAX_DELAY_MS => {
                    return Err("delay too long".into());
                }
                // Key presses come only from `key` tokens (SPEC §5.6): text never carries
                // control characters, so a pasted newline cannot become an Enter.
                Token::Text { text }
                    if text.chars().count() > MAX_TEXT_CHARS
                        || text.chars().any(|c| c.is_control()) =>
                {
                    return Err(format!(
                        "text tokens have at most {MAX_TEXT_CHARS} characters and no control characters"
                    ));
                }
                _ => {}
            }
        }
        for m in self.code.map.values() {
            if let ControlMapping::Key { key } = m
                && !KEYS.contains(&key.as_str())
            {
                return Err(format!("unknown key {key:?} in control map"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spec_example_parses() {
        let raw = r#"{
          "id": "3f0c", "name": "Inventory",
          "before": [{"text": "LOT-"}, {"field": "lot"}, {"key": "Tab"}],
          "after":  [{"key": "Tab"}, {"field": "qty"}, {"key": "Enter", "mods": ["ctrl"]}, {"delay_ms": 200}],
          "fields": [
            {"id": "lot", "label": "Lot", "type": "text", "mode": "batch", "required": true},
            {"id": "qty", "label": "Quantity", "type": "number", "mode": "each", "default": "1"}
          ],
          "code": {"control": "strip", "charset": "unicode", "max_len": 512, "trim": true},
          "char_delay_ms": 0, "scan_delay_ms": 0
        }"#;
        let p: Profile = serde_json::from_str(raw).unwrap();
        assert_eq!(
            p.before[0],
            Token::Text {
                text: "LOT-".into()
            }
        );
        assert_eq!(
            p.before[1],
            Token::Field {
                field: "lot".into()
            }
        );
        assert_eq!(
            p.after[2],
            Token::Key {
                key: "Enter".into(),
                mods: vec![Modifier::Ctrl]
            }
        );
        assert_eq!(p.after[3], Token::Delay { delay_ms: 200 });
        assert!(p.validate().is_ok());
    }

    #[test]
    fn default_profile() {
        let p = Profile::builtin_default();
        assert!(p.validate().is_ok());
        let json = serde_json::to_string(&p).unwrap();
        let back: Profile = serde_json::from_str(&json).unwrap();
        assert_eq!(back, p);
        assert_eq!(ProfileSet::default().get(DEFAULT_PROFILE_ID), Some(&p));
    }

    #[test]
    fn validation_catches_problems() {
        let mut p = Profile::builtin_default();
        p.after = vec![Token::Key {
            key: "Hyper".into(),
            mods: vec![],
        }];
        assert!(p.validate().is_err());
        let mut p = Profile::builtin_default();
        p.code.max_len = HARD_MAX_LEN + 1;
        assert!(p.validate().is_err());
        let mut p = Profile::builtin_default();
        p.after = vec![Token::Field {
            field: "nope".into(),
        }];
        assert!(p.validate().is_err());
    }

    #[test]
    fn text_tokens_cannot_carry_key_presses() {
        let mut p = Profile::builtin_default();
        for bad in ["a\nb", "tab\there", "esc\u{1b}", "\u{7f}", "c1\u{85}"] {
            p.before = vec![Token::Text { text: bad.into() }];
            assert!(p.validate().is_err(), "{bad:?}");
        }
        p.before = vec![Token::Text {
            text: "LOT-Ñ €".into(),
        }];
        assert!(p.validate().is_ok());
        p.before = vec![Token::Text {
            text: "x".repeat(MAX_TEXT_CHARS + 1),
        }];
        assert!(p.validate().is_err());
    }

    #[test]
    fn names_and_token_counts_are_bounded() {
        let mut p = Profile::builtin_default();
        p.name = "n".repeat(MAX_NAME_CHARS + 1);
        assert!(p.validate().is_err());
        p.name = "two\nlines".into();
        assert!(p.validate().is_err());
        let mut p = Profile::builtin_default();
        p.before = vec![Token::Delay { delay_ms: 1 }; MAX_TOKENS + 1];
        assert!(p.validate().is_err());
    }

    #[test]
    fn set_validation_needs_unique_ids_and_the_default() {
        let mut set = ProfileSet::default();
        assert!(set.validate().is_ok());
        set.items.push(Profile::builtin_default());
        assert!(set.validate().is_err(), "duplicate id");
        set.items.clear();
        assert!(set.validate().is_err(), "no default");
    }
}

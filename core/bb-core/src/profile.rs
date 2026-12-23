//! Profile data model (SPEC §8). Profiles are defined on the PC and pushed to phones as a
//! read-only cache. Rendering a scan into keystrokes happens on the PC only.

use std::fmt;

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
/// Most fields of one profile.
pub const MAX_PROFILE_FIELDS: usize = 16;
/// Longest field label, in characters.
pub const MAX_LABEL_CHARS: usize = 64;
/// Most options of a `choice` field.
pub const MAX_OPTIONS: usize = 50;
/// Longest option of a `choice` field, in characters.
pub const MAX_OPTION_CHARS: usize = 64;
/// Longest field value or default, in characters. With [`MAX_PROFILE_FIELDS`] it keeps a
/// scan inside one frame.
pub const MAX_FIELD_VALUE_CHARS: usize = 256;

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

/// Whether `s` is a value of a `number` field: digits with an optional minus sign and an
/// optional decimal part after a point or a comma.
pub fn is_number(s: &str) -> bool {
    let s = s.strip_prefix('-').unwrap_or(s);
    let (whole, decimals) = match s.split_once(['.', ',']) {
        Some((w, d)) => (w, Some(d)),
        None => (s, None),
    };
    let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
    digits(whole) && decimals.is_none_or(digits)
}

impl FieldDef {
    /// Whether a non-empty value fits the field. Says nothing about its length.
    pub fn accepts(&self, value: &str) -> bool {
        match self.kind {
            FieldType::Text => true,
            FieldType::Number => is_number(value),
            FieldType::Choice => self.options.iter().any(|o| o == value),
        }
    }
}

/// What is wrong with a field definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldProblem {
    /// More than [`MAX_PROFILE_FIELDS`] fields.
    TooMany,
    Id,
    DuplicateId,
    Label,
    /// A `choice` field without options, or with a blank, repeated or too long one.
    Options,
    /// The default does not fit the field.
    Default,
}

/// The first broken field definition of a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldError {
    pub problem: FieldProblem,
    /// Position of the field in `fields`.
    pub index: usize,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let n = self.index + 1;
        match self.problem {
            FieldProblem::TooMany => write!(f, "at most {MAX_PROFILE_FIELDS} fields"),
            FieldProblem::Id => write!(f, "field {n}: the id must have 1 to {MAX_ID_BYTES} bytes"),
            FieldProblem::DuplicateId => write!(f, "field {n}: the id is used twice"),
            FieldProblem::Label => write!(
                f,
                "field {n}: the label must have 1 to {MAX_LABEL_CHARS} printable characters"
            ),
            FieldProblem::Options => write!(
                f,
                "field {n}: a choice needs 1 to {MAX_OPTIONS} different options of up to {MAX_OPTION_CHARS} characters"
            ),
            FieldProblem::Default => write!(f, "field {n}: the default value does not fit it"),
        }
    }
}

/// Text shown or typed: not blank, bounded, on one line and without control characters.
fn printable(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(breaks_text)
}

/// A control character, or the Unicode line and paragraph separators: none of them is ever
/// part of a field value.
fn breaks_text(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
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

    /// Checks the field definitions. An empty `default` means none, and `options` of a
    /// field that is not a `choice` are ignored.
    pub fn check_fields(&self) -> Result<(), FieldError> {
        let fail = |problem, index| Err(FieldError { problem, index });
        if self.fields.len() > MAX_PROFILE_FIELDS {
            return fail(FieldProblem::TooMany, MAX_PROFILE_FIELDS);
        }
        for (i, f) in self.fields.iter().enumerate() {
            if f.id.is_empty() || f.id.len() > MAX_ID_BYTES || f.id.chars().any(char::is_control) {
                return fail(FieldProblem::Id, i);
            }
            if self.fields[..i].iter().any(|g| g.id == f.id) {
                return fail(FieldProblem::DuplicateId, i);
            }
            if !printable(&f.label, MAX_LABEL_CHARS) {
                return fail(FieldProblem::Label, i);
            }
            if f.kind == FieldType::Choice
                && (f.options.is_empty()
                    || f.options.len() > MAX_OPTIONS
                    || f.options.iter().enumerate().any(|(j, o)| {
                        !printable(o, MAX_OPTION_CHARS) || f.options[..j].contains(o)
                    }))
            {
                return fail(FieldProblem::Options, i);
            }
            if let Some(d) = f.default.as_deref().filter(|d| !d.is_empty())
                && (d.chars().count() > MAX_FIELD_VALUE_CHARS
                    || d.chars().any(breaks_text)
                    || !f.accepts(d))
            {
                return fail(FieldProblem::Default, i);
            }
        }
        Ok(())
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
        self.check_fields().map_err(|e| e.to_string())?;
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

    fn field(id: &str, kind: FieldType) -> FieldDef {
        FieldDef {
            id: id.into(),
            label: "Lot".into(),
            kind,
            mode: FieldMode::Each,
            required: true,
            default: None,
            options: vec![],
        }
    }

    fn problem_of(fields: Vec<FieldDef>) -> Option<(FieldProblem, usize)> {
        let mut p = Profile::builtin_default();
        p.fields = fields;
        assert_eq!(p.validate().is_ok(), p.check_fields().is_ok());
        p.check_fields().err().map(|e| (e.problem, e.index))
    }

    #[test]
    fn field_definitions_are_checked() {
        let text = field("a", FieldType::Text);
        assert_eq!(problem_of(vec![text.clone()]), None);

        let many: Vec<_> = (0..=MAX_PROFILE_FIELDS)
            .map(|i| field(&i.to_string(), FieldType::Text))
            .collect();
        assert_eq!(
            problem_of(many[..MAX_PROFILE_FIELDS].to_vec()),
            None,
            "the limit itself is fine"
        );
        assert_eq!(problem_of(many).unwrap().0, FieldProblem::TooMany);

        for bad in ["", "a\nb", &"x".repeat(MAX_ID_BYTES + 1)] {
            assert_eq!(
                problem_of(vec![field(bad, FieldType::Text)]),
                Some((FieldProblem::Id, 0)),
                "{bad:?}"
            );
        }
        assert_eq!(
            problem_of(vec![text.clone(), field("a", FieldType::Number)]),
            Some((FieldProblem::DuplicateId, 1))
        );
        for bad in ["", "  ", "two\nlines", &"x".repeat(MAX_LABEL_CHARS + 1)] {
            let mut f = text.clone();
            f.label = bad.into();
            assert_eq!(
                problem_of(vec![f]),
                Some((FieldProblem::Label, 0)),
                "{bad:?}"
            );
        }
    }

    /// The phone and the renderer take U+2028 and U+2029 out of a value, so a label, option
    /// or default that holds one could never be given back.
    #[test]
    fn line_and_paragraph_separators_are_not_printable() {
        for c in ['\u{2028}', '\u{2029}'] {
            let with = format!("a{c}b");
            let mut label = field("a", FieldType::Text);
            label.label = with.clone();
            assert_eq!(problem_of(vec![label]), Some((FieldProblem::Label, 0)));
            let mut option = field("a", FieldType::Choice);
            option.options = vec![with.clone()];
            assert_eq!(problem_of(vec![option]), Some((FieldProblem::Options, 0)));
            let mut default = field("a", FieldType::Text);
            default.default = Some(with);
            assert_eq!(problem_of(vec![default]), Some((FieldProblem::Default, 0)));
        }
    }

    #[test]
    fn choice_options_and_defaults_are_checked() {
        let choice = |options: &[&str]| {
            let mut f = field("c", FieldType::Choice);
            f.options = options.iter().map(|o| (*o).to_owned()).collect();
            f
        };
        assert_eq!(problem_of(vec![choice(&["A", "B"])]), None);
        let long = "x".repeat(MAX_OPTION_CHARS + 1);
        for bad in [&[][..], &[""], &[" "], &["A", "A"], &["a\tb"], &[&long]] {
            assert_eq!(
                problem_of(vec![choice(bad)]),
                Some((FieldProblem::Options, 0)),
                "{bad:?}"
            );
        }
        let numbers: Vec<String> = (0..=MAX_OPTIONS).map(|i| i.to_string()).collect();
        let many: Vec<&str> = numbers.iter().map(String::as_str).collect();
        assert!(problem_of(vec![choice(&many)]).is_some());

        let mut f = choice(&["A", "B"]);
        f.default = Some("B".into());
        assert_eq!(problem_of(vec![f.clone()]), None);
        f.default = Some("C".into());
        assert_eq!(
            problem_of(vec![f.clone()]),
            Some((FieldProblem::Default, 0))
        );
        f.default = Some(String::new());
        assert_eq!(problem_of(vec![f]), None, "an empty default is none");

        let mut n = field("n", FieldType::Number);
        n.default = Some("one".into());
        assert_eq!(problem_of(vec![n]), Some((FieldProblem::Default, 0)));
        let mut t = field("t", FieldType::Text);
        t.default = Some("a\nb".into());
        assert_eq!(
            problem_of(vec![t.clone()]),
            Some((FieldProblem::Default, 0))
        );
        t.default = Some("x".repeat(MAX_FIELD_VALUE_CHARS + 1));
        assert_eq!(problem_of(vec![t]), Some((FieldProblem::Default, 0)));
    }

    #[test]
    fn numbers() {
        for ok in ["0", "12", "-3", "1.5", "1,5", "-0,25"] {
            assert!(is_number(ok), "{ok}");
        }
        for bad in [
            "", "-", "1.", ".5", "1,000.5", "1e3", "+1", " 1", "1 ", "٣", "0x1",
        ] {
            assert!(!is_number(bad), "{bad:?}");
        }
    }

    #[test]
    fn unknown_field_types_and_modes_do_not_parse() {
        for bad in [
            r#"{"id":"a","label":"A","type":"date","mode":"each"}"#,
            r#"{"id":"a","label":"A","type":"text","mode":"once"}"#,
        ] {
            assert!(serde_json::from_str::<FieldDef>(bad).is_err(), "{bad}");
        }
    }
}

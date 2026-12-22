//! Renders a scan into injector actions using the PC's own copy of the profile (SPEC §5.6,
//! §8). Phone data is only ever typed as text; key presses come from the profile.

use std::collections::BTreeMap;

use bb_core::msg::{Reason, Scan};
use bb_core::profile::{
    Charset, CodeRules, ControlMapping, ControlPolicy, FieldDef, FieldType, HARD_MAX_LEN,
    MAX_FIELD_VALUE_CHARS, Profile, ProfileSet, Token,
};
use bb_inject::{Action, Key, Modifier};

fn is_control(c: char) -> bool {
    let cp = c as u32;
    cp <= 0x1f || (0x7f..=0x9f).contains(&cp)
}

fn map_modifier(m: bb_core::profile::Modifier) -> Modifier {
    match m {
        bb_core::profile::Modifier::Ctrl => Modifier::Ctrl,
        bb_core::profile::Modifier::Alt => Modifier::Alt,
        bb_core::profile::Modifier::Shift => Modifier::Shift,
        bb_core::profile::Modifier::Meta => Modifier::Meta,
    }
}

struct Out(Vec<Action>);

impl Out {
    fn text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        if let Some(Action::Text(t)) = self.0.last_mut() {
            t.push_str(s);
        } else {
            self.0.push(Action::Text(s.to_owned()));
        }
    }

    fn key(&mut self, name: &str, mods: Vec<Modifier>) -> Result<(), Reason> {
        // Profiles are validated when loaded; an unknown key here means a broken profile.
        let key = Key::parse(name).ok_or(Reason::ProfileMissing)?;
        self.0.push(Action::Key { key, mods });
        Ok(())
    }
}

/// `v` without control characters.
fn without_control(v: &str) -> String {
    v.chars().filter(|c| !is_control(*c)).collect()
}

/// A field value from the phone, through the control-character rules of the code (SPEC
/// §5.6), except that a field never presses a key: a character mapped to a key is removed,
/// so a line break cannot become Enter. The Unicode line and paragraph separators count as
/// control characters here.
fn filter_field(v: &str, rules: &CodeRules) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        if !is_control(c) && !matches!(c, '\u{2028}' | '\u{2029}') {
            out.push(c);
            continue;
        }
        match rules.control {
            ControlPolicy::Strip => {}
            ControlPolicy::Space => out.push(' '),
            ControlPolicy::Map => {
                if let Some(ControlMapping::Text { text }) =
                    rules.map.get(&format!("U+{:04X}", c as u32))
                {
                    out.push_str(&without_control(text));
                }
            }
        }
    }
    out
}

/// The text one field adds to a scan, or why the scan must not be typed. `raw` is what the
/// scan carries: absent when the phone did not know the field, empty when the user left it so.
fn field_value(def: &FieldDef, raw: Option<&String>, rules: &CodeRules) -> Result<String, Reason> {
    let value = match raw {
        Some(v) => filter_field(v, rules),
        // A required field is never filled in for the user, not even with its default.
        None if def.required => return Err(Reason::MissingField),
        None => filter_field(def.default.as_deref().unwrap_or_default(), rules),
    };
    let value = if def.kind == FieldType::Number {
        value.trim().to_owned()
    } else {
        value
    };
    if value.trim().is_empty() {
        return if def.required {
            Err(Reason::MissingField)
        } else {
            Ok(String::new())
        };
    }
    if value.chars().count() > MAX_FIELD_VALUE_CHARS {
        return Err(Reason::TooLong);
    }
    // The profile changed type or options since the phone asked: the value is not one of the
    // field any more.
    if !def.accepts(&value) {
        return Err(Reason::MissingField);
    }
    Ok(value)
}

fn render_code(profile: &Profile, code: &str, out: &mut Out) -> Result<(), Reason> {
    let rules = &profile.code;
    if code.contains('\0') || code.contains('\u{fffd}') {
        return Err(Reason::Binary);
    }
    let code = if rules.trim { code.trim() } else { code };
    // Charset and length apply to the printable characters that will be typed.
    let mut printable = 0usize;
    let mut parts: Vec<Result<String, &ControlMapping>> = Vec::new();
    let mut buf = String::new();
    for c in code.chars() {
        if is_control(c) {
            match rules.control {
                ControlPolicy::Strip => {}
                ControlPolicy::Space => buf.push(' '),
                ControlPolicy::Map => {
                    let name = format!("U+{:04X}", c as u32);
                    if let Some(m) = rules.map.get(&name) {
                        parts.push(Ok(std::mem::take(&mut buf)));
                        parts.push(Err(m));
                    }
                }
            }
            continue;
        }
        let ok = match rules.charset {
            Charset::Digits => c.is_ascii_digit(),
            Charset::Alnum => c.is_ascii_alphanumeric(),
            Charset::AsciiPrintable => (' '..='~').contains(&c),
            Charset::Unicode => true,
        };
        if !ok {
            return Err(Reason::Charset);
        }
        printable += 1;
        buf.push(c);
    }
    parts.push(Ok(buf));
    if printable == 0 {
        return Err(Reason::Binary);
    }
    if printable > rules.max_len.min(HARD_MAX_LEN) as usize {
        return Err(Reason::TooLong);
    }
    for p in parts {
        match p {
            Ok(text) => out.text(&text),
            Err(ControlMapping::Text { text }) => out.text(&without_control(text)),
            Err(ControlMapping::Key { key }) => out.key(key, vec![])?,
        }
    }
    Ok(())
}

fn render_tokens(
    tokens: &[Token],
    values: &BTreeMap<&str, String>,
    out: &mut Out,
) -> Result<(), Reason> {
    for t in tokens {
        match t {
            Token::Text { text } => out.text(text),
            Token::Key { key, mods } => {
                out.key(key, mods.iter().copied().map(map_modifier).collect())?
            }
            Token::Delay { delay_ms } => out.0.push(Action::Delay(*delay_ms)),
            // Profiles are validated when loaded: a token always names one of the fields.
            Token::Field { field } => {
                out.text(values.get(field.as_str()).ok_or(Reason::MissingField)?)
            }
        }
    }
    Ok(())
}

/// The rendered actions and the profile's delays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub actions: Vec<Action>,
    pub char_delay_ms: u32,
    pub scan_delay_ms: u32,
    /// `(label, value)` of every field of the profile, in its order, with the value the scan
    /// has for it after the rules: what the scan log records.
    pub fields: Vec<(String, String)>,
}

/// Renders a scan. Errors are the `rejected` reason.
pub fn render(profiles: &ProfileSet, scan: &Scan) -> Result<Rendered, Reason> {
    let profile = profiles.get(&scan.profile).ok_or(Reason::ProfileMissing)?;
    // Every field is checked before anything is rendered, also those no token types. Values
    // of fields the profile does not have (any more) are ignored.
    let mut values = BTreeMap::new();
    for def in &profile.fields {
        let value = field_value(def, scan.fields.get(&def.id), &profile.code)?;
        values.insert(def.id.as_str(), value);
    }
    let mut out = Out(Vec::new());
    render_tokens(&profile.before, &values, &mut out)?;
    render_code(profile, &scan.code, &mut out)?;
    render_tokens(&profile.after, &values, &mut out)?;
    let fields = profile
        .fields
        .iter()
        .map(|def| {
            let value = values.get(def.id.as_str()).cloned().unwrap_or_default();
            (def.label.clone(), value)
        })
        .collect();
    Ok(Rendered {
        fields,
        actions: out.0,
        char_delay_ms: profile.char_delay_ms,
        scan_delay_ms: profile.scan_delay_ms,
    })
}

/// The value the preview and the test give a field: its default, else the first option,
/// `1` for a number, or its label.
fn sample_value(def: &FieldDef) -> String {
    let default = def
        .default
        .as_deref()
        .filter(|d| !d.is_empty() && def.accepts(d));
    match (default, def.kind) {
        (Some(d), _) => d.to_owned(),
        (None, FieldType::Choice) => def.options.first().cloned().unwrap_or_default(),
        (None, FieldType::Number) => "1".to_owned(),
        (None, FieldType::Text) => def.label.clone(),
    }
}

/// Renders `profile` for a sample code, exactly as a scan of that code would be, with a
/// sample value for every field.
pub fn render_sample(profile: &Profile, code: &str) -> Result<Rendered, Reason> {
    let set = ProfileSet {
        rev: 0,
        items: vec![profile.clone()],
    };
    let scan = Scan {
        seq: 1,
        code: code.to_owned(),
        fmt: "sample".into(),
        at: "1970-01-01T00:00:00Z".into(),
        profile: profile.id.clone(),
        fields: profile
            .fields
            .iter()
            .map(|f| (f.id.clone(), sample_value(f)))
            .collect(),
        release: None,
    };
    render(&set, &scan)
}

/// One step of a rendered scan, for the live preview in the profile editor.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum PreviewStep {
    Text(String),
    /// A key with its modifiers, as `Ctrl+Enter`.
    Key(String),
    Delay(u32),
}

/// What `profile` would type for `code`: the same rendering as a real scan, shown as steps.
/// The sample code is the only scan data involved; nothing is typed or stored.
pub fn preview(profile: &Profile, code: &str) -> Result<Vec<PreviewStep>, Reason> {
    let r = render_sample(profile, code)?;
    Ok(r.actions
        .into_iter()
        .map(|a| match a {
            Action::Text(t) => PreviewStep::Text(t),
            Action::Key { key, mods } => {
                let mut name: String = mods.iter().map(|m| format!("{}+", m.name())).collect();
                name.push_str(&key.name());
                PreviewStep::Key(name)
            }
            Action::Delay(ms) => PreviewStep::Delay(ms),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(code: &str) -> Scan {
        Scan {
            seq: 1,
            code: code.into(),
            fmt: "qr".into(),
            at: "2026-12-15T10:00:00Z".into(),
            profile: "default".into(),
            fields: BTreeMap::new(),
            release: None,
        }
    }

    fn enter() -> Action {
        Action::Key {
            key: Key::Enter,
            mods: vec![],
        }
    }

    #[test]
    fn default_profile_types_code_then_enter() {
        let r = render(&ProfileSet::default(), &scan("  8412345678905 ")).unwrap();
        assert_eq!(
            r.actions,
            vec![Action::Text("8412345678905".into()), enter()]
        );
    }

    #[test]
    fn control_characters_never_become_keys_by_default() {
        // A malicious QR with CR/LF/ESC cannot press Enter or Escape: they are stripped.
        let r = render(&ProfileSet::default(), &scan("rm -rf /\r\n\u{1b}[A")).unwrap();
        assert_eq!(r.actions, vec![Action::Text("rm -rf /[A".into()), enter()]);
    }

    #[test]
    fn space_and_map_policies() {
        let mut set = ProfileSet::default();
        set.items[0].code.control = ControlPolicy::Space;
        let r = render(&set, &scan("01\u{1d}10")).unwrap();
        assert_eq!(r.actions[0], Action::Text("01 10".into()));

        set.items[0].code.control = ControlPolicy::Map;
        set.items[0]
            .code
            .map
            .insert("U+001D".into(), ControlMapping::Text { text: "|".into() });
        set.items[0]
            .code
            .map
            .insert("U+0009".into(), ControlMapping::Key { key: "Tab".into() });
        let r = render(&set, &scan("01\u{1d}10\tX")).unwrap();
        assert_eq!(
            r.actions,
            vec![
                Action::Text("01|10".into()),
                Action::Key {
                    key: Key::Tab,
                    mods: vec![]
                },
                Action::Text("X".into()),
                enter()
            ]
        );
    }

    #[test]
    fn preview_shows_the_same_steps_a_scan_would_type() {
        let mut p = Profile::builtin_default();
        p.before = vec![Token::Text {
            text: "LOT-".into(),
        }];
        p.after = vec![
            Token::Key {
                key: "Tab".into(),
                mods: vec![],
            },
            Token::Delay { delay_ms: 200 },
            Token::Key {
                key: "Enter".into(),
                mods: vec![
                    bb_core::profile::Modifier::Ctrl,
                    bb_core::profile::Modifier::Shift,
                ],
            },
        ];
        assert_eq!(
            preview(&p, " 123 ").unwrap(),
            vec![
                PreviewStep::Text("LOT-123".into()),
                PreviewStep::Key("Tab".into()),
                PreviewStep::Delay(200),
                PreviewStep::Key("Ctrl+Shift+Enter".into()),
            ]
        );
        p.code.charset = Charset::Digits;
        assert_eq!(preview(&p, "12a"), Err(Reason::Charset));
    }

    #[test]
    fn rejections() {
        let mut set = ProfileSet::default();
        assert_eq!(render(&set, &scan("\u{0}abc")), Err(Reason::Binary));
        assert_eq!(render(&set, &scan("\r\n")), Err(Reason::Binary));
        set.items[0].code.charset = Charset::Digits;
        assert_eq!(render(&set, &scan("12a")), Err(Reason::Charset));
        set.items[0].code.charset = Charset::Unicode;
        set.items[0].code.max_len = 3;
        assert_eq!(render(&set, &scan("1234")), Err(Reason::TooLong));
        let mut s = scan("1");
        s.profile = "gone".into();
        assert_eq!(render(&set, &s), Err(Reason::ProfileMissing));
    }

    fn inventory() -> ProfileSet {
        let raw = r#"{"rev":2,"items":[{"id":"inv","name":"Inv",
            "before":[{"text":"LOT-"},{"field":"lot"},{"key":"Tab"}],
            "after":[{"key":"Tab"},{"field":"qty"},{"key":"Enter","mods":["ctrl"]}],
            "fields":[{"id":"lot","label":"Lot","type":"text","mode":"batch","required":true},
                      {"id":"qty","label":"Qty","type":"number","mode":"each","default":"1"}]}]}"#;
        serde_json::from_str(raw).unwrap()
    }

    fn with_fields(pairs: &[(&str, &str)]) -> Scan {
        let mut s = scan("ABC");
        s.profile = "inv".into();
        s.fields = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        s
    }

    /// The text of every step, keys as `<Name>`.
    fn typed(set: &ProfileSet, scan: &Scan) -> Result<String, Reason> {
        Ok(render(set, scan)?
            .actions
            .into_iter()
            .map(|a| match a {
                Action::Text(t) => t,
                Action::Key { key, .. } => format!("<{}>", key.name()),
                Action::Delay(_) => String::new(),
            })
            .collect())
    }

    #[test]
    fn fields_are_typed_where_their_tokens_are() {
        let s = with_fields(&[("lot", "A7"), ("qty", "3")]);
        assert_eq!(
            typed(&inventory(), &s).unwrap(),
            "LOT-A7<Tab>ABC<Tab>3<Enter>"
        );
    }

    #[test]
    fn a_missing_required_field_types_nothing() {
        let set = inventory();
        for s in [
            with_fields(&[]),
            with_fields(&[("lot", "")]),
            with_fields(&[("lot", "   ")]),
            // Nothing is left once the control characters are gone.
            with_fields(&[("lot", "\r\n")]),
        ] {
            assert_eq!(
                render(&set, &s),
                Err(Reason::MissingField),
                "{:?}",
                s.fields
            );
        }
        // A default does not stand in for a required field the scan lacks.
        let mut set = inventory();
        set.items[0].fields[0].default = Some("L1".into());
        assert_eq!(render(&set, &with_fields(&[])), Err(Reason::MissingField));
        // Required fields no token types are checked too.
        let mut set = inventory();
        set.items[0]
            .before
            .retain(|t| !matches!(t, Token::Field { .. }));
        assert_eq!(render(&set, &with_fields(&[])), Err(Reason::MissingField));
    }

    #[test]
    fn an_optional_field_left_empty_stays_empty() {
        let set = inventory();
        // Absent: the phone did not know the field, so the default is typed.
        assert_eq!(
            typed(&set, &with_fields(&[("lot", "A")])).unwrap(),
            "LOT-A<Tab>ABC<Tab>1<Enter>"
        );
        // Empty: the user removed it, so the default is not typed.
        assert_eq!(
            typed(&set, &with_fields(&[("lot", "A"), ("qty", "")])).unwrap(),
            "LOT-A<Tab>ABC<Tab><Enter>"
        );
    }

    #[test]
    fn a_line_break_in_a_field_is_never_a_key() {
        let value = "a\r\nb\tc\u{1b}d\u{2028}e\u{2029}f\u{85}g";
        let s = with_fields(&[("lot", value)]);
        let mut set = inventory();
        assert_eq!(typed(&set, &s).unwrap(), "LOT-abcdefg<Tab>ABC<Tab>1<Enter>");
        set.items[0].code.control = ControlPolicy::Space;
        assert_eq!(
            typed(&set, &s).unwrap(),
            "LOT-a  b c d e f g<Tab>ABC<Tab>1<Enter>"
        );
        // Mapping CR, LF and HT to keys applies to the code only.
        set.items[0].code.control = ControlPolicy::Map;
        for (name, key) in [("U+000D", "Enter"), ("U+000A", "Enter"), ("U+0009", "Tab")] {
            set.items[0]
                .code
                .map
                .insert(name.into(), ControlMapping::Key { key: key.into() });
        }
        set.items[0]
            .code
            .map
            .insert("U+001B".into(), ControlMapping::Text { text: "^[".into() });
        assert_eq!(
            typed(&set, &s).unwrap(),
            "LOT-abc^[defg<Tab>ABC<Tab>1<Enter>"
        );
        let keys = render(&set, &s)
            .unwrap()
            .actions
            .iter()
            .filter(|a| matches!(a, Action::Key { .. }))
            .count();
        assert_eq!(keys, 3, "the keys of the profile and no other");
    }

    #[test]
    fn a_value_that_no_longer_fits_types_nothing() {
        let set = inventory();
        for qty in ["many", "1.", "3\n4a"] {
            let s = with_fields(&[("lot", "A"), ("qty", qty)]);
            assert_eq!(render(&set, &s), Err(Reason::MissingField), "{qty:?}");
        }
        let mut set = inventory();
        set.items[0].fields[1].kind = FieldType::Choice;
        set.items[0].fields[1].options = vec!["S".into(), "M".into()];
        let s = with_fields(&[("lot", "A"), ("qty", "XL")]);
        assert_eq!(render(&set, &s), Err(Reason::MissingField));
        let s = with_fields(&[("lot", &"x".repeat(MAX_FIELD_VALUE_CHARS + 1))]);
        assert_eq!(render(&set, &s), Err(Reason::TooLong));
    }

    #[test]
    fn values_of_fields_the_profile_lacks_are_not_typed() {
        let s = with_fields(&[("lot", "A"), ("gone", "secret")]);
        assert_eq!(
            typed(&inventory(), &s).unwrap(),
            "LOT-A<Tab>ABC<Tab>1<Enter>"
        );
    }

    #[test]
    fn field_values_are_not_bound_by_the_charset_of_the_code() {
        let mut set = inventory();
        set.items[0].code.charset = Charset::Digits;
        set.items[0].code.max_len = 3;
        let mut s = with_fields(&[("lot", "Lot-Ñ")]);
        s.code = "123".into();
        assert_eq!(typed(&set, &s).unwrap(), "LOT-Lot-Ñ<Tab>123<Tab>1<Enter>");
    }

    #[test]
    fn preview_and_test_use_sample_values() {
        let mut p = inventory().items.remove(0);
        p.fields.push(FieldDef {
            id: "size".into(),
            label: "Size".into(),
            kind: FieldType::Choice,
            mode: bb_core::profile::FieldMode::Each,
            required: true,
            default: None,
            options: vec!["S".into(), "M".into()],
        });
        p.after.push(Token::Field {
            field: "size".into(),
        });
        let set = ProfileSet {
            rev: 0,
            items: vec![p.clone()],
        };
        let mut s = scan("9");
        s.profile = "inv".into();
        assert_eq!(render(&set, &s), Err(Reason::MissingField));
        assert_eq!(
            preview(&p, "9").unwrap(),
            vec![
                PreviewStep::Text("LOT-Lot".into()),
                PreviewStep::Key("Tab".into()),
                PreviewStep::Text("9".into()),
                PreviewStep::Key("Tab".into()),
                PreviewStep::Text("1".into()),
                PreviewStep::Key("Ctrl+Enter".into()),
                PreviewStep::Text("S".into()),
            ]
        );
    }
}

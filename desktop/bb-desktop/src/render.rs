//! Renders a scan into injector actions using the PC's own copy of the profile (SPEC §5.6,
//! §8). Phone data is only ever typed as text; key presses come from the profile.

use bb_core::msg::{Reason, Scan};
use bb_core::profile::{
    Charset, ControlMapping, ControlPolicy, HARD_MAX_LEN, Profile, ProfileSet, Token,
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

/// Text of a field value: control characters are always removed from field values.
fn clean_field(v: &str) -> String {
    v.chars().filter(|c| !is_control(*c)).collect()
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
            Err(ControlMapping::Text { text }) => out.text(&clean_field(text)),
            Err(ControlMapping::Key { key }) => out.key(key, vec![])?,
        }
    }
    Ok(())
}

fn render_tokens(
    profile: &Profile,
    tokens: &[Token],
    scan: &Scan,
    out: &mut Out,
) -> Result<(), Reason> {
    for t in tokens {
        match t {
            Token::Text { text } => out.text(text),
            Token::Key { key, mods } => {
                out.key(key, mods.iter().copied().map(map_modifier).collect())?
            }
            Token::Delay { delay_ms } => out.0.push(Action::Delay(*delay_ms)),
            Token::Field { field } => {
                let def = profile.fields.iter().find(|f| &f.id == field);
                let value = scan
                    .fields
                    .get(field)
                    .filter(|v| !v.is_empty())
                    .cloned()
                    .or_else(|| def.and_then(|d| d.default.clone()));
                match value {
                    Some(v) => out.text(&clean_field(&v)),
                    None if def.is_some_and(|d| d.required) => return Err(Reason::MissingField),
                    None => {}
                }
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
}

/// Renders a scan. Errors are the `rejected` reason.
pub fn render(profiles: &ProfileSet, scan: &Scan) -> Result<Rendered, Reason> {
    let profile = profiles.get(&scan.profile).ok_or(Reason::ProfileMissing)?;
    for f in profile.fields.iter().filter(|f| f.required) {
        let present = scan.fields.get(&f.id).is_some_and(|v| !v.is_empty()) || f.default.is_some();
        if !present {
            return Err(Reason::MissingField);
        }
    }
    let mut out = Out(Vec::new());
    render_tokens(profile, &profile.before, scan, &mut out)?;
    render_code(profile, &scan.code, &mut out)?;
    render_tokens(profile, &profile.after, scan, &mut out)?;
    Ok(Rendered {
        actions: out.0,
        char_delay_ms: profile.char_delay_ms,
        scan_delay_ms: profile.scan_delay_ms,
    })
}

/// Renders `profile` for a sample code, exactly as a scan of that code would be.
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
        fields: Default::default(),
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
    use std::collections::BTreeMap;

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

    #[test]
    fn fields_are_text_only() {
        let raw = r#"{"rev":2,"items":[{"id":"inv","name":"Inv",
            "before":[{"text":"LOT-"},{"field":"lot"},{"key":"Tab"}],
            "after":[{"key":"Tab"},{"field":"qty"},{"key":"Enter","mods":["ctrl"]}],
            "fields":[{"id":"lot","label":"Lot","type":"text","mode":"batch","required":true},
                      {"id":"qty","label":"Qty","type":"number","mode":"each","default":"1"}]}]}"#;
        let set: ProfileSet = serde_json::from_str(raw).unwrap();
        let mut s = scan("ABC");
        s.profile = "inv".into();
        assert_eq!(render(&set, &s), Err(Reason::MissingField));
        s.fields.insert("lot".into(), "A7\n".into());
        let r = render(&set, &s).unwrap();
        assert_eq!(
            r.actions,
            vec![
                Action::Text("LOT-A7".into()),
                Action::Key {
                    key: Key::Tab,
                    mods: vec![]
                },
                Action::Text("ABC".into()),
                Action::Key {
                    key: Key::Tab,
                    mods: vec![]
                },
                Action::Text("1".into()),
                Action::Key {
                    key: Key::Enter,
                    mods: vec![Modifier::Ctrl]
                },
            ]
        );
    }
}

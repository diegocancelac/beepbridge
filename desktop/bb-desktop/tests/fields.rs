//! Fields (SPEC §8) over the real protocol: what a phone sends with a scan, and what the PC
//! types or refuses.

mod common;

use bb_core::msg::{PhoneMsg, Reason, Scan, Status};
use bb_core::profile::{
    CodeRules, ControlMapping, ControlPolicy, FieldDef, FieldMode, FieldType, Profile, Token,
};
use common::*;

fn key(k: &str) -> Token {
    Token::Key {
        key: k.into(),
        mods: vec![],
    }
}

fn field(id: &str) -> Token {
    Token::Field { field: id.into() }
}

fn def(id: &str, kind: FieldType, mode: FieldMode, required: bool) -> FieldDef {
    FieldDef {
        id: id.into(),
        label: id.to_uppercase(),
        kind,
        mode,
        required,
        default: None,
        options: vec![],
    }
}

/// `lot Tab code Tab qty Enter`, with CR and LF of the code mapped to Enter.
fn inventory() -> Profile {
    let mut code = CodeRules {
        control: ControlPolicy::Map,
        ..CodeRules::default()
    };
    for name in ["U+000D", "U+000A"] {
        code.map.insert(
            name.into(),
            ControlMapping::Key {
                key: "Enter".into(),
            },
        );
    }
    Profile {
        id: "inv".into(),
        name: "Inventory".into(),
        before: vec![field("lot"), key("Tab")],
        after: vec![key("Tab"), field("qty"), key("Enter")],
        fields: vec![
            def("lot", FieldType::Text, FieldMode::Batch, true),
            def("qty", FieldType::Number, FieldMode::Each, false),
        ],
        code,
        ..Profile::builtin_default()
    }
}

async fn send(phone: &mut Phone, seq: u64, fields: &[(&str, &str)], release: Option<&str>) {
    phone
        .send(&PhoneMsg::Scan(Scan {
            seq,
            code: "123".into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: "inv".into(),
            fields: fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            release: release.map(str::to_owned),
        }))
        .await;
}

async fn started(dir: &std::path::Path, profile: Profile) -> (Pc, Phone) {
    let pc = Pc::start(dir).await;
    pc.handle.save_profile(profile).await.unwrap();
    let phone = pc.paired_phone(1).await;
    (pc, phone)
}

#[tokio::test]
async fn fields_are_typed_and_a_missing_required_one_types_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (pc, mut phone) = started(dir.path(), inventory()).await;

    send(&mut phone, 1, &[("lot", "A7"), ("qty", "3")], None).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A7<Tab>123<Tab>3<Enter>");

    let calls = pc.calls();
    for (seq, fields) in [
        (2, vec![("qty", "3")]),
        (3, vec![("lot", ""), ("qty", "3")]),
        (4, vec![("lot", "\r\n"), ("qty", "3")]),
        (5, vec![("lot", "A7"), ("qty", "three")]),
    ] {
        send(&mut phone, seq, &fields, None).await;
        assert_eq!(
            phone.final_ack(seq).await,
            (Status::Rejected, Some(Reason::MissingField)),
            "{fields:?}"
        );
    }
    assert_eq!(pc.calls(), calls, "not a key was sent");
}

#[tokio::test]
async fn a_line_break_in_a_field_never_presses_enter() {
    let dir = tempfile::tempdir().unwrap();
    let (pc, mut phone) = started(dir.path(), inventory()).await;
    send(&mut phone, 1, &[("lot", "A\r\nB\nC"), ("qty", "1")], None).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "ABC<Tab>123<Tab>1<Enter>");
}

#[tokio::test]
async fn a_scan_waiting_in_a_release_keeps_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let (pc, mut phone) = started(dir.path(), inventory()).await;
    send(&mut phone, 1, &[("lot", "OLD"), ("qty", "2")], Some("r-1")).await;
    send(&mut phone, 2, &[("lot", "NEW"), ("qty", "")], Some("r-1")).await;
    let (_, _, mut acks) = phone.countdown().await;
    while acks.len() < 2 {
        acks.push(phone.ack().await);
    }
    pc.advance(5_000);
    let done = answers(&mut phone, 2).await;
    assert!(done.iter().all(|(_, s, _)| *s == Status::Typed), "{done:?}");
    assert_eq!(
        pc.typed(),
        "OLD<Tab>123<Tab>2<Enter>NEW<Tab>123<Tab><Enter>"
    );
}

#[tokio::test]
async fn the_profile_the_pc_has_now_decides() {
    let dir = tempfile::tempdir().unwrap();
    let (pc, mut phone) = started(dir.path(), inventory()).await;

    // The phone still has the old definitions: it knows nothing of a new required field.
    let mut p = inventory();
    p.fields
        .push(def("loc", FieldType::Text, FieldMode::Each, true));
    pc.handle.save_profile(p).await.unwrap();
    send(&mut phone, 1, &[("lot", "A"), ("qty", "1")], None).await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Rejected, Some(Reason::MissingField))
    );

    // A removed field: its value is not typed anywhere.
    let mut p = inventory();
    p.fields.truncate(1);
    p.after = vec![key("Enter")];
    pc.handle.save_profile(p).await.unwrap();
    send(&mut phone, 2, &[("lot", "A"), ("qty", "1")], None).await;
    assert_eq!(phone.final_ack(2).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Tab>123<Enter>");
}

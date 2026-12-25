//! Generates `docs/protocol.md` from real encoded messages, and fails if the committed file
//! is out of date. Regenerate with `BB_UPDATE=1 cargo test -p bb-core --test protocol_doc`.

use std::collections::BTreeMap;
use std::fmt::Write;

use bb_core::intro::{Intro, Mode};
use bb_core::msg::*;
use bb_core::noise::{PAIR_PATTERN, PAIR_PROLOGUE, PROLOGUE, SESSION_PATTERN};
use bb_core::pairing::{ID_PC, ID_PHONE, PSK_INFO};
use bb_core::profile::ProfileSet;

fn json(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn render() -> String {
    let state = PcState {
        typing: Typing::Armed,
        reason: None,
        queue: 0,
        target: None,
        warnings: vec![],
    };
    let phone: Vec<(&str, PhoneMsg)> = vec![
        (
            "First message after the handshake.",
            PhoneMsg::Hello(Hello {
                v: PROTOCOL_VERSION,
                app: "0.1.0".into(),
                name: "Pixel 8".into(),
                platform: "android".into(),
                next_seq: 43,
                unconfirmed: vec![41, 42],
                profiles_rev: 1,
            }),
        ),
        (
            "One scan. `fields` and `release` are used from phases 2 and 3.",
            PhoneMsg::Scan(Scan {
                seq: 43,
                code: "8412345678905".into(),
                fmt: "ean13".into(),
                at: "2026-12-15T10:20:30.123+01:00".into(),
                profile: "default".into(),
                fields: BTreeMap::from([("lot".into(), "A7".into())]),
                release: None,
            }),
        ),
        (
            "Withdraw a scan not yet typed.\nIf it is already waiting for physical modifiers to be released, the PC returns\n`deferred` with `release_cancelled`.",
            PhoneMsg::Cancel {
                seq: Some(43),
                release: None,
            },
        ),
        (
            "Withdraw every scan of a backlog release that is not typed yet (protocol 1.1).",
            PhoneMsg::Cancel {
                seq: None,
                release: Some("r-5".into()),
            },
        ),
        (
            "Phone display name changed.",
            PhoneMsg::Rename {
                name: "Almacén 2".into(),
            },
        ),
        ("Keepalive, every 5 s when idle.", PhoneMsg::Ping { n: 7 }),
    ];
    let pc: Vec<(&str, PcMsg)> = vec![
        (
            "Reply to `hello`.",
            PcMsg::Welcome(Welcome {
                v: PROTOCOL_VERSION,
                app: "0.1.0".into(),
                name: "Office-PC".into(),
                id: "3f2a9c017b44e0d2a1b2c3d4e5f60718".into(),
                state: state.clone(),
                profiles_rev: 1,
            }),
        ),
        (
            "Status of every `unconfirmed` seq from `hello`.",
            PcMsg::Sync {
                items: vec![
                    SyncItem {
                        seq: 41,
                        status: Status::Typed,
                        reason: None,
                        at: Some("2026-12-15T09:20:29.001Z".into()),
                    },
                    SyncItem {
                        seq: 42,
                        status: Status::Unknown,
                        reason: None,
                        at: None,
                    },
                ],
            },
        ),
        (
            "Full profile set, sent when the phone's revision differs and on every change.",
            PcMsg::Profiles {
                rev: ProfileSet::default().rev,
                items: ProfileSet::default().items,
            },
        ),
        (
            "Status change of a scan.",
            PcMsg::Ack(Ack {
                seq: 43,
                status: Status::Typed,
                reason: None,
                at: Some("2026-12-15T09:20:30.210Z".into()),
            }),
        ),
        (
            "PC state changed.",
            PcMsg::State(PcState {
                typing: Typing::Paused,
                reason: Some(Reason::Paused),
                queue: 0,
                target: None,
                warnings: vec![WARNING_SCAN_LOG_FAILING.into()],
            }),
        ),
        (
            "Backlog about to be typed (phase 2).",
            PcMsg::Countdown {
                release: "r-5".into(),
                seconds: 5,
                target: Some("Inventory.xlsx - Excel".into()),
            },
        ),
        ("Keepalive reply.", PcMsg::Pong { n: 7 }),
        (
            "Fatal; the PC closes the connection.",
            PcMsg::Error {
                code: error_code::VERSION.into(),
                msg: "protocol major 2 is not supported".into(),
            },
        ),
    ];

    let mut out = String::new();
    let w = &mut out;
    writeln!(
        w,
        "# BeepBridge wire protocol {}.{}",
        PROTOCOL_VERSION.major, PROTOCOL_VERSION.minor
    )
    .unwrap();
    writeln!(w).unwrap();
    writeln!(
        w,
        "<!-- Generated by core/bb-core/tests/protocol_doc.rs. Do not edit by hand: run\n     `BB_UPDATE=1 cargo test -p bb-core --test protocol_doc`. -->"
    )
    .unwrap();
    writeln!(w).unwrap();
    writeln!(
        w,
        "Normative rules are in [SPEC.md](SPEC.md) §5–§6. This file shows the exact bytes the\ncurrent code produces."
    )
    .unwrap();
    writeln!(w, "\n## Framing\n").unwrap();
    writeln!(
        w,
        "TCP. Each frame is a 2-byte big-endian length followed by 1–65535 bytes of payload.\nThe first frame of every connection is a clear-text intro:\n"
    )
    .unwrap();
    for m in [Mode::Pair, Mode::Session] {
        writeln!(
            w,
            "    {}",
            String::from_utf8(Intro::new(m).encode()).unwrap()
        )
        .unwrap();
    }
    writeln!(w, "\n## Handshakes\n").unwrap();
    writeln!(w, "| | Pairing | Session |\n|---|---|---|").unwrap();
    writeln!(
        w,
        "| Noise pattern | `{PAIR_PATTERN}` | `{SESSION_PATTERN}` |"
    )
    .unwrap();
    writeln!(
        w,
        "| Prologue | `{}` | `{}` |",
        String::from_utf8_lossy(PAIR_PROLOGUE),
        String::from_utf8_lossy(PROLOGUE)
    )
    .unwrap();
    writeln!(
        w,
        "| Before Noise | SPAKE2 (`spake2` 0.4.0, Ed25519), A = `{}`, B = `{}`, password = 6-digit code | — |",
        String::from_utf8_lossy(ID_PHONE),
        String::from_utf8_lossy(ID_PC)
    )
    .unwrap();
    writeln!(
        w,
        "| PSK | HKDF-SHA256(K, info = `{}`) at position 3 | — |",
        String::from_utf8_lossy(PSK_INFO)
    )
    .unwrap();
    writeln!(
        w,
        "| Handshake payloads | PC info in XX 2, phone info in XX 3: `{{\"name\",\"platform\",\"app\"}}` | empty |"
    )
    .unwrap();
    writeln!(w, "\nPairing frames: intro, SPAKE2 A (phone), SPAKE2 B (PC), XX 1 (phone), XX 2 (PC), XX 3 (phone).").unwrap();
    writeln!(w, "Session frames: intro, IK 1 (phone), IK 2 (PC). Then every frame is one Noise transport\nmessage carrying one JSON object.").unwrap();

    writeln!(w, "\n## Messages, phone → PC\n").unwrap();
    for (what, m) in &phone {
        writeln!(w, "{what}\n\n    {}\n", json(&m.encode())).unwrap();
    }
    writeln!(w, "## Messages, PC → phone\n").unwrap();
    for (what, m) in &pc {
        writeln!(w, "{what}\n\n    {}\n", json(&m.encode())).unwrap();
    }
    writeln!(
        w,
        "The PC caps `target` in `state` and `countdown` at {MAX_TARGET_CHARS} Unicode characters. A longer\n`countdown.target` fails validation.\n"
    )
    .unwrap();
    writeln!(w, "## Statuses\n").unwrap();
    for s in [
        Status::Received,
        Status::Typing,
        Status::Typed,
        Status::Deferred,
        Status::Rejected,
        Status::Failed,
        Status::Uncertain,
        Status::Cancelled,
        Status::Unknown,
    ] {
        writeln!(
            w,
            "- `{}`{}",
            s.as_str(),
            if s.is_final() { " (final)" } else { "" }
        )
        .unwrap();
    }
    writeln!(w, "\n## Reasons\n").unwrap();
    let reasons = [
        Reason::Paused,
        Reason::InjectionUnavailable,
        Reason::PermissionMissing,
        Reason::ScreenLocked,
        Reason::SelfFocused,
        Reason::SecureInput,
        Reason::ModifiersHeld,
        Reason::ProfileMissing,
        Reason::MissingField,
        Reason::Charset,
        Reason::TooLong,
        Reason::Binary,
        Reason::QueueFull,
        Reason::Crashed,
        Reason::Purged,
    ];
    let list: Vec<String> = reasons
        .iter()
        .map(|r| format!("`{}`", r.as_str()))
        .collect();
    writeln!(w, "{}.", list.join(", ")).unwrap();
    writeln!(
        w,
        "\nProtocol 1.1 adds `release_cancelled` and `focus_changed` for `deferred` scans;\n`focus_changed` is also used with `uncertain`, when typing stopped part way. On a\nbackend that watches focus, an unreadable focused window at the end of a countdown is\nretried briefly. If it is still unreadable, the whole release is deferred with\n`focus_changed`.\n\nSuch a backend also reads the focused window before every character and key it types. If it\nchanges or cannot be read, and that has not passed about 150 ms later, typing stops. A scan\nwith nothing typed is `deferred` with `focus_changed`; a scan typed in part is `uncertain`\nwith `focus_changed`. The rest of its release, and the direct scans waiting behind it, are\n`deferred` with `focus_changed` (SPEC §7.1).\n\nA backend with no focus watch reads the screen lock while it types instead: a scan it cuts\noff is `uncertain` with `focus_changed` too, and the scans waiting behind it are `deferred`\nwith `screen_locked` (SPEC §7.2)."
    )
    .unwrap();
    writeln!(
        w,
        "\nUnknown reasons from a newer peer are accepted and shown as generic."
    )
    .unwrap();
    out
}

#[test]
fn protocol_doc_is_up_to_date() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/protocol.md");
    let fresh = render();
    if std::env::var_os("BB_UPDATE").is_some() {
        std::fs::write(path, &fresh).unwrap();
        return;
    }
    // A checkout with CRLF line endings (Windows) holds the same document.
    let committed = std::fs::read_to_string(path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        committed == fresh,
        "docs/protocol.md is stale: run `BB_UPDATE=1 cargo test -p bb-core --test protocol_doc`"
    );
}

#[test]
fn every_example_is_valid() {
    let text = render();
    for line in text.lines().filter(|l| l.starts_with("    {\"t\"")) {
        let raw = line.trim().as_bytes();
        let ok = PhoneMsg::decode(raw, None).is_ok() || PcMsg::decode(raw, None).is_ok();
        assert!(ok, "example does not validate: {line}");
    }
}

//! Application messages (SPEC §6.2) and their validation.
//!
//! After the handshake every frame is one Noise transport message containing one UTF-8 JSON
//! object with a `"t"` field. All message types of protocol 1.0 are defined here, including
//! the ones the first app versions do not act on yet. Version 1.1 only adds: the reasons
//! `focus_changed` and `release_cancelled`, and `cancel` by `release` (SPEC §6.6).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::profile::Profile;

/// Protocol version spoken by this build.
pub const PROTOCOL_VERSION: Version = Version { major: 1, minor: 1 };

/// First version whose PCs understand `cancel` by release ID. A phone must not send it to an
/// older PC.
pub const CANCEL_RELEASE_SINCE: Version = Version { major: 1, minor: 1 };

/// Hard cap for a scanned code, in characters (SPEC §5.6).
pub const MAX_CODE_CHARS: usize = 4096;
/// Cap for display names.
pub const MAX_NAME_CHARS: usize = 64;
/// Cap for the number of fields on a scan.
pub const MAX_FIELDS: usize = 64;
/// Cap for one field value, in characters.
pub const MAX_FIELD_CHARS: usize = 4096;
/// Cap for `hello.unconfirmed` and `sync.items`: a `sync` of this many of the longest items
/// still fits in one Noise message. A phone with more lists its oldest ones.
pub const MAX_UNCONFIRMED: usize = 500;
/// Largest `seq`: 2^53 − 1, exactly representable in every JSON implementation.
pub const MAX_SEQ: u64 = (1 << 53) - 1;
/// Cap for short identifiers (profile IDs, field IDs, formats, release IDs, codes).
pub const MAX_ID_CHARS: usize = 64;
/// Cap for window titles in countdown and state messages. This accommodates the X11
/// property read (up to 1024 bytes) and leaves room for JSON escaping in a Noise frame.
pub const MAX_TARGET_CHARS: usize = 1024;

/// Protocol version, `[major, minor]` on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "[u16; 2]", into = "[u16; 2]")]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

impl From<[u16; 2]> for Version {
    fn from(v: [u16; 2]) -> Self {
        Self {
            major: v[0],
            minor: v[1],
        }
    }
}

impl From<Version> for [u16; 2] {
    fn from(v: Version) -> Self {
        [v.major, v.minor]
    }
}

/// Status of a scan (SPEC §6.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// In the PC queue, persisted.
    Received,
    /// The PC is injecting it now.
    Typing,
    /// Final: the injection API accepted every keystroke.
    Typed,
    /// The PC handed it back; the phone holds it. The PC guarantees it was not typed.
    Deferred,
    /// Final: invalid for the profile.
    Rejected,
    /// Final: injection error.
    Failed,
    /// Final: the PC cannot tell whether it was typed.
    Uncertain,
    /// Final: withdrawn by the phone before typing.
    Cancelled,
    /// Only in `sync`: the PC never received it.
    Unknown,
}

impl Status {
    /// Final statuses never change again.
    pub fn is_final(self) -> bool {
        matches!(
            self,
            Status::Typed
                | Status::Rejected
                | Status::Failed
                | Status::Uncertain
                | Status::Cancelled
        )
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Status::Received => "received",
            Status::Typing => "typing",
            Status::Typed => "typed",
            Status::Deferred => "deferred",
            Status::Rejected => "rejected",
            Status::Failed => "failed",
            Status::Uncertain => "uncertain",
            Status::Cancelled => "cancelled",
            Status::Unknown => "unknown",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(s.to_owned())).ok()
    }
}

/// Reason attached to a status (SPEC §6.2). Unknown reasons from a newer peer decode as
/// [`Reason::Other`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    Paused,
    InjectionUnavailable,
    PermissionMissing,
    ScreenLocked,
    SelfFocused,
    SecureInput,
    ModifiersHeld,
    ProfileMissing,
    MissingField,
    Charset,
    TooLong,
    Binary,
    QueueFull,
    Crashed,
    Purged,
    /// Protocol 1.1: the focused window changed or could not be verified where focus is
    /// watched. With `deferred` nothing of this scan was typed; with `uncertain` typing
    /// stopped part way through it.
    FocusChanged,
    /// Protocol 1.1: the release was cancelled (on the phone or on the PC) before this scan
    /// was typed.
    ReleaseCancelled,
    #[serde(other)]
    Other,
}

impl Reason {
    pub fn as_str(self) -> &'static str {
        match self {
            Reason::Paused => "paused",
            Reason::InjectionUnavailable => "injection_unavailable",
            Reason::PermissionMissing => "permission_missing",
            Reason::ScreenLocked => "screen_locked",
            Reason::SelfFocused => "self_focused",
            Reason::SecureInput => "secure_input",
            Reason::ModifiersHeld => "modifiers_held",
            Reason::ProfileMissing => "profile_missing",
            Reason::MissingField => "missing_field",
            Reason::Charset => "charset",
            Reason::TooLong => "too_long",
            Reason::Binary => "binary",
            Reason::QueueFull => "queue_full",
            Reason::Crashed => "crashed",
            Reason::Purged => "purged",
            Reason::FocusChanged => "focus_changed",
            Reason::ReleaseCancelled => "release_cancelled",
            Reason::Other => "other",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        serde_json::from_value(serde_json::Value::String(s.to_owned())).ok()
    }
}

/// Typing state of the PC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Typing {
    Armed,
    Paused,
    Unavailable,
}

/// Non-blocking problem reported in `state.warnings`.
pub const WARNING_SCAN_LOG_FAILING: &str = "scan_log_failing";

/// Error codes carried by `error`.
pub mod error_code {
    /// Different protocol major version.
    pub const VERSION: &str = "version";
    /// Malformed or unexpected message.
    pub const PROTOCOL: &str = "protocol";
    /// The phone's key is not (or no longer) paired.
    pub const NOT_PAIRED: &str = "not_paired";
    /// The device was revoked on the PC.
    pub const REVOKED: &str = "revoked";
    /// Another session for the same device replaced this one.
    pub const REPLACED: &str = "replaced";
}

/// Snapshot of the PC state (`state` message and `welcome.state`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PcState {
    pub typing: Typing,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    pub queue: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(default)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub v: Version,
    pub app: String,
    pub name: String,
    pub platform: String,
    pub next_seq: u64,
    #[serde(default)]
    pub unconfirmed: Vec<u64>,
    #[serde(default)]
    pub profiles_rev: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub seq: u64,
    pub code: String,
    pub fmt: String,
    pub at: String,
    pub profile: String,
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub v: Version,
    pub app: String,
    pub name: String,
    /// PC device ID, hex.
    pub id: String,
    pub state: PcState,
    pub profiles_rev: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncItem {
    pub seq: u64,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ack {
    pub seq: u64,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<Reason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
}

/// Messages sent by the phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum PhoneMsg {
    Hello(Hello),
    Scan(Scan),
    /// Withdraws one scan not yet typed (`seq`), or, from protocol 1.1, every scan of a
    /// release that is not typed yet (`release`). Exactly one of the two.
    Cancel {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seq: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        release: Option<String>,
    },
    Rename {
        name: String,
    },
    Ping {
        n: u64,
    },
}

/// Messages sent by the PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum PcMsg {
    Welcome(Welcome),
    Sync {
        items: Vec<SyncItem>,
    },
    Profiles {
        rev: u64,
        items: Vec<Profile>,
    },
    Ack(Ack),
    State(PcState),
    Countdown {
        release: String,
        seconds: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    Pong {
        n: u64,
    },
    Error {
        code: String,
        msg: String,
    },
}

const PHONE_TYPES: &[&str] = &["hello", "scan", "cancel", "rename", "ping"];
const PC_TYPES: &[&str] = &[
    "welcome",
    "sync",
    "profiles",
    "ack",
    "state",
    "countdown",
    "pong",
    "error",
];

/// Which kind of mistake `e` is. Its own text quotes what it was given (codes, field values,
/// names), so that text goes into no error, log or reply.
pub fn error_class(e: &serde_json::Error) -> &'static str {
    use serde_json::error::Category;
    match e.classify() {
        Category::Syntax | Category::Eof => "not valid JSON",
        Category::Io => "cannot be read",
        Category::Data => {
            // Only the words serde itself starts with are looked at.
            let text = e.to_string();
            [
                "missing field",
                "invalid type",
                "invalid value",
                "invalid length",
                "unknown variant",
                "duplicate field",
            ]
            .into_iter()
            .find(|class| text.starts_with(class))
            .unwrap_or("invalid data")
        }
    }
}

/// Message decoding and validation errors. All of them close the session with `error`. None
/// holds text from the message.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum MsgError {
    #[error("message is not a JSON object with a string \"t\"")]
    NotAnObject,
    #[error("unknown message type")]
    UnknownType,
    #[error("malformed {t:?} message: {class}")]
    Malformed {
        t: &'static str,
        class: &'static str,
    },
    #[error("invalid {field}: {detail}")]
    Invalid {
        field: &'static str,
        detail: &'static str,
    },
}

/// Result of decoding one message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decoded<M> {
    Msg(M),
    /// A type this build does not know, sent by a peer with a higher minor version. Ignore it.
    Ignored,
}

fn decode_tagged<M: for<'de> Deserialize<'de>>(
    bytes: &[u8],
    known: &[&'static str],
    peer: Option<Version>,
) -> Result<Decoded<M>, MsgError> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| MsgError::NotAnObject)?;
    let t = value
        .as_object()
        .and_then(|o| o.get("t"))
        .and_then(|t| t.as_str())
        .ok_or(MsgError::NotAnObject)?;
    // From here on the type is one of ours, not the text that arrived.
    let Some(&t) = known.iter().find(|k| **k == t) else {
        return match peer {
            Some(v) if v.major == PROTOCOL_VERSION.major && v.minor > PROTOCOL_VERSION.minor => {
                Ok(Decoded::Ignored)
            }
            _ => Err(MsgError::UnknownType),
        };
    };
    serde_json::from_value(value)
        .map(Decoded::Msg)
        .map_err(|e| MsgError::Malformed {
            t,
            class: error_class(&e),
        })
}

impl PhoneMsg {
    /// Decodes and validates a message from a phone. `peer` is the version from its `hello`
    /// (`None` before it).
    pub fn decode(bytes: &[u8], peer: Option<Version>) -> Result<Decoded<Self>, MsgError> {
        match decode_tagged::<Self>(bytes, PHONE_TYPES, peer)? {
            Decoded::Msg(m) => {
                m.validate()?;
                Ok(Decoded::Msg(m))
            }
            other => Ok(other),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("messages always serialize")
    }

    pub fn validate(&self) -> Result<(), MsgError> {
        match self {
            PhoneMsg::Hello(h) => {
                check_text("hello.app", &h.app, MAX_ID_CHARS)?;
                check_name("hello.name", &h.name)?;
                check_text("hello.platform", &h.platform, MAX_ID_CHARS)?;
                if h.next_seq == 0 || h.next_seq > MAX_SEQ + 1 {
                    return invalid("hello.next_seq", "out of range");
                }
                if h.unconfirmed.len() > MAX_UNCONFIRMED {
                    return invalid("hello.unconfirmed", "too many items");
                }
                if h.unconfirmed.iter().any(|&s| s == 0 || s >= h.next_seq) {
                    return invalid("hello.unconfirmed", "seq out of range");
                }
                Ok(())
            }
            PhoneMsg::Scan(s) => s.validate(),
            PhoneMsg::Cancel { seq, release } => match (seq, release) {
                (Some(seq), None) => check_seq(*seq),
                (None, Some(r)) => check_release("cancel.release", r),
                _ => invalid("cancel", "exactly one of seq and release"),
            },
            PhoneMsg::Rename { name } => check_name("rename.name", name),
            PhoneMsg::Ping { .. } => Ok(()),
        }
    }
}

impl Scan {
    /// Structural validation. Profile rules (charset, length, control characters) are applied
    /// by the PC when rendering and fail the scan with `rejected`, not the session.
    pub fn validate(&self) -> Result<(), MsgError> {
        check_seq(self.seq)?;
        if self.code.is_empty() {
            return invalid("scan.code", "empty");
        }
        if self.code.chars().count() > MAX_CODE_CHARS {
            return invalid("scan.code", "longer than the hard cap");
        }
        check_text("scan.fmt", &self.fmt, MAX_ID_CHARS)?;
        if !crate::time::is_rfc3339(&self.at) {
            return invalid("scan.at", "not RFC 3339 with offset");
        }
        check_text("scan.profile", &self.profile, MAX_ID_CHARS)?;
        if self.fields.len() > MAX_FIELDS {
            return invalid("scan.fields", "too many fields");
        }
        for (k, v) in &self.fields {
            check_text("scan.fields key", k, MAX_ID_CHARS)?;
            if v.chars().count() > MAX_FIELD_CHARS {
                return invalid("scan.fields value", "too long");
            }
        }
        if let Some(r) = &self.release {
            check_release("scan.release", r)?;
        }
        Ok(())
    }
}

impl PcMsg {
    /// Decodes and validates a message from the PC. `peer` is the version from its `welcome`
    /// (`None` before it).
    pub fn decode(bytes: &[u8], peer: Option<Version>) -> Result<Decoded<Self>, MsgError> {
        match decode_tagged::<Self>(bytes, PC_TYPES, peer)? {
            Decoded::Msg(m) => {
                m.validate()?;
                Ok(Decoded::Msg(m))
            }
            other => Ok(other),
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("messages always serialize")
    }

    pub fn validate(&self) -> Result<(), MsgError> {
        match self {
            PcMsg::Welcome(w) => {
                check_name("welcome.name", &w.name)?;
                check_text("welcome.id", &w.id, MAX_ID_CHARS)?;
                check_text("welcome.app", &w.app, MAX_ID_CHARS)
            }
            PcMsg::Sync { items } => {
                if items.len() > MAX_UNCONFIRMED {
                    return invalid("sync.items", "too many items");
                }
                items.iter().try_for_each(|i| check_seq(i.seq))
            }
            PcMsg::Ack(a) => {
                check_seq(a.seq)?;
                if a.status == Status::Unknown {
                    return invalid("ack.status", "unknown is only valid in sync");
                }
                Ok(())
            }
            PcMsg::Profiles { items, .. } => items.iter().try_for_each(|p| {
                // What is wrong names keys and fields of the profile as it arrived.
                p.validate().map_err(|_| MsgError::Invalid {
                    field: "profiles.items",
                    detail: "not a valid profile",
                })
            }),
            PcMsg::Countdown { target, .. } => {
                if target
                    .as_ref()
                    .is_some_and(|s| s.char_indices().nth(MAX_TARGET_CHARS).is_some())
                {
                    return invalid("countdown.target", "too long");
                }
                Ok(())
            }
            PcMsg::State(_) | PcMsg::Pong { .. } => Ok(()),
            PcMsg::Error { .. } => Ok(()),
        }
    }
}

fn invalid<T>(field: &'static str, detail: &'static str) -> Result<T, MsgError> {
    Err(MsgError::Invalid { field, detail })
}

fn check_seq(seq: u64) -> Result<(), MsgError> {
    if seq == 0 || seq > MAX_SEQ {
        return invalid("seq", "must be in 1..=2^53-1");
    }
    Ok(())
}

fn check_text(field: &'static str, s: &str, max: usize) -> Result<(), MsgError> {
    if s.chars().count() > max {
        return invalid(field, "too long");
    }
    if s.chars().any(char::is_control) {
        return invalid(field, "contains control characters");
    }
    Ok(())
}

/// A release ID: an opaque, non-empty token.
fn check_release(field: &'static str, s: &str) -> Result<(), MsgError> {
    if s.is_empty() {
        return invalid(field, "empty");
    }
    check_text(field, s, MAX_ID_CHARS)
}

fn check_name(field: &'static str, s: &str) -> Result<(), MsgError> {
    if s.trim().is_empty() {
        return invalid(field, "empty");
    }
    check_text(field, s, MAX_NAME_CHARS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::MAX_PLAINTEXT;
    use proptest::prelude::*;

    fn scan(seq: u64) -> Scan {
        Scan {
            seq,
            code: "8412345678905".into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: "default".into(),
            fields: BTreeMap::new(),
            release: None,
        }
    }

    #[test]
    fn scan_round_trip_and_tag() {
        let m = PhoneMsg::Scan(scan(7));
        let bytes = m.encode();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(v["t"], "scan");
        assert_eq!(v["seq"], 7);
        assert!(v.get("release").is_none());
        assert_eq!(PhoneMsg::decode(&bytes, None).unwrap(), Decoded::Msg(m));
    }

    #[test]
    fn countdown_targets_are_limited_in_characters() {
        let countdown = |n| PcMsg::Countdown {
            release: "r-1".into(),
            seconds: 5,
            target: Some("😀".repeat(n)),
        };
        let limit = countdown(1024);
        assert_eq!(
            PcMsg::decode(&limit.encode(), Some(PROTOCOL_VERSION)),
            Ok(Decoded::Msg(limit))
        );
        assert_eq!(
            PcMsg::decode(&countdown(1025).encode(), Some(PROTOCOL_VERSION)),
            invalid("countdown.target", "too long")
        );
    }

    #[test]
    fn cancel_takes_a_seq_or_a_release_never_both_or_neither() {
        let ok = |s: &str| PhoneMsg::decode(s.as_bytes(), None);
        assert!(matches!(
            ok(r#"{"t":"cancel","seq":5}"#),
            Ok(Decoded::Msg(PhoneMsg::Cancel {
                seq: Some(5),
                release: None
            }))
        ));
        assert!(matches!(
            ok(r#"{"t":"cancel","release":"r-1"}"#),
            Ok(Decoded::Msg(PhoneMsg::Cancel {
                seq: None,
                release: Some(_)
            }))
        ));
        for bad in [
            r#"{"t":"cancel"}"#,
            r#"{"t":"cancel","seq":5,"release":"r-1"}"#,
            r#"{"t":"cancel","seq":0}"#,
            r#"{"t":"cancel","release":""}"#,
        ] {
            assert!(matches!(ok(bad), Err(MsgError::Invalid { .. })), "{bad}");
        }
    }

    #[test]
    fn a_1_0_phone_cancel_still_decodes_and_a_1_1_cancel_keeps_the_old_shape() {
        let old = PhoneMsg::Cancel {
            seq: Some(9),
            release: None,
        };
        assert_eq!(old.encode(), br#"{"t":"cancel","seq":9}"#);
        let new = PhoneMsg::Cancel {
            seq: None,
            release: Some("r-1".into()),
        };
        assert_eq!(new.encode(), br#"{"t":"cancel","release":"r-1"}"#);
    }

    #[test]
    fn the_new_reasons_round_trip_and_an_older_peer_reads_them_as_other() {
        for r in [Reason::FocusChanged, Reason::ReleaseCancelled] {
            assert_eq!(Reason::parse(r.as_str()), Some(r));
        }
        // A 1.0 peer has no such variants: unknown reasons decode as `other` (SPEC §6.3).
        assert_eq!(Reason::parse("something_from_1_2"), Some(Reason::Other));
    }

    #[test]
    fn version_is_a_pair() {
        let h = PhoneMsg::Hello(Hello {
            v: PROTOCOL_VERSION,
            app: "0.1.0".into(),
            name: "Pixel".into(),
            platform: "android".into(),
            next_seq: 3,
            unconfirmed: vec![1, 2],
            profiles_rev: 0,
        });
        let v: serde_json::Value = serde_json::from_slice(&h.encode()).unwrap();
        assert_eq!(v["v"], serde_json::json!([1, 1]));
    }

    #[test]
    fn unknown_type_depends_on_peer_minor() {
        let raw = br#"{"t":"future_thing","x":1}"#;
        assert_eq!(PhoneMsg::decode(raw, None), Err(MsgError::UnknownType));
        assert_eq!(
            PhoneMsg::decode(raw, Some(PROTOCOL_VERSION)),
            Err(MsgError::UnknownType)
        );
        assert_eq!(
            PhoneMsg::decode(raw, Some(Version { major: 1, minor: 3 })),
            Ok(Decoded::Ignored)
        );
        assert!(PcMsg::decode(raw, Some(Version { major: 2, minor: 9 })).is_err());
    }

    #[test]
    fn an_error_names_the_message_and_the_mistake_and_nothing_it_held() {
        let said = |raw: &str| PhoneMsg::decode(raw.as_bytes(), None).unwrap_err();
        for (raw, t, class) in [
            (r#"{"t":"scan","seq":"SECRET"}"#, "scan", "invalid type"),
            (r#"{"t":"scan","seq":1}"#, "scan", "missing field"),
            (r#"{"t":"cancel","seq":-12345}"#, "cancel", "invalid value"),
        ] {
            assert_eq!(said(raw), MsgError::Malformed { t, class }, "{raw}");
        }
        let status = br#"{"t":"ack","seq":1,"status":"SECRET"}"#;
        assert_eq!(
            PcMsg::decode(status, None),
            Err(MsgError::Malformed {
                t: "ack",
                class: "unknown variant"
            })
        );
        assert_eq!(
            said(r#"{"t":"SECRET"}"#).to_string(),
            "unknown message type"
        );
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let raw = br#"{"t":"ping","n":4,"extra":"from a newer minor"}"#;
        assert_eq!(
            PhoneMsg::decode(raw, None).unwrap(),
            Decoded::Msg(PhoneMsg::Ping { n: 4 })
        );
    }

    #[test]
    fn unknown_reason_decodes_as_other() {
        let raw = br#"{"t":"ack","seq":1,"status":"deferred","reason":"new_reason"}"#;
        match PcMsg::decode(raw, None).unwrap() {
            Decoded::Msg(PcMsg::Ack(a)) => assert_eq!(a.reason, Some(Reason::Other)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn scan_validation() {
        assert!(scan(1).validate().is_ok());
        assert!(scan(0).validate().is_err());
        assert!(scan(MAX_SEQ).validate().is_ok());
        assert!(scan(MAX_SEQ + 1).validate().is_err());
        let mut s = scan(1);
        s.code = String::new();
        assert!(s.validate().is_err());
        let mut s = scan(1);
        s.code = "x".repeat(MAX_CODE_CHARS + 1);
        assert!(s.validate().is_err());
        let mut s = scan(1);
        s.at = "yesterday".into();
        assert!(s.validate().is_err());
        let mut s = scan(1);
        s.at = "2026-12-15T10:20:30".into();
        assert!(s.validate().is_err(), "offset is mandatory");
        // Control characters inside the code are allowed here; profiles handle them.
        let mut s = scan(1);
        s.code = "A\u{1d}B".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn hello_unconfirmed_must_be_below_next_seq() {
        let mut h = Hello {
            v: PROTOCOL_VERSION,
            app: "0.1.0".into(),
            name: "Pixel".into(),
            platform: "android".into(),
            next_seq: 5,
            unconfirmed: vec![4],
            profiles_rev: 0,
        };
        assert!(PhoneMsg::Hello(h.clone()).validate().is_ok());
        h.unconfirmed = vec![5];
        assert!(PhoneMsg::Hello(h).validate().is_err());
    }

    /// A `sync` that does not fit in one Noise message can never be sent: the PC would drop
    /// the connection every time and the phone would not get through again.
    #[test]
    fn a_hello_and_a_sync_at_the_cap_fit_in_one_message() {
        // The longest each item can be.
        let item = SyncItem {
            seq: MAX_SEQ,
            status: Status::Uncertain,
            reason: Some(Reason::InjectionUnavailable),
            at: Some("2026-12-15T10:20:30.123456789+01:00".into()),
        };
        assert!(crate::time::is_rfc3339(item.at.as_deref().unwrap()));
        let sync = PcMsg::Sync {
            items: vec![item; MAX_UNCONFIRMED],
        };
        assert!(sync.validate().is_ok());
        assert!(
            sync.encode().len() <= MAX_PLAINTEXT,
            "{}",
            sync.encode().len()
        );

        let hello = PhoneMsg::Hello(Hello {
            v: PROTOCOL_VERSION,
            app: "\"".repeat(MAX_ID_CHARS),
            name: "😀".repeat(MAX_NAME_CHARS),
            platform: "\"".repeat(MAX_ID_CHARS),
            next_seq: MAX_SEQ + 1,
            unconfirmed: vec![MAX_SEQ; MAX_UNCONFIRMED],
            profiles_rev: MAX_SEQ,
        });
        assert!(hello.validate().is_ok());
        assert!(hello.encode().len() <= MAX_PLAINTEXT);
    }

    #[test]
    fn ack_cannot_be_unknown() {
        let raw = br#"{"t":"ack","seq":1,"status":"unknown"}"#;
        assert!(PcMsg::decode(raw, None).is_err());
    }

    #[test]
    fn status_finality() {
        for s in [
            Status::Typed,
            Status::Rejected,
            Status::Failed,
            Status::Uncertain,
            Status::Cancelled,
        ] {
            assert!(s.is_final());
            assert_eq!(Status::parse(s.as_str()), Some(s));
        }
        for s in [
            Status::Received,
            Status::Typing,
            Status::Deferred,
            Status::Unknown,
        ] {
            assert!(!s.is_final());
        }
    }

    proptest! {
        #[test]
        fn decode_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..512)) {
            let _ = PhoneMsg::decode(&bytes, None);
            let _ = PcMsg::decode(&bytes, Some(Version { major: 1, minor: 5 }));
        }

        #[test]
        fn decode_arbitrary_json_never_panics(t in "[a-z_]{0,12}", n in any::<i64>(), s in ".{0,40}") {
            let raw = serde_json::json!({"t": t, "seq": n, "n": n, "code": s, "name": s}).to_string();
            let _ = PhoneMsg::decode(raw.as_bytes(), None);
            let _ = PcMsg::decode(raw.as_bytes(), None);
        }

        #[test]
        fn valid_scans_round_trip(seq in 1u64..=MAX_SEQ, code in "[^\u{0}-\u{1f}]{1,100}") {
            let mut s = scan(seq);
            s.code = code;
            let m = PhoneMsg::Scan(s);
            prop_assert_eq!(PhoneMsg::decode(&m.encode(), None).unwrap(), Decoded::Msg(m));
        }
    }
}

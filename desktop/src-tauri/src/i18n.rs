//! Tray strings come from the same JSON dictionaries as the window (SPEC §13).

use std::collections::HashMap;
use std::sync::OnceLock;

static EN: OnceLock<HashMap<String, String>> = OnceLock::new();
static ES: OnceLock<HashMap<String, String>> = OnceLock::new();

fn dict(lang: &str) -> &'static HashMap<String, String> {
    let parse = |s: &str| serde_json::from_str(s).expect("locale files are valid JSON");
    if lang == "es" {
        ES.get_or_init(|| parse(include_str!("../../ui/src/locales/es.json")))
    } else {
        EN.get_or_init(|| parse(include_str!("../../ui/src/locales/en.json")))
    }
}

/// `en` or `es` from the setting, following the OS when it is `system`.
pub fn resolve(pref: &str) -> &'static str {
    match pref {
        "en" => "en",
        "es" => "es",
        _ => system(),
    }
}

/// `en` or `es`, the language of the OS.
pub fn system() -> &'static str {
    if system_language().starts_with("es") {
        "es"
    } else {
        "en"
    }
}

pub fn t(lang: &str, key: &str, params: &[(&str, String)]) -> String {
    let s = dict(lang)
        .get(key)
        .or_else(|| dict("en").get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned());
    params
        .iter()
        .fold(s, |acc, (k, v)| acc.replace(&format!("{{{k}}}"), v))
}

#[cfg(windows)]
fn system_language() -> String {
    use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
    // SAFETY: trivial Win32 call.
    let lang = unsafe { GetUserDefaultUILanguage() };
    // Primary language ID 0x0A is Spanish.
    if lang & 0x3ff == 0x0a {
        "es".into()
    } else {
        "en".into()
    }
}

/// Apps started from the Finder get no `LANG`: the first preferred language is in the global
/// defaults (`("es-ES", "en-US")`, with or without quotes).
#[cfg(target_os = "macos")]
fn system_language() -> String {
    std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.lines()
                .map(|l| l.trim().trim_matches(|c| c == '"' || c == ','))
                .find(|l| !l.is_empty() && *l != "(" && *l != ")")
                .map(str::to_lowercase)
        })
        .unwrap_or_default()
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"]
        .iter()
        .filter_map(|v| std::env::var(v).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .unwrap_or_default()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_dictionaries_have_the_same_keys() {
        let en = dict("en");
        let es = dict("es");
        let mut missing: Vec<_> = en.keys().filter(|k| !es.contains_key(*k)).collect();
        missing.extend(es.keys().filter(|k| !en.contains_key(*k)));
        assert!(
            missing.is_empty(),
            "keys missing in one language: {missing:?}"
        );
    }

    #[test]
    fn every_protocol_reason_and_status_is_translated() {
        use bb_core::msg::{Reason, Status};
        for r in [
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
            Reason::Other,
        ] {
            assert!(dict("en").contains_key(&format!("reason.{}", r.as_str())));
        }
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
            assert!(dict("en").contains_key(&format!("scan.{}", s.as_str())));
        }
    }

    #[test]
    fn placeholders() {
        assert_eq!(
            t("en", "tray.connected", &[("n", "2".into())]),
            "2 phone(s) connected"
        );
    }
}

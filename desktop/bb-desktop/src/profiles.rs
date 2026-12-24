//! `profiles.json`: the profile set of this PC (SPEC §8).
//!
//! Every change is validated, written atomically and only then applied, so a failed write
//! never leaves memory and disk disagreeing. `rev` goes up by one on every change and never
//! goes down: phones compare it to decide whether to ask for the set again.

use std::fmt;
use std::io;
use std::path::PathBuf;

use bb_core::frame::MAX_FRAME;
use bb_core::ident::to_hex;
use bb_core::msg::PcMsg;
use bb_core::profile::{DEFAULT_PROFILE_ID, FieldProblem, Profile, ProfileSet};
use bb_core::rng::SharedRng;
use serde::Serialize;

use crate::store;

/// Largest `profiles` message: one frame less the Noise tag. A larger set could not be sent
/// and every phone would lose its connection.
const MAX_PROFILES_BYTES: usize = MAX_FRAME - 16;

fn message_bytes(set: &ProfileSet) -> usize {
    PcMsg::Profiles {
        rev: set.rev,
        items: set.items.clone(),
    }
    .encode()
    .len()
}

/// A profile must be valid to be stored. A broken field gets its own error, which the window
/// translates.
fn check(p: &Profile) -> Result<(), ProfileError> {
    p.check_fields().map_err(|e| ProfileError::Field {
        problem: e.problem,
        number: e.index + 1,
    })?;
    p.validate().map_err(ProfileError::Invalid)
}

/// Why a profile operation was refused. `code()` is stable and the window translates it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "code", content = "detail", rename_all = "snake_case")]
pub enum ProfileError {
    /// The profile breaks a rule (unknown key, text with control characters…).
    Invalid(String),
    /// A field definition breaks a rule; `number` counts from 1.
    Field {
        problem: FieldProblem,
        number: usize,
    },
    /// The profiles together are too large to be sent to the phones.
    TooLarge,
    /// The built-in profile cannot be deleted.
    DefaultUndeletable,
    NotFound,
    /// The file could not be written; nothing changed.
    Io(String),
    /// Imported text is not a profile, a list of profiles or a profile set.
    ImportFormat(String),
    /// The PC cannot type the test right now (paused, unavailable…).
    CannotTest(String),
}

impl ProfileError {
    pub fn code(&self) -> &'static str {
        match self {
            ProfileError::Invalid(_) => "invalid",
            ProfileError::Field { .. } => "field",
            ProfileError::TooLarge => "too_large",
            ProfileError::DefaultUndeletable => "default_undeletable",
            ProfileError::NotFound => "not_found",
            ProfileError::Io(_) => "io",
            ProfileError::ImportFormat(_) => "import_format",
            ProfileError::CannotTest(_) => "cannot_test",
        }
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::Invalid(d)
            | ProfileError::Io(d)
            | ProfileError::ImportFormat(d)
            | ProfileError::CannotTest(d) => write!(f, "{}: {d}", self.code()),
            ProfileError::Field { problem, number } => {
                write!(f, "{}: {number} {problem:?}", self.code())
            }
            _ => f.write_str(self.code()),
        }
    }
}

pub struct Profiles {
    path: PathBuf,
    set: ProfileSet,
}

impl Profiles {
    /// Loads `profiles.json`. A missing file gives the built-in set; a damaged file is kept
    /// aside as `profiles.json.corrupt` (see [`store::read_json`]); invalid items are dropped
    /// and the built-in profile is put back if it is missing, so the PC always starts.
    pub fn load(path: PathBuf) -> io::Result<Self> {
        let mut set: ProfileSet = store::read_json(&path)?;
        let cleaned = replace_line_separators(&mut set);
        let before = set.items.len();
        set.items.retain(|p| match p.validate() {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("dropping profile {:?} from profiles.json: {e}", p.id);
                false
            }
        });
        let mut seen = std::collections::HashSet::new();
        set.items.retain(|p| seen.insert(p.id.clone()));
        let mut repaired = cleaned || set.items.len() != before;
        if set.get(DEFAULT_PROFILE_ID).is_none() {
            set.items.insert(0, Profile::builtin_default());
            repaired = true;
        }
        set.rev = set.rev.max(1);
        let mut me = Self { path, set };
        if repaired {
            // A repair is a change: phones holding the old revision must fetch the new set.
            me.set.rev += 1;
            if let Err(e) = me.write(&me.set) {
                tracing::error!("cannot save repaired profiles.json: {e}");
            }
        }
        Ok(me)
    }

    pub fn set(&self) -> &ProfileSet {
        &self.set
    }

    pub fn rev(&self) -> u64 {
        self.set.rev
    }

    fn write(&self, set: &ProfileSet) -> io::Result<()> {
        store::write_json(&self.path, set)
    }

    fn commit(&mut self, mut next: ProfileSet) -> Result<(), ProfileError> {
        next.rev = self.set.rev + 1;
        next.validate().map_err(ProfileError::Invalid)?;
        // A set that is already too large (an edited file) can still be made smaller.
        let size = message_bytes(&next);
        if size > MAX_PROFILES_BYTES && size > message_bytes(&self.set) {
            return Err(ProfileError::TooLarge);
        }
        self.write(&next)
            .map_err(|e| ProfileError::Io(e.to_string()))?;
        self.set = next;
        Ok(())
    }

    fn fresh_id(&self, rng: &SharedRng) -> String {
        loop {
            let mut b = [0u8; 8];
            rng.fill(&mut b);
            let id = to_hex(&b);
            if self.set.get(&id).is_none() {
                return id;
            }
        }
    }

    /// Creates the profile (empty `id`) or replaces the one with that `id`. Returns the id.
    pub fn save(&mut self, mut p: Profile, rng: &SharedRng) -> Result<String, ProfileError> {
        p.name = p.name.trim().to_owned();
        let mut next = self.set.clone();
        if p.id.is_empty() {
            p.id = self.fresh_id(rng);
            next.items.push(p.clone());
        } else if let Some(slot) = next.items.iter_mut().find(|q| q.id == p.id) {
            *slot = p.clone();
        } else {
            // An unknown, non-empty id is a new profile with a chosen id (import, tests).
            next.items.push(p.clone());
        }
        check(&p)?;
        self.commit(next)?;
        Ok(p.id)
    }

    pub fn delete(&mut self, id: &str) -> Result<(), ProfileError> {
        if id == DEFAULT_PROFILE_ID {
            return Err(ProfileError::DefaultUndeletable);
        }
        let mut next = self.set.clone();
        let before = next.items.len();
        next.items.retain(|p| p.id != id);
        if next.items.len() == before {
            return Err(ProfileError::NotFound);
        }
        self.commit(next)
    }

    /// Imports a profile set (`{"rev":…,"items":[…]}`), a list of profiles or one profile.
    /// Profiles with a known id replace the existing one; the others are added. Nothing is
    /// applied unless every imported profile is valid. Returns how many were imported.
    pub fn import(&mut self, json: &str, rng: &SharedRng) -> Result<usize, ProfileError> {
        let value: serde_json::Value =
            serde_json::from_str(json).map_err(|e| ProfileError::ImportFormat(e.to_string()))?;
        let items: Vec<Profile> = if value.get("items").is_some() {
            serde_json::from_value::<ProfileSet>(value)
                .map(|s| s.items)
                .map_err(|e| ProfileError::ImportFormat(e.to_string()))?
        } else if value.is_array() {
            serde_json::from_value(value).map_err(|e| ProfileError::ImportFormat(e.to_string()))?
        } else {
            vec![
                serde_json::from_value(value)
                    .map_err(|e| ProfileError::ImportFormat(e.to_string()))?,
            ]
        };
        if items.is_empty() {
            return Err(ProfileError::ImportFormat("no profiles".into()));
        }
        let mut next = self.set.clone();
        for mut p in items {
            p.name = p.name.trim().to_owned();
            check(&p)?;
            if p.id.is_empty() {
                p.id = to_hex(&{
                    let mut b = [0u8; 8];
                    rng.fill(&mut b);
                    b
                });
            }
            match next.items.iter_mut().find(|q| q.id == p.id) {
                Some(slot) => *slot = p,
                None => next.items.push(p),
            }
        }
        let n = next.items.len();
        let count = n.saturating_sub(self.set.items.len()).max(1);
        self.commit(next)?;
        Ok(count)
    }
}

/// U+2028 and U+2029 in field labels, options and defaults used to be accepted. They become
/// spaces on load, so that the check for them does not drop a saved profile.
fn replace_line_separators(set: &mut ProfileSet) -> bool {
    let mut changed = false;
    for f in set.items.iter_mut().flat_map(|p| &mut p.fields) {
        let texts = std::iter::once(&mut f.label)
            .chain(&mut f.options)
            .chain(&mut f.default);
        for text in texts {
            if text.contains(['\u{2028}', '\u{2029}']) {
                *text = text.replace(['\u{2028}', '\u{2029}'], " ");
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::profile::Token;

    fn text(t: &str) -> Token {
        Token::Text { text: t.into() }
    }

    fn rng() -> SharedRng {
        SharedRng::deterministic_for_tests(7)
    }

    fn open(dir: &std::path::Path) -> Profiles {
        Profiles::load(dir.join("profiles.json")).unwrap()
    }

    fn inventory() -> Profile {
        Profile {
            id: String::new(),
            name: "Inventory".into(),
            before: vec![text("LOT-")],
            ..Profile::builtin_default()
        }
    }

    #[test]
    fn starts_with_the_default_and_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        assert_eq!(p.set().items.len(), 1);
        let id = p.save(inventory(), &rng()).unwrap();
        assert_eq!(id.len(), 16);
        let rev = p.rev();
        drop(p);
        let p = open(dir.path());
        assert_eq!(p.rev(), rev);
        assert_eq!(p.set().get(&id).unwrap().name, "Inventory");
    }

    /// Versions up to 1.0 of the field rules saved these; loading must not lose the profile.
    #[test]
    fn saved_line_separators_become_spaces_and_the_profile_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let json = "{\"rev\":3,\"items\":[{\"id\":\"a\",\"name\":\"A\",\"fields\":[\
            {\"id\":\"c\",\"label\":\"Lot\u{2028}code\",\"type\":\"choice\",\"mode\":\"each\",\
            \"options\":[\"x\u{2029}y\"],\"default\":\"x\u{2029}y\"}]}]}";
        std::fs::write(dir.path().join("profiles.json"), json).unwrap();
        let p = open(dir.path());
        let f = &p.set().get("a").expect("the profile is kept").fields[0];
        assert_eq!(f.label, "Lot code");
        assert_eq!(f.options, ["x y"]);
        assert_eq!(f.default.as_deref(), Some("x y"));
        assert_eq!(p.rev(), 4, "phones must fetch the repaired set");
        drop(p);
        assert_eq!(open(dir.path()).rev(), 4, "and it is saved");
    }

    #[test]
    fn rev_goes_up_on_every_change_and_never_down() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        let r0 = p.rev();
        let id = p.save(inventory(), &rng()).unwrap();
        let mut edited = p.set().get(&id).unwrap().clone();
        edited.name = "Inventory 2".into();
        p.save(edited, &rng()).unwrap();
        p.delete(&id).unwrap();
        assert_eq!(p.rev(), r0 + 3);
        // A refused change does not move it.
        let mut bad = Profile::builtin_default();
        bad.before = vec![text("a\nb")];
        assert!(matches!(p.save(bad, &rng()), Err(ProfileError::Invalid(_))));
        assert_eq!(p.rev(), r0 + 3);
    }

    #[test]
    fn the_default_cannot_be_deleted_but_can_be_edited() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        assert_eq!(
            p.delete(DEFAULT_PROFILE_ID),
            Err(ProfileError::DefaultUndeletable)
        );
        let mut d = p.set().get(DEFAULT_PROFILE_ID).unwrap().clone();
        d.before = vec![text("X")];
        p.save(d, &rng()).unwrap();
        assert_eq!(p.set().get(DEFAULT_PROFILE_ID).unwrap().before.len(), 1);
        assert_eq!(p.delete("nope"), Err(ProfileError::NotFound));
    }

    #[test]
    fn a_failed_write_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        let before = p.set().clone();
        // The target path is now a directory: the atomic rename fails.
        std::fs::remove_file(dir.path().join("profiles.json")).ok();
        std::fs::create_dir(dir.path().join("profiles.json")).unwrap();
        assert!(matches!(
            p.save(inventory(), &rng()),
            Err(ProfileError::Io(_))
        ));
        assert_eq!(p.set(), &before);
    }

    #[test]
    fn a_damaged_file_starts_from_the_default_and_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("profiles.json"), b"{broken").unwrap();
        let p = open(dir.path());
        assert!(p.set().get(DEFAULT_PROFILE_ID).is_some());
        assert!(dir.path().join("profiles.json.corrupt").exists());
    }

    #[test]
    fn invalid_items_are_dropped_and_the_default_is_restored() {
        let dir = tempfile::tempdir().unwrap();
        let raw = r#"{"rev":9,"items":[
            {"id":"good","name":"Good","before":[{"text":"A"}]},
            {"id":"bad","name":"Bad","after":[{"key":"Hyper"}]},
            {"id":"good","name":"Twin"}]}"#;
        std::fs::write(dir.path().join("profiles.json"), raw).unwrap();
        let p = open(dir.path());
        let ids: Vec<_> = p.set().items.iter().map(|q| q.id.as_str()).collect();
        assert_eq!(ids, ["default", "good"]);
        assert!(p.rev() > 9, "a repair is a change");
    }

    #[test]
    fn profiles_with_fields_are_kept_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let raw = r#"{"rev":2,"items":[
            {"id":"default","name":"Default","after":[{"key":"Enter"}]},
            {"id":"inv","name":"Inv","before":[{"field":"lot"}],
             "fields":[{"id":"lot","label":"Lot","type":"text","mode":"batch","required":true}]}]}"#;
        std::fs::write(dir.path().join("profiles.json"), raw).unwrap();
        let p = open(dir.path());
        let inv = p.set().get("inv").unwrap();
        assert_eq!(inv.fields.len(), 1);
        assert_eq!(p.rev(), 2, "nothing to repair");
    }

    #[test]
    fn a_broken_field_is_refused_and_named() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        let rev = p.rev();
        let ghost = r#"{"id":"g","name":"G","after":[{"field":"nope"}]}"#;
        assert!(matches!(
            p.import(ghost, &rng()),
            Err(ProfileError::Invalid(_))
        ));
        let twice = r#"{"id":"t","name":"T","fields":[
            {"id":"a","label":"A","type":"text","mode":"each"},
            {"id":"a","label":"B","type":"text","mode":"each"}]}"#;
        assert_eq!(
            p.import(twice, &rng()),
            Err(ProfileError::Field {
                problem: FieldProblem::DuplicateId,
                number: 2
            })
        );
        assert_eq!(p.rev(), rev, "nothing changed");
    }

    #[test]
    fn the_set_must_fit_in_one_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        let big = |name: &str| Profile {
            id: String::new(),
            name: name.into(),
            before: vec![text(&"x".repeat(256)); 64],
            after: vec![text(&"x".repeat(256)); 64],
            ..Profile::builtin_default()
        };
        let first = p.save(big("One"), &rng()).unwrap();
        let rev = p.rev();
        assert_eq!(p.save(big("Two"), &rng()), Err(ProfileError::TooLarge));
        assert_eq!(p.rev(), rev);
        p.delete(&first).unwrap();
    }

    #[test]
    fn import_accepts_a_set_a_list_or_one_profile_and_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = open(dir.path());
        let one = r#"{"id":"a","name":"A"}"#;
        assert_eq!(p.import(one, &rng()).unwrap(), 1);
        let list = r#"[{"id":"a","name":"A2"},{"id":"b","name":"B"}]"#;
        assert_eq!(p.import(list, &rng()).unwrap(), 1, "one new, one replaced");
        assert_eq!(p.set().get("a").unwrap().name, "A2");
        let rev = p.rev();
        let mixed = r#"[{"id":"c","name":"C"},{"id":"d","name":"D","after":[{"key":"Hyper"}]}]"#;
        assert!(matches!(
            p.import(mixed, &rng()),
            Err(ProfileError::Invalid(_))
        ));
        assert!(p.set().get("c").is_none(), "nothing applied");
        assert_eq!(p.rev(), rev);
        assert!(matches!(
            p.import("not json", &rng()),
            Err(ProfileError::ImportFormat(_))
        ));
        assert!(matches!(
            p.import("[]", &rng()),
            Err(ProfileError::ImportFormat(_))
        ));
        let exported = serde_json::to_string(p.set()).unwrap();
        assert!(
            p.import(&exported, &rng()).is_ok(),
            "an export imports back"
        );
    }
}

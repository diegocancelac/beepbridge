//! Ledger rules (SPEC §6.5): how the PC decides, for a `(device_id, seq)`, whether a scan
//! may be typed. Storage lives in the desktop crate; the rules live here so they are written
//! and tested once.
//!
//! Invariant: a scan is typed at most once. Anything the PC cannot vouch for is answered
//! with a status, never typed again.

use crate::msg::{Reason, Status};

/// Ledger purge: final entries older than this are deleted.
pub const PURGE_AFTER_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A ledger row as the rules need it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub status: Status,
    pub reason: Option<Reason>,
}

/// Decision for an incoming `scan`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// Already known: answer with this status, never queue it again.
    Known(Entry),
    /// Known as `deferred`: the PC handed it back before typing it, so it may be queued
    /// again (this is how a released backlog item is delivered).
    Requeue,
    /// Not in the ledger but at or below the purge watermark: never type it.
    Purged,
    /// New: queue it.
    New,
}

/// SPEC §6.5 lookup order: ledger entry, then watermark, then new.
pub fn lookup(entry: Option<Entry>, purged_through: Option<u64>, seq: u64) -> Lookup {
    match entry {
        Some(e) if e.status == Status::Deferred => Lookup::Requeue,
        Some(e) => Lookup::Known(e),
        None if purged_through.is_some_and(|w| seq <= w) => Lookup::Purged,
        None => Lookup::New,
    }
}

/// Status reported for a `seq` in `sync` (answer to `hello.unconfirmed`).
pub fn sync_status(entry: Option<Entry>, purged_through: Option<u64>, seq: u64) -> Entry {
    match lookup(entry, purged_through, seq) {
        Lookup::Known(e) => e,
        Lookup::Requeue => Entry {
            status: Status::Deferred,
            reason: entry.and_then(|e| e.reason),
        },
        Lookup::Purged => Entry {
            status: Status::Uncertain,
            reason: Some(Reason::Purged),
        },
        Lookup::New => Entry {
            status: Status::Unknown,
            reason: None,
        },
    }
}

/// Whether a ledger entry may move from `from` to `to`.
pub fn can_transition(from: Status, to: Status) -> bool {
    use Status::*;
    matches!(
        (from, to),
        (Received, Typing | Deferred | Cancelled | Rejected)
            | (Typing, Typed | Failed | Uncertain)
            | (Deferred, Received | Cancelled)
    )
}

/// What a `cancel` does to an entry: `Some(new)` if it changes, `None` to just report.
pub fn cancel(current: Status) -> Option<Status> {
    matches!(current, Status::Received | Status::Deferred).then_some(Status::Cancelled)
}

/// Takes a scan out of `typing` in the one case where the running PC knows that no key was
/// sent: it goes back to `received`, and from there is handed back like any queued scan.
///
/// Deliberately not part of [`can_transition`], so that no other path leads back to `typing`.
/// Never for an entry found in `typing` on start: see [`recover_on_start`].
pub fn withdraw(current: Status) -> Option<Status> {
    (current == Status::Typing).then_some(Status::Received)
}

/// What happens to an entry found on start, left by a previous run.
///
/// - `typing`: the injector may or may not have run: `uncertain/crashed`, never retried.
/// - `received`: still queued, never typed: handed back as `deferred`.
pub fn recover_on_start(e: Entry) -> Option<Entry> {
    match e.status {
        Status::Typing => Some(Entry {
            status: Status::Uncertain,
            reason: Some(Reason::Crashed),
        }),
        Status::Received => Some(Entry {
            status: Status::Deferred,
            reason: None,
        }),
        _ => None,
    }
}

/// Whether an entry is eligible for purging at `now_ms`.
pub fn purgeable(status: Status, updated_ms: i64, has_pending_log_row: bool, now_ms: i64) -> bool {
    status.is_final() && !has_pending_log_row && now_ms - updated_ms > PURGE_AFTER_MS
}

/// New watermark after purging `purged_max` (never decreases).
pub fn next_watermark(current: Option<u64>, purged_max: Option<u64>) -> Option<u64> {
    match (current, purged_max) {
        (Some(c), Some(p)) => Some(c.max(p)),
        (c, p) => c.or(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn e(status: Status) -> Entry {
        Entry {
            status,
            reason: None,
        }
    }

    #[test]
    fn known_entries_are_never_new() {
        for s in [
            Status::Received,
            Status::Typing,
            Status::Typed,
            Status::Failed,
            Status::Uncertain,
            Status::Rejected,
            Status::Cancelled,
        ] {
            assert_eq!(lookup(Some(e(s)), None, 5), Lookup::Known(e(s)));
            assert_eq!(lookup(Some(e(s)), Some(100), 5), Lookup::Known(e(s)));
        }
        assert_eq!(lookup(Some(e(Status::Deferred)), None, 5), Lookup::Requeue);
    }

    #[test]
    fn watermark_blocks_purged_seqs() {
        assert_eq!(lookup(None, Some(10), 10), Lookup::Purged);
        assert_eq!(lookup(None, Some(10), 3), Lookup::Purged);
        assert_eq!(lookup(None, Some(10), 11), Lookup::New);
        assert_eq!(lookup(None, None, 1), Lookup::New);
        assert_eq!(
            sync_status(None, Some(10), 4),
            Entry {
                status: Status::Uncertain,
                reason: Some(Reason::Purged)
            }
        );
        assert_eq!(sync_status(None, Some(10), 11).status, Status::Unknown);
    }

    #[test]
    fn recovery_never_retries_typing() {
        assert_eq!(
            recover_on_start(e(Status::Typing)),
            Some(Entry {
                status: Status::Uncertain,
                reason: Some(Reason::Crashed)
            })
        );
        assert_eq!(
            recover_on_start(e(Status::Received)).unwrap().status,
            Status::Deferred
        );
        assert_eq!(recover_on_start(e(Status::Typed)), None);
    }

    #[test]
    fn transitions() {
        assert!(can_transition(Status::Received, Status::Typing));
        assert!(can_transition(Status::Typing, Status::Typed));
        assert!(can_transition(Status::Deferred, Status::Received));
        assert!(!can_transition(Status::Typing, Status::Received));
        assert!(!can_transition(Status::Typing, Status::Deferred));
        assert!(!can_transition(Status::Typed, Status::Typing));
        assert!(!can_transition(Status::Uncertain, Status::Received));
        assert_eq!(cancel(Status::Received), Some(Status::Cancelled));
        assert_eq!(cancel(Status::Typing), None);
        assert_eq!(cancel(Status::Typed), None);
    }

    #[test]
    fn only_a_scan_being_typed_can_be_withdrawn() {
        assert_eq!(withdraw(Status::Typing), Some(Status::Received));
        for s in [
            Status::Received,
            Status::Typed,
            Status::Deferred,
            Status::Rejected,
            Status::Failed,
            Status::Uncertain,
            Status::Cancelled,
            Status::Unknown,
        ] {
            assert_eq!(withdraw(s), None, "{s:?}");
        }
    }

    #[test]
    fn purge_rules() {
        let day = 24 * 60 * 60 * 1000;
        assert!(purgeable(Status::Typed, 0, false, 31 * day));
        assert!(!purgeable(Status::Typed, 0, true, 31 * day));
        assert!(!purgeable(Status::Typed, 0, false, 29 * day));
        assert!(!purgeable(Status::Typing, 0, false, 365 * day));
        assert!(!purgeable(Status::Deferred, 0, false, 365 * day));
    }

    proptest! {
        #[test]
        fn watermark_never_decreases(c in proptest::option::of(any::<u64>()), p in proptest::option::of(any::<u64>())) {
            let n = next_watermark(c, p);
            if let Some(c) = c { prop_assert!(n.unwrap() >= c); }
            if let Some(p) = p { prop_assert!(n.unwrap() >= p); }
        }

        /// From any status, no path leads back to `typing` once it has left it.
        #[test]
        fn typing_is_entered_at_most_once(path in prop::collection::vec(0usize..9, 0..12)) {
            let all = [Status::Received, Status::Typing, Status::Typed, Status::Deferred,
                Status::Rejected, Status::Failed, Status::Uncertain, Status::Cancelled, Status::Unknown];
            let mut s = Status::Received;
            let mut typing_entries = 0;
            for i in path {
                let to = all[i];
                if can_transition(s, to) {
                    if to == Status::Typing { typing_entries += 1; }
                    s = to;
                }
            }
            prop_assert!(typing_entries <= 1);
        }
    }
}

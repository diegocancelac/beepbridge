//! The PC ledger (SPEC §6.5): every `(device_id, seq)` received, with its status, in SQLite.
//!
//! Writes use `synchronous = FULL`: when [`Ledger::set_status`] returns for `typing`, the
//! entry is on disk, so a crash during injection is found on the next start and reported as
//! `uncertain/crashed` instead of being typed again.

use std::path::Path;

use bb_core::ident::DeviceId;
use bb_core::ledger::{self as rules, Entry};
use bb_core::msg::{Reason, Status};
use rusqlite::{Connection, OptionalExtension, params};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum LedgerError {
    #[error("ledger database: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("invalid transition {from:?} → {to:?} for seq {seq}")]
    Transition { seq: u64, from: Status, to: Status },
    #[error("entry for seq {0} not found")]
    Missing(u64),
    #[error("entry for seq {0} already exists")]
    Exists(u64),
}

pub type Result<T> = std::result::Result<T, LedgerError>;

/// A row as shown in the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub device: DeviceId,
    pub seq: u64,
    pub status: Status,
    pub reason: Option<Reason>,
    pub updated_at: i64,
}

pub struct Ledger {
    db: Connection,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entries (
    device_id   TEXT    NOT NULL,
    seq         INTEGER NOT NULL,
    status      TEXT    NOT NULL,
    reason      TEXT,
    received_at INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    -- Pending CSV scan log row (phase 3). Entries with a pending row are never purged.
    log_row     TEXT,
    PRIMARY KEY (device_id, seq)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS entries_status ON entries(status, updated_at);
CREATE TABLE IF NOT EXISTS watermarks (
    device_id      TEXT    PRIMARY KEY,
    purged_through INTEGER NOT NULL
) WITHOUT ROWID;
";

fn reason_str(r: Option<Reason>) -> Option<&'static str> {
    r.map(Reason::as_str)
}

fn to_i64(seq: u64) -> i64 {
    // Protocol validation caps seq at 2^53 - 1.
    i64::try_from(seq).unwrap_or(i64::MAX)
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(db: Connection) -> Result<Self> {
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "FULL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(SCHEMA)?;
        db.pragma_update(None, "user_version", 1)?;
        Ok(Self { db })
    }

    /// Applies the start-up rules to entries left by a previous run. Returns how many changed.
    pub fn recover_on_start(&mut self, now: i64) -> Result<usize> {
        let tx = self.db.transaction()?;
        let mut changed = 0;
        for status in [Status::Typing, Status::Received] {
            let to = rules::recover_on_start(Entry {
                status,
                reason: None,
            })
            .expect("both statuses have a recovery rule");
            changed += tx.execute(
                "UPDATE entries SET status = ?1, reason = ?2, updated_at = ?3 WHERE status = ?4",
                params![
                    to.status.as_str(),
                    reason_str(to.reason),
                    now,
                    status.as_str()
                ],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn get(&self, dev: &DeviceId, seq: u64) -> Result<Option<Entry>> {
        Ok(self
            .db
            .query_row(
                "SELECT status, reason FROM entries WHERE device_id = ?1 AND seq = ?2",
                params![dev.to_hex(), to_i64(seq)],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
            )
            .optional()?
            .map(|(s, r)| Entry {
                status: Status::parse(&s).unwrap_or(Status::Uncertain),
                reason: r.as_deref().and_then(Reason::parse),
            }))
    }

    pub fn watermark(&self, dev: &DeviceId) -> Result<Option<u64>> {
        Ok(self
            .db
            .query_row(
                "SELECT purged_through FROM watermarks WHERE device_id = ?1",
                params![dev.to_hex()],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|v| v as u64))
    }

    /// SPEC §6.5 lookup for an incoming scan.
    pub fn lookup(&self, dev: &DeviceId, seq: u64) -> Result<rules::Lookup> {
        Ok(rules::lookup(
            self.get(dev, seq)?,
            self.watermark(dev)?,
            seq,
        ))
    }

    /// Status for `sync`.
    pub fn sync_status(&self, dev: &DeviceId, seq: u64) -> Result<Entry> {
        Ok(rules::sync_status(
            self.get(dev, seq)?,
            self.watermark(dev)?,
            seq,
        ))
    }

    /// Records a new scan as `received`.
    pub fn insert_received(&mut self, dev: &DeviceId, seq: u64, now: i64) -> Result<()> {
        let n = self.db.execute(
            "INSERT OR IGNORE INTO entries (device_id, seq, status, received_at, updated_at)
             VALUES (?1, ?2, 'received', ?3, ?3)",
            params![dev.to_hex(), to_i64(seq), now],
        )?;
        if n == 0 {
            return Err(LedgerError::Exists(seq));
        }
        Ok(())
    }

    /// Moves an entry to `to` if the transition is allowed. Durable when it returns.
    pub fn set_status(
        &mut self,
        dev: &DeviceId,
        seq: u64,
        to: Status,
        reason: Option<Reason>,
        now: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        let from: String = tx
            .query_row(
                "SELECT status FROM entries WHERE device_id = ?1 AND seq = ?2",
                params![dev.to_hex(), to_i64(seq)],
                |r| r.get(0),
            )
            .optional()?
            .ok_or(LedgerError::Missing(seq))?;
        let from = Status::parse(&from).unwrap_or(Status::Uncertain);
        if !rules::can_transition(from, to) {
            return Err(LedgerError::Transition { seq, from, to });
        }
        tx.execute(
            "UPDATE entries SET status = ?3, reason = ?4, updated_at = ?5
             WHERE device_id = ?1 AND seq = ?2",
            params![
                dev.to_hex(),
                to_i64(seq),
                to.as_str(),
                reason_str(reason),
                now
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Takes back a `typing` entry of which no key was sent (see [`rules::withdraw`]), with
    /// any row waiting for the scan log. Durable when it returns.
    pub fn withdraw_typing(&mut self, dev: &DeviceId, seq: u64, now: i64) -> Result<()> {
        let from = self.get(dev, seq)?.ok_or(LedgerError::Missing(seq))?.status;
        let to = rules::withdraw(from).ok_or(LedgerError::Transition {
            seq,
            from,
            to: Status::Received,
        })?;
        self.db.execute(
            "UPDATE entries SET status = ?3, reason = NULL, log_row = NULL, updated_at = ?4
             WHERE device_id = ?1 AND seq = ?2",
            params![dev.to_hex(), to_i64(seq), to.as_str(), now],
        )?;
        Ok(())
    }

    /// Purges final entries older than 30 days and raises each device's watermark in the
    /// same transaction. Returns the number of purged entries.
    pub fn purge(&mut self, now: i64) -> Result<usize> {
        let cutoff = now - rules::PURGE_AFTER_MS;
        let finals: Vec<&str> = [
            Status::Typed,
            Status::Rejected,
            Status::Failed,
            Status::Uncertain,
            Status::Cancelled,
        ]
        .iter()
        .map(|s| s.as_str())
        .collect();
        let in_list = finals
            .iter()
            .map(|s| format!("'{s}'"))
            .collect::<Vec<_>>()
            .join(",");
        let eligible = format!("status IN ({in_list}) AND log_row IS NULL AND updated_at < ?1");
        let tx = self.db.transaction()?;
        let maxes: Vec<(String, i64)> = {
            let mut st = tx.prepare(&format!(
                "SELECT device_id, MAX(seq) FROM entries WHERE {eligible} GROUP BY device_id"
            ))?;
            st.query_map(params![cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (dev, max) in &maxes {
            let current: Option<i64> = tx
                .query_row(
                    "SELECT purged_through FROM watermarks WHERE device_id = ?1",
                    params![dev],
                    |r| r.get(0),
                )
                .optional()?;
            let next = rules::next_watermark(current.map(|c| c as u64), Some(*max as u64))
                .expect("max is set");
            tx.execute(
                "INSERT INTO watermarks (device_id, purged_through) VALUES (?1, ?2)
                 ON CONFLICT(device_id) DO UPDATE SET purged_through = excluded.purged_through",
                params![dev, next as i64],
            )?;
        }
        let n = tx.execute(
            &format!("DELETE FROM entries WHERE {eligible}"),
            params![cutoff],
        )?;
        tx.commit()?;
        Ok(n)
    }

    /// Deletes a revoked device's entries and watermark together.
    pub fn delete_device(&mut self, dev: &DeviceId) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute(
            "DELETE FROM entries WHERE device_id = ?1",
            params![dev.to_hex()],
        )?;
        tx.execute(
            "DELETE FROM watermarks WHERE device_id = ?1",
            params![dev.to_hex()],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Most recent entries with this status, newest first.
    pub fn with_status(&self, status: Status, limit: usize) -> Result<Vec<Row>> {
        let mut st = self.db.prepare(
            "SELECT device_id, seq, status, reason, updated_at FROM entries
             WHERE status = ?1 ORDER BY updated_at DESC LIMIT ?2",
        )?;
        let rows = st
            .query_map(params![status.as_str(), limit as i64], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<String>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(d, seq, s, r, at)| {
                Some(Row {
                    device: DeviceId::from_hex(&d).ok()?,
                    seq: seq as u64,
                    status: Status::parse(&s)?,
                    reason: r.as_deref().and_then(Reason::parse),
                    updated_at: at,
                })
            })
            .collect())
    }

    #[cfg(test)]
    fn set_updated_for_tests(&mut self, dev: &DeviceId, seq: u64, at: i64) {
        self.db
            .execute(
                "UPDATE entries SET updated_at = ?3 WHERE device_id = ?1 AND seq = ?2",
                params![dev.to_hex(), seq as i64, at],
            )
            .unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::ledger::Lookup;

    const DAY: i64 = 24 * 60 * 60 * 1000;

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 16])
    }

    #[test]
    fn insert_twice_is_refused() {
        let mut l = Ledger::in_memory().unwrap();
        l.insert_received(&dev(1), 1, 0).unwrap();
        assert!(matches!(
            l.insert_received(&dev(1), 1, 0),
            Err(LedgerError::Exists(1))
        ));
        // Same seq on another device is independent.
        l.insert_received(&dev(2), 1, 0).unwrap();
    }

    #[test]
    fn transitions_are_enforced() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(1);
        l.insert_received(&d, 1, 0).unwrap();
        l.set_status(&d, 1, Status::Typing, None, 1).unwrap();
        l.set_status(&d, 1, Status::Typed, None, 2).unwrap();
        assert!(matches!(
            l.set_status(&d, 1, Status::Typing, None, 3),
            Err(LedgerError::Transition { .. })
        ));
        assert_eq!(l.get(&d, 1).unwrap().unwrap().status, Status::Typed);
        assert_eq!(
            l.lookup(&d, 1).unwrap(),
            Lookup::Known(Entry {
                status: Status::Typed,
                reason: None
            })
        );
    }

    #[test]
    fn crash_during_typing_becomes_uncertain_after_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.db");
        let d = dev(7);
        {
            let mut l = Ledger::open(&path).unwrap();
            l.insert_received(&d, 1, 0).unwrap();
            l.set_status(&d, 1, Status::Typing, None, 1).unwrap();
            l.insert_received(&d, 2, 0).unwrap();
            // Process dies here: no `typed` is ever written.
        }
        let mut l = Ledger::open(&path).unwrap();
        assert_eq!(l.recover_on_start(10).unwrap(), 2);
        assert_eq!(
            l.get(&d, 1).unwrap().unwrap(),
            Entry {
                status: Status::Uncertain,
                reason: Some(Reason::Crashed)
            }
        );
        assert_eq!(l.get(&d, 2).unwrap().unwrap().status, Status::Deferred);
        // A retransmission of seq 1 is answered, never queued.
        assert!(matches!(l.lookup(&d, 1).unwrap(), Lookup::Known(_)));
    }

    #[test]
    fn only_a_typing_entry_is_withdrawn_and_it_can_be_typed_once_it_is_sent_again() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(5);
        l.insert_received(&d, 1, 0).unwrap();
        assert!(l.withdraw_typing(&d, 1, 1).is_err(), "not being typed");
        l.set_status(&d, 1, Status::Typing, None, 1).unwrap();
        assert!(
            l.set_status(&d, 1, Status::Deferred, None, 2).is_err(),
            "typing is left untyped only by withdrawing"
        );
        l.withdraw_typing(&d, 1, 2).unwrap();
        l.set_status(&d, 1, Status::Deferred, Some(Reason::FocusChanged), 3)
            .unwrap();
        l.set_status(&d, 1, Status::Received, None, 4).unwrap();
        l.set_status(&d, 1, Status::Typing, None, 5).unwrap();
        l.set_status(&d, 1, Status::Typed, None, 6).unwrap();
        assert!(l.withdraw_typing(&d, 1, 7).is_err(), "typed is final");
    }

    #[test]
    fn purge_keeps_watermark_and_never_lowers_it() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(3);
        for seq in 1..=5 {
            l.insert_received(&d, seq, 0).unwrap();
            l.set_status(&d, seq, Status::Typing, None, 0).unwrap();
            l.set_status(&d, seq, Status::Typed, None, 0).unwrap();
        }
        // seq 5 is recent, 1..=4 are old.
        l.set_updated_for_tests(&d, 5, 40 * DAY);
        // A non-final old entry is never purged.
        l.insert_received(&d, 6, 0).unwrap();
        assert_eq!(l.purge(41 * DAY).unwrap(), 4);
        assert_eq!(l.watermark(&d).unwrap(), Some(4));
        assert_eq!(l.lookup(&d, 3).unwrap(), Lookup::Purged);
        assert_eq!(
            l.sync_status(&d, 2).unwrap(),
            Entry {
                status: Status::Uncertain,
                reason: Some(Reason::Purged)
            }
        );
        assert!(matches!(l.lookup(&d, 5).unwrap(), Lookup::Known(_)));
        assert!(matches!(l.lookup(&d, 6).unwrap(), Lookup::Known(_)));
        assert_eq!(l.lookup(&d, 7).unwrap(), Lookup::New);
        // Purging later never lowers the watermark.
        assert_eq!(l.purge(100 * DAY).unwrap(), 1);
        assert_eq!(l.watermark(&d).unwrap(), Some(5));
        assert_eq!(l.purge(200 * DAY).unwrap(), 0);
        assert_eq!(l.watermark(&d).unwrap(), Some(5));
    }

    #[test]
    fn revoking_deletes_rows_and_watermark() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(4);
        l.insert_received(&d, 1, 0).unwrap();
        l.set_status(&d, 1, Status::Cancelled, None, 0).unwrap();
        l.purge(31 * DAY).unwrap();
        assert_eq!(l.watermark(&d).unwrap(), Some(1));
        l.delete_device(&d).unwrap();
        assert_eq!(l.watermark(&d).unwrap(), None);
        assert_eq!(l.get(&d, 1).unwrap(), None);
    }
}

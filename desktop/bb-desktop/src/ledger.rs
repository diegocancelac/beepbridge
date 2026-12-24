//! The PC ledger (SPEC §6.5): every `(device_id, seq)` received, with its status, in SQLite.
//!
//! Writes use `synchronous = FULL`: when [`Ledger::begin_typing`] returns, the entry is on
//! disk, so a crash during injection is found on the next start and reported as
//! `uncertain/crashed` instead of being typed again.
//!
//! It also holds the rows waiting for the CSV scan log (SPEC §10.1), in a table of their own:
//! its ID is the order of typing, and removing a phone does not take them with its entries.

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

/// A row waiting to be written to the scan log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogRow {
    pub id: i64,
    /// The scan, as [`crate::scanlog::Row`] in JSON.
    pub data: String,
    /// `typed` or `uncertain`.
    pub status: String,
    pub typed_at: String,
}

pub struct Ledger {
    db: Connection,
    /// Whether the scan log is on. While it is off no row data is stored.
    logging: bool,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS entries (
    device_id   TEXT    NOT NULL,
    seq         INTEGER NOT NULL,
    status      TEXT    NOT NULL,
    reason      TEXT,
    received_at INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL,
    -- Never written: pending scan log rows are in `log_rows`. Kept so that a build from
    -- before that table still opens this database.
    log_row     TEXT,
    PRIMARY KEY (device_id, seq)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS entries_status ON entries(status, updated_at);
CREATE TABLE IF NOT EXISTS watermarks (
    device_id      TEXT    PRIMARY KEY,
    purged_through INTEGER NOT NULL
) WITHOUT ROWID;
-- Rows waiting for the CSV scan log. `status` is NULL while the scan is being typed.
CREATE TABLE IF NOT EXISTS log_rows (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    device_id TEXT    NOT NULL,
    seq       INTEGER NOT NULL,
    data      TEXT    NOT NULL,
    status    TEXT,
    typed_at  TEXT    NOT NULL
);
CREATE INDEX IF NOT EXISTS log_rows_scan ON log_rows(device_id, seq);
-- The formula guard each log file was started with: one file never mixes both styles.
CREATE TABLE IF NOT EXISTS log_files (
    path  TEXT    PRIMARY KEY,
    guard INTEGER NOT NULL
) WITHOUT ROWID;
";

fn reason_str(r: Option<Reason>) -> Option<&'static str> {
    r.map(Reason::as_str)
}

fn to_i64(seq: u64) -> i64 {
    // Protocol validation caps seq at 2^53 - 1.
    i64::try_from(seq).unwrap_or(i64::MAX)
}

fn status_in(db: &Connection, dev: &DeviceId, seq: u64) -> Result<Status> {
    let status: String = db
        .query_row(
            "SELECT status FROM entries WHERE device_id = ?1 AND seq = ?2",
            params![dev.to_hex(), to_i64(seq)],
            |r| r.get(0),
        )
        .optional()?
        .ok_or(LedgerError::Missing(seq))?;
    Ok(Status::parse(&status).unwrap_or(Status::Uncertain))
}

fn transition(
    db: &Connection,
    dev: &DeviceId,
    seq: u64,
    to: Status,
    reason: Option<Reason>,
    now: i64,
) -> Result<()> {
    let from = status_in(db, dev, seq)?;
    if !rules::can_transition(from, to) {
        return Err(LedgerError::Transition { seq, from, to });
    }
    db.execute(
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
    Ok(())
}

/// Keeps the row for the scan log if keys may have reached the PC, else drops it.
fn settle_row(db: &Connection, id: i64, to: Status, typed_at: &str) -> Result<()> {
    if matches!(to, Status::Typed | Status::Uncertain) {
        db.execute(
            "UPDATE log_rows SET status = ?2, typed_at = ?3 WHERE id = ?1",
            params![id, to.as_str(), typed_at],
        )?;
    } else {
        db.execute("DELETE FROM log_rows WHERE id = ?1", params![id])?;
    }
    Ok(())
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
        db.pragma_update(None, "user_version", 2)?;
        Ok(Self { db, logging: true })
    }

    /// Applies the start-up rules to entries left by a previous run. Returns how many changed.
    pub fn recover_on_start(&mut self, now: i64) -> Result<usize> {
        let tx = self.db.transaction()?;
        // A scan left in `typing` may have been typed: its row says so.
        tx.execute(
            "UPDATE log_rows SET status = ?1 WHERE status IS NULL",
            params![Status::Uncertain.as_str()],
        )?;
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
        transition(&tx, dev, seq, to, reason, now)?;
        tx.commit()?;
        Ok(())
    }

    /// Writes `typing`, and with it the row the scan log will get if the log is on, in one
    /// transaction. Returns the ID of that row. Durable when it returns.
    pub fn begin_typing(
        &mut self,
        dev: &DeviceId,
        seq: u64,
        row: Option<&str>,
        typed_at: &str,
        now: i64,
    ) -> Result<Option<i64>> {
        let row = row.filter(|_| self.logging);
        let tx = self.db.transaction()?;
        transition(&tx, dev, seq, Status::Typing, None, now)?;
        let id = match row {
            Some(data) => {
                tx.execute(
                    "INSERT INTO log_rows (device_id, seq, data, typed_at)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![dev.to_hex(), to_i64(seq), data, typed_at],
                )?;
                Some(tx.last_insert_rowid())
            }
            None => None,
        };
        tx.commit()?;
        Ok(id)
    }

    /// Records how typing ended, and keeps the row for the scan log if keys may have reached
    /// the PC (`typed`, `uncertain`). The row is settled even if the entry is gone (the phone
    /// was removed or paired again meanwhile): what was typed is still logged.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_typing(
        &mut self,
        dev: &DeviceId,
        seq: u64,
        row: Option<i64>,
        to: Status,
        reason: Option<Reason>,
        typed_at: &str,
        now: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        if let Some(id) = row {
            settle_row(&tx, id, to, typed_at)?;
        }
        let entry = transition(&tx, dev, seq, to, reason, now);
        tx.commit()?;
        entry
    }

    /// [`Ledger::finish_typing`] for a scan whose entry is not its own any more: only the row
    /// of the scan log is settled.
    pub fn finish_log_row(&mut self, row: Option<i64>, to: Status, typed_at: &str) -> Result<()> {
        match row {
            Some(id) => settle_row(&self.db, id, to, typed_at),
            None => Ok(()),
        }
    }

    /// Takes back a `typing` entry of which no key was sent (see [`rules::withdraw`]), with
    /// its row for the scan log. Durable when it returns.
    pub fn withdraw_typing(
        &mut self,
        dev: &DeviceId,
        seq: u64,
        row: Option<i64>,
        now: i64,
    ) -> Result<()> {
        let tx = self.db.transaction()?;
        if let Some(id) = row {
            tx.execute("DELETE FROM log_rows WHERE id = ?1", params![id])?;
        }
        let from = status_in(&tx, dev, seq);
        let entry = from.and_then(|from| {
            let to = rules::withdraw(from).ok_or(LedgerError::Transition {
                seq,
                from,
                to: Status::Received,
            })?;
            tx.execute(
                "UPDATE entries SET status = ?3, reason = NULL, updated_at = ?4
                 WHERE device_id = ?1 AND seq = ?2",
                params![dev.to_hex(), to_i64(seq), to.as_str(), now],
            )?;
            Ok(())
        });
        tx.commit()?;
        entry
    }

    // Scan log ----------------------------------------------------------------------------

    /// Switches the scan log on or off. Off deletes the pending rows: no row data is kept.
    pub fn set_logging(&mut self, on: bool) -> Result<()> {
        self.logging = on;
        if !on {
            self.db.execute("DELETE FROM log_rows", [])?;
        }
        Ok(())
    }

    /// The oldest row ready to be written: rows are written in the order they were typed.
    pub fn next_log_row(&self) -> Result<Option<LogRow>> {
        Ok(self
            .db
            .query_row(
                "SELECT id, data, status, typed_at FROM log_rows
                 WHERE status IS NOT NULL ORDER BY id LIMIT 1",
                [],
                |r| {
                    Ok(LogRow {
                        id: r.get(0)?,
                        data: r.get(1)?,
                        status: r.get(2)?,
                        typed_at: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn delete_log_row(&mut self, id: i64) -> Result<()> {
        self.db
            .execute("DELETE FROM log_rows WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Rows typed and not written yet.
    pub fn pending_log_rows(&self) -> Result<usize> {
        let n: i64 = self.db.query_row(
            "SELECT COUNT(*) FROM log_rows WHERE status IS NOT NULL",
            [],
            |r| r.get(0),
        )?;
        Ok(usize::try_from(n).unwrap_or(0))
    }

    /// The highest row ID there is, 0 without rows.
    pub fn last_log_row(&self) -> Result<i64> {
        Ok(self
            .db
            .query_row("SELECT COALESCE(MAX(id), 0) FROM log_rows", [], |r| {
                r.get(0)
            })?)
    }

    /// The formula guard the log file at `path` was started with, if this PC started it.
    pub fn log_file_guard(&self, path: &str) -> Result<Option<bool>> {
        Ok(self
            .db
            .query_row(
                "SELECT guard FROM log_files WHERE path = ?1",
                params![path],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_log_file_guard(&mut self, path: &str, guard: bool) -> Result<()> {
        self.db.execute(
            "INSERT INTO log_files (path, guard) VALUES (?1, ?2)
             ON CONFLICT(path) DO UPDATE SET guard = excluded.guard",
            params![path, guard],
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
        // An entry with a row still to be written stays.
        let eligible = format!(
            "status IN ({in_list}) AND updated_at < ?1 AND NOT EXISTS
             (SELECT 1 FROM log_rows r
              WHERE r.device_id = entries.device_id AND r.seq = entries.seq)"
        );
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

    /// Deletes a revoked device's entries and watermark together. Its rows for the scan log
    /// stay: those scans were typed.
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
        assert!(
            l.withdraw_typing(&d, 1, None, 1).is_err(),
            "not being typed"
        );
        l.set_status(&d, 1, Status::Typing, None, 1).unwrap();
        assert!(
            l.set_status(&d, 1, Status::Deferred, None, 2).is_err(),
            "typing is left untyped only by withdrawing"
        );
        l.withdraw_typing(&d, 1, None, 2).unwrap();
        l.set_status(&d, 1, Status::Deferred, Some(Reason::FocusChanged), 3)
            .unwrap();
        l.set_status(&d, 1, Status::Received, None, 4).unwrap();
        l.set_status(&d, 1, Status::Typing, None, 5).unwrap();
        l.set_status(&d, 1, Status::Typed, None, 6).unwrap();
        assert!(l.withdraw_typing(&d, 1, None, 7).is_err(), "typed is final");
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

    /// Types `seq` to the end `to`, with a row for the log.
    fn typed(l: &mut Ledger, d: &DeviceId, seq: u64, to: Status) {
        l.insert_received(d, seq, 0).unwrap();
        let data = format!("row {seq}");
        let row = l.begin_typing(d, seq, Some(&data), "start", 1).unwrap();
        l.finish_typing(d, seq, row, to, None, "end", 2).unwrap();
    }

    fn pending(l: &mut Ledger) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        while let Some(r) = l.next_log_row().unwrap() {
            l.delete_log_row(r.id).unwrap();
            out.push((r.data, r.status, r.typed_at));
        }
        out
    }

    fn row(data: &str, status: &str, at: &str) -> (String, String, String) {
        (data.into(), status.into(), at.into())
    }

    #[test]
    fn rows_are_kept_for_what_may_have_been_typed_in_the_order_of_typing() {
        let mut l = Ledger::in_memory().unwrap();
        // Another phone, a lower seq: the order is that of typing.
        typed(&mut l, &dev(9), 7, Status::Typed);
        typed(&mut l, &dev(1), 1, Status::Failed);
        typed(&mut l, &dev(1), 2, Status::Uncertain);
        l.insert_received(&dev(1), 3, 0).unwrap();
        let id = l.begin_typing(&dev(1), 3, Some("row 3"), "t", 1).unwrap();
        assert_eq!(l.pending_log_rows().unwrap(), 2, "3 is still being typed");
        l.withdraw_typing(&dev(1), 3, id, 2).unwrap();
        assert_eq!(
            pending(&mut l),
            vec![
                row("row 7", "typed", "end"),
                row("row 2", "uncertain", "end")
            ]
        );
    }

    #[test]
    fn removing_a_phone_keeps_its_rows_and_settles_the_one_being_typed() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(1);
        typed(&mut l, &d, 1, Status::Typed);
        l.insert_received(&d, 2, 0).unwrap();
        let id = l.begin_typing(&d, 2, Some("row 2"), "t", 1).unwrap();
        l.delete_device(&d).unwrap();
        assert!(matches!(
            l.finish_typing(&d, 2, id, Status::Typed, None, "end", 2),
            Err(LedgerError::Missing(2))
        ));
        assert_eq!(
            pending(&mut l),
            vec![row("row 1", "typed", "end"), row("row 2", "typed", "end")]
        );
    }

    #[test]
    fn a_row_left_while_typing_becomes_uncertain_with_the_time_it_started() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.db");
        {
            let mut l = Ledger::open(&path).unwrap();
            l.insert_received(&dev(1), 1, 0).unwrap();
            l.begin_typing(&dev(1), 1, Some("row 1"), "start", 1)
                .unwrap();
        }
        let mut l = Ledger::open(&path).unwrap();
        assert_eq!(l.next_log_row().unwrap(), None);
        l.recover_on_start(10).unwrap();
        assert_eq!(pending(&mut l), vec![row("row 1", "uncertain", "start")]);
    }

    #[test]
    fn with_the_log_off_no_row_is_stored_and_the_pending_ones_go() {
        let mut l = Ledger::in_memory().unwrap();
        typed(&mut l, &dev(1), 1, Status::Typed);
        l.set_logging(false).unwrap();
        assert_eq!(l.pending_log_rows().unwrap(), 0);
        typed(&mut l, &dev(1), 2, Status::Typed);
        assert_eq!(l.last_log_row().unwrap(), 0);
        l.set_logging(true).unwrap();
        typed(&mut l, &dev(1), 3, Status::Typed);
        assert_eq!(pending(&mut l), vec![row("row 3", "typed", "end")]);
    }

    #[test]
    fn an_entry_with_a_pending_row_is_not_purged() {
        let mut l = Ledger::in_memory().unwrap();
        let d = dev(1);
        typed(&mut l, &d, 1, Status::Typed);
        assert_eq!(l.purge(40 * DAY).unwrap(), 0);
        assert_eq!(l.watermark(&d).unwrap(), None);
        pending(&mut l);
        assert_eq!(l.purge(40 * DAY).unwrap(), 1);
        assert_eq!(l.watermark(&d).unwrap(), Some(1));
    }

    #[test]
    fn a_ledger_of_the_previous_schema_is_upgraded_and_keeps_its_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ledger.db");
        let d = dev(2);
        {
            // The schema of version 1, as the builds before the scan log wrote it.
            let db = Connection::open(&path).unwrap();
            db.execute_batch(
                "CREATE TABLE entries (
                     device_id TEXT NOT NULL, seq INTEGER NOT NULL, status TEXT NOT NULL,
                     reason TEXT, received_at INTEGER NOT NULL, updated_at INTEGER NOT NULL,
                     log_row TEXT, PRIMARY KEY (device_id, seq)) WITHOUT ROWID;
                 CREATE INDEX entries_status ON entries(status, updated_at);
                 CREATE TABLE watermarks (
                     device_id TEXT PRIMARY KEY, purged_through INTEGER NOT NULL) WITHOUT ROWID;
                 PRAGMA user_version = 1;",
            )
            .unwrap();
            db.execute(
                "INSERT INTO entries (device_id, seq, status, received_at, updated_at)
                 VALUES (?1, 5, 'typing', 0, 0)",
                params![d.to_hex()],
            )
            .unwrap();
            db.execute("INSERT INTO watermarks VALUES (?1, 4)", params![d.to_hex()])
                .unwrap();
        }
        let mut l = Ledger::open(&path).unwrap();
        let version: i64 =
            l.db.query_row("PRAGMA user_version", [], |r| r.get(0))
                .unwrap();
        assert_eq!(version, 2);
        assert_eq!(l.watermark(&d).unwrap(), Some(4));
        l.recover_on_start(10).unwrap();
        assert_eq!(l.get(&d, 5).unwrap().unwrap().status, Status::Uncertain);
        typed(&mut l, &d, 6, Status::Typed);
        assert_eq!(pending(&mut l), vec![row("row 6", "typed", "end")]);
    }
}

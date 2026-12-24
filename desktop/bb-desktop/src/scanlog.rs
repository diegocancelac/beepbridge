//! The CSV scan log (SPEC §10.1): one file per day and profile, written from the rows the
//! ledger holds.
//!
//! Everything that touches the log folder runs on a thread of its own, which takes the ledger
//! lock only to read or remove a row, never around a file. Documents may be in OneDrive or on
//! a network drive that does not answer: typing and the answers to the phones must not wait.
//!
//! Errors and diagnostic logs never carry what is in a row.

use std::collections::BTreeSet;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;

use crate::csv::{self, BOM};
use crate::ledger::{Ledger, LogRow};

/// How often a log that cannot be written is tried again.
pub const RETRY: Duration = Duration::from_secs(5);
/// A write that has not come back after this long is reported as a failure.
pub const STALL: Duration = Duration::from_secs(10);
/// How long closing the app waits for the last rows to be written.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// Further files of one day and profile that are tried before giving up.
const MAX_NEW_FILES: u32 = 100;
/// A file numbered higher is not one of the log's: it is somebody's name, and counting on
/// from it could overflow.
const MAX_FILE_NUMBER: u32 = 1_000_000;
/// Asking for files by path stops after this many numbers in a row without one, so that a
/// file or two deleted by the user do not hide the ones after them.
const MISSING_IN_A_ROW: u32 = 3;
const PROBE: &str = ".beepbridge-write-test";

/// The columns before those of the profile's fields.
const COLUMNS: [&str; 9] = [
    "typed_at",
    "scanned_at",
    "status",
    "phone",
    "device_id",
    "seq",
    "code",
    "format",
    "profile",
];

/// Runs before each write to the folder. Tests use it to stand for a drive that hangs.
pub type IoHook = Arc<dyn Fn() + Send + Sync>;

/// One typed scan, as it waits in the ledger.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Row {
    pub scanned_at: String,
    pub phone: String,
    pub device_id: String,
    pub seq: u64,
    pub code: String,
    pub format: String,
    /// Name of the profile it was typed with.
    pub profile: String,
    /// `(label, value)` of every field of the profile, in its order.
    pub fields: Vec<(String, String)>,
}

/// Says which scan it is, never what was scanned.
impl fmt::Debug for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Row({} #{})", self.device_id, self.seq)
    }
}

impl Row {
    fn header(&self) -> Vec<&str> {
        COLUMNS
            .into_iter()
            .chain(self.fields.iter().map(|(label, _)| label.as_str()))
            .collect()
    }

    fn values<'a>(&'a self, status: &'a str, typed_at: &'a str, seq: &'a str) -> Vec<&'a str> {
        [
            typed_at,
            self.scanned_at.as_str(),
            status,
            self.phone.as_str(),
            self.device_id.as_str(),
            seq,
            self.code.as_str(),
            self.format.as_str(),
            self.profile.as_str(),
        ]
        .into_iter()
        .chain(self.fields.iter().map(|(_, value)| value.as_str()))
        .collect()
    }
}

/// Where and how the log is written, from the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub enabled: bool,
    pub dir: PathBuf,
    /// The default folder is created when missing. A folder the user chose must exist: it may
    /// be a drive that is not plugged in, and creating the path would write somewhere else.
    pub create_dir: bool,
    pub separator: char,
    pub guard: bool,
}

/// Why the log cannot be written, for the warnings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogError {
    /// `folder_missing`, `no_permission`, `disk_full`, `not_responding` or `io`; the window
    /// translates it.
    pub kind: &'static str,
    /// What the system said; empty when there is nothing to add.
    pub detail: String,
}

impl LogError {
    pub fn not_responding() -> Self {
        Self {
            kind: "not_responding",
            detail: String::new(),
        }
    }
}

impl From<io::Error> for LogError {
    fn from(e: io::Error) -> Self {
        use io::ErrorKind::*;
        let kind = match e.kind() {
            NotFound | NotADirectory => "folder_missing",
            PermissionDenied | ReadOnlyFilesystem => "no_permission",
            StorageFull | QuotaExceeded => "disk_full",
            _ => "io",
        };
        Self {
            kind,
            detail: e.to_string(),
        }
    }
}

/// What the writer found after trying.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogReport {
    /// Which writer says it: see [`LogWriter::is_current`].
    pub generation: u64,
    pub error: Option<LogError>,
    /// Rows written this time.
    pub written: usize,
}

enum Msg {
    Wake,
    Configure(Target),
    Stop,
}

#[derive(Clone)]
pub(crate) struct Params {
    pub ledger: Arc<Mutex<Ledger>>,
    pub events: UnboundedSender<LogReport>,
    pub retry: Duration,
    pub hook: Option<IoHook>,
}

struct Worker {
    tx: mpsc::Sender<Msg>,
    done: mpsc::Receiver<()>,
    /// Since when the writer has been inside the folder.
    busy: Arc<Mutex<Option<Instant>>>,
    /// Another writer replaced this one: it must leave the ledger alone.
    abandoned: Arc<AtomicBool>,
}

/// The handle the core holds. Nothing here waits for the folder.
pub(crate) struct LogWriter {
    params: Params,
    worker: Worker,
    generation: u64,
    target: Target,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn spawn(params: Params, generation: u64, target: Target) -> Worker {
    let (tx, rx) = mpsc::channel();
    let (done_tx, done) = mpsc::channel();
    let busy = Arc::new(Mutex::new(None));
    let abandoned = Arc::new(AtomicBool::new(false));
    // Every row there is now may have been written by a run that ended before it could say
    // so. Only those are looked up in the files; a new row is always appended.
    let recovered_up_to = lock(&params.ledger).last_log_row().unwrap_or(0);
    let mut writer = Writer {
        params,
        generation,
        target,
        recovered_up_to,
        busy: busy.clone(),
        abandoned: abandoned.clone(),
        failing: false,
        probe: true,
        stop: false,
        written_not_removed: None,
        maybe_written: None,
    };
    let started = thread::Builder::new()
        .name("bb-scanlog".into())
        .spawn(move || {
            writer.run(&rx);
            let _ = done_tx.send(());
        });
    if let Err(e) = started {
        tracing::error!("cannot start the scan log thread: {e}");
    }
    Worker {
        tx,
        done,
        busy,
        abandoned,
    }
}

impl LogWriter {
    pub fn start(params: Params, target: Target) -> Self {
        let worker = spawn(params.clone(), 0, target.clone());
        Self {
            params,
            worker,
            generation: 0,
            target,
        }
    }

    /// There is a new row, or the user asked to try again.
    pub fn wake(&self) {
        let _ = self.worker.tx.send(Msg::Wake);
    }

    /// Whether the writer has been stuck in the folder for longer than `after`.
    pub fn stalled(&self, after: Duration) -> bool {
        lock(&self.worker.busy).is_some_and(|since| since.elapsed() >= after)
    }

    pub fn is_current(&self, generation: u64) -> bool {
        generation == self.generation
    }

    /// New settings. A writer stuck in another folder is left behind, so that choosing a
    /// folder that works does not wait for the one that does not answer.
    pub fn configure(&mut self, target: Target, stall: Duration) {
        if target == self.target {
            self.wake();
            return;
        }
        let moved = target.dir != self.target.dir;
        self.target = target.clone();
        if moved && self.stalled(stall) {
            self.worker.abandoned.store(true, Ordering::SeqCst);
            let _ = self.worker.tx.send(Msg::Stop);
            self.generation += 1;
            self.worker = spawn(self.params.clone(), self.generation, target);
        } else {
            let _ = self.worker.tx.send(Msg::Configure(target));
        }
    }

    /// Tries once more and ends the thread. A folder that does not answer is not waited for:
    /// the rows are in the ledger and are written at the next start.
    pub fn stop(&mut self) {
        let _ = self.worker.tx.send(Msg::Stop);
        if !self.stalled(Duration::ZERO) {
            let _ = self.worker.done.recv_timeout(STOP_WAIT);
        }
    }
}

struct Writer {
    params: Params,
    generation: u64,
    target: Target,
    recovered_up_to: i64,
    busy: Arc<Mutex<Option<Instant>>>,
    abandoned: Arc<AtomicBool>,
    failing: bool,
    /// Check that the folder can be written even without a row (first run, new settings).
    probe: bool,
    /// Told to end: the rows that wait are tried once more first.
    stop: bool,
    /// A row that is in a file but could not be removed from the ledger.
    written_not_removed: Option<i64>,
    /// A row whose failed write could not be taken back.
    maybe_written: Option<i64>,
}

impl Writer {
    fn take(&mut self, msg: Msg) {
        match msg {
            Msg::Wake => {}
            Msg::Configure(target) => {
                self.target = target;
                self.probe = true;
            }
            Msg::Stop => self.stop = true,
        }
    }

    fn run(&mut self, rx: &mpsc::Receiver<Msg>) {
        loop {
            self.flush(rx);
            if self.stop || self.abandoned.load(Ordering::SeqCst) {
                return;
            }
            let msg = if self.failing {
                match rx.recv_timeout(self.params.retry) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match rx.recv() {
                    Ok(m) => Some(m),
                    Err(_) => return,
                }
            };
            // Everything that waited is one try.
            for m in msg.into_iter().chain(rx.try_iter()) {
                self.take(m);
            }
        }
    }

    /// Writes the rows that wait, oldest first, stopping at the first that cannot be written.
    /// What arrives meanwhile is taken in before the next row.
    fn flush(&mut self, rx: &mpsc::Receiver<Msg>) {
        let mut written = 0;
        let mut error = None;
        loop {
            let row = lock(&self.params.ledger).next_log_row();
            // Read after the row: a change made before the row was there has arrived by now.
            while let Ok(msg) = rx.try_recv() {
                self.take(msg);
            }
            if !self.target.enabled {
                break;
            }
            let row = match row {
                Ok(Some(row)) => row,
                Ok(None) => break,
                Err(e) => {
                    error = Some(LogError {
                        kind: "io",
                        detail: e.to_string(),
                    });
                    break;
                }
            };
            if self.written_not_removed != Some(row.id) {
                match self.guarded_io(|w| w.write_row(&row)) {
                    None => return,
                    Some(Err(e)) => {
                        error = Some(LogError::from(e));
                        break;
                    }
                    Some(Ok(())) => {
                        written += 1;
                        self.probe = false;
                    }
                }
            }
            if let Err(e) = lock(&self.params.ledger).delete_log_row(row.id) {
                self.written_not_removed = Some(row.id);
                error = Some(LogError {
                    kind: "io",
                    detail: e.to_string(),
                });
                break;
            }
            self.written_not_removed = None;
        }
        // Without a row to try, only a test file says whether the folder works. `probe` is
        // still set if the settings changed after the last row was written.
        if self.target.enabled && error.is_none() && (self.probe || (self.failing && written == 0))
        {
            match self.guarded_io(|w| probe(&w.target)) {
                None => return,
                Some(Err(e)) => error = Some(LogError::from(e)),
                Some(Ok(())) => self.probe = false,
            }
        }
        if self.failing != error.is_some() {
            match &error {
                Some(e) => tracing::warn!("cannot write the scan log: {} {}", e.kind, e.detail),
                None => tracing::info!("the scan log is written again"),
            }
        }
        self.failing = error.is_some();
        let _ = self.params.events.send(LogReport {
            generation: self.generation,
            error,
            written,
        });
    }

    /// Runs `f`, marked as being in the folder. `None` if this writer was replaced meanwhile.
    fn guarded_io<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> Option<T> {
        *lock(&self.busy) = Some(Instant::now());
        if let Some(hook) = &self.params.hook {
            hook();
        }
        if self.abandoned.load(Ordering::SeqCst) {
            return None;
        }
        let out = f(self);
        *lock(&self.busy) = None;
        (!self.abandoned.load(Ordering::SeqCst)).then_some(out)
    }

    fn write_row(&mut self, row: &LogRow) -> io::Result<()> {
        let scan: Row = match serde_json::from_str(&row.data) {
            Ok(scan) => scan,
            Err(_) => {
                // Only a damaged database gets here. It would hold back every later row.
                tracing::error!("scan log row {} cannot be read and is dropped", row.id);
                return Ok(());
            }
        };
        let recovered = row.id <= self.recovered_up_to || self.maybe_written == Some(row.id);
        let result = append(&self.params.ledger, &self.target, &scan, row, recovered);
        match result {
            Ok(()) => {
                self.maybe_written = None;
                Ok(())
            }
            Err(Failure { error, left_behind }) => {
                if left_behind {
                    self.maybe_written = Some(row.id);
                }
                Err(error)
            }
        }
    }
}

struct Failure {
    error: io::Error,
    /// Part of the write may have stayed in a file.
    left_behind: bool,
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Self {
            error,
            left_behind: false,
        }
    }
}

fn open_folder(target: &Target) -> io::Result<()> {
    if target.create_dir {
        // A file where the folder should be is a missing folder, not a full one.
        return fs::create_dir_all(&target.dir).map_err(|e| match e.kind() {
            io::ErrorKind::AlreadyExists => io::ErrorKind::NotADirectory.into(),
            _ => e,
        });
    }
    if fs::metadata(&target.dir)?.is_dir() {
        Ok(())
    } else {
        Err(io::ErrorKind::NotADirectory.into())
    }
}

fn probe(target: &Target) -> io::Result<()> {
    open_folder(target)?;
    let path = target.dir.join(PROBE);
    let written = File::create(&path).and_then(|mut f| f.write_all(b"ok"));
    let _ = fs::remove_file(&path);
    written
}

/// The number of `name` among the files of `stem`: 1 for `stem.csv`, n for `stem_n.csv`.
fn file_number(name: &str, stem: &str) -> Option<u32> {
    let rest = name.strip_prefix(stem)?.strip_suffix(".csv")?;
    if rest.is_empty() {
        return Some(1);
    }
    let digits = rest.strip_prefix('_')?;
    if digits.starts_with('0') || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits
        .parse()
        .ok()
        .filter(|n| (2..=MAX_FILE_NUMBER).contains(n))
}

fn file_name(stem: &str, n: u32) -> String {
    if n == 1 {
        format!("{stem}.csv")
    } else {
        format!("{stem}_{n}.csv")
    }
}

/// The numbers of the files of `stem`, highest first. `listed` are the names in the folder;
/// `exists` asks for one name by its path.
///
/// The listing is not enough: some file systems list names decomposed (NFD), which do not
/// match a stem with an accent, and every row would start a file of its own.
fn file_numbers(
    stem: &str,
    listed: impl IntoIterator<Item = String>,
    exists: impl Fn(&str) -> bool,
) -> Vec<u32> {
    let mut numbers: BTreeSet<u32> = listed
        .into_iter()
        .filter_map(|name| file_number(&name, stem))
        .collect();
    let mut missing = 0;
    let mut n = 1;
    while missing < MISSING_IN_A_ROW {
        if numbers.contains(&n) || exists(&file_name(stem, n)) {
            numbers.insert(n);
            missing = 0;
        } else {
            missing += 1;
        }
        n += 1;
    }
    numbers.into_iter().rev().collect()
}

/// Appends one row to the file of its day and profile.
///
/// The file is the highest numbered one with the same header and formula guard that can be
/// written; otherwise a new one is started. So a file locked by another program (Excel), a
/// changed field list and a changed setting all lead to the next number.
fn append(
    ledger: &Mutex<Ledger>,
    target: &Target,
    scan: &Row,
    row: &LogRow,
    recovered: bool,
) -> Result<(), Failure> {
    open_folder(target)?;
    let day = row.typed_at.get(..10).unwrap_or("0000-00-00");
    let stem = format!("{day}_{}", csv::slug(&scan.profile));
    let mut listed = Vec::new();
    for entry in fs::read_dir(&target.dir)? {
        listed.extend(entry?.file_name().into_string().ok());
    }
    let numbers = file_numbers(&stem, listed, |name| {
        target.dir.join(name).try_exists().unwrap_or(false)
    });

    let seq = scan.seq.to_string();
    let values = scan.values(&row.status, &row.typed_at, &seq);
    let header = scan.header();

    if recovered {
        for &n in &numbers {
            let path = target.dir.join(file_name(&stem, n));
            if fs::metadata(&path)?.is_file() && already_written(&path, scan, row, target)? {
                return Ok(());
            }
        }
    }

    let mut head = BOM.to_vec();
    head.extend_from_slice(csv::record(&header, target.separator, target.guard).as_bytes());
    let line = csv::record(&values, target.separator, target.guard);

    for &n in &numbers {
        let path = target.dir.join(file_name(&stem, n));
        // A file that cannot be read or opened is somebody else's for now: try the next.
        if !fs::metadata(&path).is_ok_and(|m| m.is_file()) {
            continue;
        }
        let Ok(start) = read_start(&path, head.len()) else {
            continue;
        };
        let key = path.to_string_lossy();
        let empty = start.is_empty();
        if !empty
            && (start != head
                || lock(ledger).log_file_guard(&key).ok().flatten() != Some(target.guard))
        {
            continue;
        }
        let Ok(mut file) = OpenOptions::new().read(true).append(true).open(&path) else {
            continue;
        };
        if empty {
            remember(ledger, &key, target.guard)?;
        }
        return write_at_end(&path, &mut file, &head, line.as_bytes());
    }

    let mut n = numbers.first().map_or(1, |n| n + 1);
    let last = n + MAX_NEW_FILES;
    loop {
        let path = target.dir.join(file_name(&stem, n));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                let mut all = head.clone();
                all.extend_from_slice(line.as_bytes());
                let written = remember(ledger, &path.to_string_lossy(), target.guard)
                    .and_then(|()| file.write_all(&all))
                    .and_then(|()| sync(&file));
                if let Err(error) = written {
                    drop(file);
                    // Nothing of ours stays, or each retry would start one more file.
                    let left_behind = fs::remove_file(&path).is_err();
                    return Err(Failure { error, left_behind });
                }
                sync_folder(&target.dir);
                return Ok(());
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < last => n += 1,
            Err(e) => return Err(e.into()),
        }
    }
}

fn remember(ledger: &Mutex<Ledger>, path: &str, guard: bool) -> io::Result<()> {
    lock(ledger)
        .set_log_file_guard(path, guard)
        .map_err(io::Error::other)
}

/// The first `len` bytes of a file, fewer if it is shorter.
fn read_start(path: &Path, len: usize) -> io::Result<Vec<u8>> {
    let mut start = Vec::with_capacity(len);
    File::open(path)?.take(len as u64).read_to_end(&mut start)?;
    Ok(start)
}

/// Appends `line` (after `head` if the file is empty) and syncs. A failed write is cut off
/// again, so that no half row stays.
fn write_at_end(path: &Path, file: &mut File, head: &[u8], line: &[u8]) -> Result<(), Failure> {
    let before = file.metadata()?.len();
    let mut data = Vec::with_capacity(line.len() + 2);
    if before == 0 {
        data.extend_from_slice(head);
    } else {
        // Someone's edit may have taken the last line break.
        let mut last = [0u8];
        file.seek(SeekFrom::End(-1))?;
        file.read_exact(&mut last)?;
        if last != *b"\n" {
            data.extend_from_slice(b"\r\n");
        }
    }
    data.extend_from_slice(line);
    file.write_all(&data)
        .and_then(|()| sync(file))
        .map_err(|error| Failure {
            error,
            left_behind: cut(path, before).is_err(),
        })
}

fn cut(path: &Path, len: u64) -> io::Result<()> {
    let file = OpenOptions::new().write(true).open(path)?;
    file.set_len(len)?;
    sync(&file)
}

/// `fsync`, where the file system has one: some network shares answer that they do not.
fn sync(file: &File) -> io::Result<()> {
    match file.sync_all() {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(())
        }
        other => other,
    }
}

fn sync_folder(dir: &Path) {
    #[cfg(unix)]
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

/// Whether the file at `path` has the row of this scan, after a run that ended before it
/// could say so. A row cut short by that end is taken off the file first.
///
/// A scan is told by its phone, `seq` and typing time: `seq` alone starts again when a phone
/// forgets the PC and pairs once more.
fn already_written(path: &Path, scan: &Row, row: &LogRow, target: &Target) -> io::Result<bool> {
    let mut bytes = fs::read(path)?;
    let first = COLUMNS[0].len();
    let separator = bytes
        .strip_prefix(BOM)
        .and_then(|rest| rest.get(first))
        .map(|&b| b as char)
        .filter(|c| matches!(c, ',' | ';'))
        .unwrap_or(target.separator);

    let seq = scan.seq.to_string();
    let values = scan.values(&row.status, &row.typed_at, &seq);
    for guard in [true, false] {
        let mut head = BOM.to_vec();
        head.extend_from_slice(csv::record(&scan.header(), separator, guard).as_bytes());
        let line = csv::record(&values, separator, guard).into_bytes();
        if let Some(len) = partial(&bytes, &head, &line) {
            // Best effort: a file that is locked keeps its half line.
            if cut(path, len as u64).is_ok() {
                bytes.truncate(len);
            }
            break;
        }
    }

    let text = String::from_utf8_lossy(bytes.strip_prefix(BOM).unwrap_or(&bytes));
    Ok(csv::records(&text, separator).iter().any(|r| {
        r.first() == Some(&row.typed_at)
            && r.get(4) == Some(&scan.device_id)
            && r.get(5) == Some(&seq)
    }))
}

/// Where to cut `bytes` if they end with only the start of `line`, or are only the start of
/// the header of a new file.
fn partial(bytes: &[u8], head: &[u8], line: &[u8]) -> Option<usize> {
    if !bytes.is_empty() && bytes.len() < head.len() && head.starts_with(bytes) {
        return Some(0);
    }
    (bytes.len().saturating_sub(line.len() - 1)..bytes.len())
        .find(|&at| at > 0 && bytes[at - 1] == b'\n' && line.starts_with(&bytes[at..]))
}

#[cfg(test)]
mod tests {
    use bb_core::ident::DeviceId;
    use bb_core::msg::Status;

    use super::*;

    #[test]
    fn files_of_a_stem_are_numbered() {
        let stem = "2026-12-22_stock";
        assert_eq!(file_number("2026-12-22_stock.csv", stem), Some(1));
        assert_eq!(file_number("2026-12-22_stock_2.csv", stem), Some(2));
        assert_eq!(file_number("2026-12-22_stock_13.csv", stem), Some(13));
        for other in [
            "2026-12-22_stock_1.csv",
            "2026-12-22_stock_02.csv",
            "2026-12-22_stock-b.csv",
            "2026-12-22_stock_b.csv",
            "2026-12-22_stock_2.csv.bak",
            "2026-12-21_stock.csv",
        ] {
            assert_eq!(file_number(other, stem), None, "{other}");
        }
        assert_eq!(file_name(stem, 1), "2026-12-22_stock.csv");
        assert_eq!(file_name(stem, 3), "2026-12-22_stock_3.csv");
    }

    /// A folder that keeps names decomposed and finds them by either spelling, as on a Mac
    /// share: the listing shows none of them as ours.
    #[test]
    fn files_listed_decomposed_are_still_found() {
        let stem = "2026-12-22_almac\u{e9}n";
        let there = |numbers: &'static [u32]| {
            move |name: &str| numbers.iter().any(|&n| name == file_name(stem, n))
        };
        let listed = |numbers: &[u32]| -> Vec<String> {
            numbers
                .iter()
                .map(|&n| file_name(stem, n).replace('\u{e9}', "e\u{301}"))
                .collect()
        };
        for numbers in [&[1][..], &[1, 2, 3], &[2, 3], &[1, 3]] {
            let numbers: &'static [u32] = numbers.to_vec().leak();
            let mut expected = numbers.to_vec();
            expected.reverse();
            assert_eq!(
                file_numbers(stem, listed(numbers), there(numbers)),
                expected,
                "{numbers:?}"
            );
        }
        assert_eq!(
            file_numbers(stem, listed(&[]), there(&[])),
            Vec::<u32>::new()
        );
        // A listing that does show them counts each once, however far apart.
        assert_eq!(
            file_numbers(stem, [1, 40].map(|n| file_name(stem, n)), there(&[1, 40])),
            vec![40, 1]
        );
    }

    #[test]
    fn a_file_numbered_past_counting_does_not_stop_the_log() {
        let dir = tempfile::tempdir().unwrap();
        let ledger = Mutex::new(Ledger::in_memory().unwrap());
        let target = Target {
            enabled: true,
            dir: dir.path().to_owned(),
            create_dir: false,
            separator: ',',
            guard: true,
        };
        fs::write(dir.path().join("2026-12-22_stock_4294967295.csv"), "theirs").unwrap();
        let scan = Row {
            profile: "Stock".into(),
            seq: 1,
            ..Row::default()
        };
        let row = LogRow {
            id: 1,
            data: String::new(),
            status: "typed".into(),
            typed_at: "2026-12-22T10:00:00.000+01:00".into(),
        };
        let written = append(&ledger, &target, &scan, &row, false);
        assert!(written.is_ok());
        assert!(dir.path().join("2026-12-22_stock.csv").is_file());
        assert_eq!(
            fs::read_to_string(dir.path().join("2026-12-22_stock_4294967295.csv")).unwrap(),
            "theirs"
        );
    }

    /// Runs a writer over `rows` rows that wait, on `target`. While the first one is being
    /// written, `meanwhile` arrives, followed by the order to stop.
    fn write_with_news(
        target: Target,
        rows: u64,
        meanwhile: Target,
    ) -> (Arc<Mutex<Ledger>>, Vec<LogReport>) {
        let mut ledger = Ledger::in_memory().unwrap();
        let device = DeviceId::of(&[1; 32]);
        for seq in 1..=rows {
            let row = Row {
                profile: "Stock".into(),
                code: format!("C{seq}"),
                seq,
                ..Row::default()
            };
            let data = serde_json::to_string(&row).unwrap();
            let at = "2026-12-22T10:00:00.000+01:00";
            ledger.insert_received(&device, seq, 0).unwrap();
            let id = ledger
                .begin_typing(&device, seq, Some(&data), at, 0)
                .unwrap();
            ledger
                .finish_typing(&device, seq, id, Status::Typed, None, at, 0)
                .unwrap();
        }
        let ledger = Arc::new(Mutex::new(ledger));
        let (tx, rx) = mpsc::channel();
        let (events, mut reports) = tokio::sync::mpsc::unbounded_channel();
        let news = tx.clone();
        let first = AtomicBool::new(true);
        let hook: IoHook = Arc::new(move || {
            if first.swap(false, Ordering::SeqCst) {
                news.send(Msg::Configure(meanwhile.clone())).unwrap();
                news.send(Msg::Stop).unwrap();
            }
        });
        let mut writer = Writer {
            params: Params {
                ledger: ledger.clone(),
                events,
                retry: RETRY,
                hook: Some(hook),
            },
            generation: 0,
            target,
            recovered_up_to: 0,
            busy: Arc::default(),
            abandoned: Arc::default(),
            failing: false,
            probe: false,
            stop: false,
            written_not_removed: None,
            maybe_written: None,
        };
        // The sender stays: only the order to stop ends the writer.
        let (done_tx, done) = mpsc::channel();
        thread::spawn(move || {
            writer.run(&rx);
            done_tx.send(()).unwrap();
        });
        done.recv_timeout(Duration::from_secs(30))
            .expect("the writer stops");
        drop(tx);
        let mut all = Vec::new();
        while let Ok(report) = reports.try_recv() {
            all.push(report);
        }
        (ledger, all)
    }

    fn comma(dir: &Path) -> Target {
        Target {
            enabled: true,
            dir: dir.to_owned(),
            create_dir: false,
            separator: ',',
            guard: true,
        }
    }

    #[test]
    fn new_settings_apply_from_the_next_row() {
        let dir = tempfile::tempdir().unwrap();
        let mut semicolon = comma(dir.path());
        semicolon.separator = ';';
        let (ledger, reports) = write_with_news(comma(dir.path()), 3, semicolon);
        let read = |name: &str, separator| {
            let text = fs::read_to_string(dir.path().join(name)).unwrap();
            csv::records(&text, separator)
                .into_iter()
                .skip(1)
                .map(|r| r[6].clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(read("2026-12-22_stock.csv", ','), ["C1"]);
        assert_eq!(read("2026-12-22_stock_2.csv", ';'), ["C2", "C3"]);
        assert_eq!(lock(&ledger).pending_log_rows().unwrap(), 0);
        assert_eq!(reports.iter().map(|r| r.written).sum::<usize>(), 3);
    }

    #[test]
    fn a_folder_chosen_while_the_last_row_is_written_is_checked() {
        let dir = tempfile::tempdir().unwrap();
        let missing = comma(&dir.path().join("unplugged"));
        let (_, reports) = write_with_news(comma(dir.path()), 1, missing);
        let last = reports.last().unwrap().error.as_ref();
        assert_eq!(last.map(|e| e.kind), Some("folder_missing"));
    }

    #[test]
    fn the_log_switched_off_stops_before_the_next_row() {
        let dir = tempfile::tempdir().unwrap();
        let mut off = comma(dir.path());
        off.enabled = false;
        let (ledger, reports) = write_with_news(comma(dir.path()), 3, off);
        // The rows go with the setting; here the writer alone is being told.
        assert_eq!(lock(&ledger).pending_log_rows().unwrap(), 2);
        assert_eq!(reports.iter().map(|r| r.written).sum::<usize>(), 1);
    }

    #[test]
    fn only_the_start_of_the_line_is_cut() {
        let head = b"h\r\n";
        let line = b"a,b\r\n";
        assert_eq!(partial(b"h\r\na,", head, line), Some(3));
        assert_eq!(partial(b"h\r\nx,y\r\na,b\r", head, line), Some(8));
        assert_eq!(partial(b"h\r", head, line), Some(0));
        assert_eq!(partial(b"h\r\na", head, line), Some(3));
        assert_eq!(partial(b"h\r\na,b\r\n", head, line), None, "whole");
        assert_eq!(partial(b"h\r\nx,y", head, line), None, "someone's edit");
        assert_eq!(partial(b"", head, line), None);
    }

    #[test]
    fn a_row_says_which_scan_it_is_and_not_what_was_scanned() {
        let row = Row {
            device_id: "ab".into(),
            seq: 3,
            code: "SECRET-CODE".into(),
            fields: vec![("Lot".into(), "SECRET-LOT".into())],
            ..Row::default()
        };
        assert_eq!(format!("{row:?}"), "Row(ab #3)");
    }
}

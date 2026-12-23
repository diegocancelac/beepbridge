//! The CSV scan log (SPEC §10.1, §17): what is logged, a crash at each step, a locked file, a
//! folder that cannot be written or does not answer, and the log switched off.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use bb_core::ident::DeviceId;
use bb_core::msg::Status;
use bb_core::profile::{FieldDef, FieldMode, FieldType, Profile};
use bb_desktop::hub::ScanLogView;
use bb_desktop::ledger::Ledger;
use bb_desktop::scanlog::Row;
use bb_desktop::store::{Dirs, Settings};
use bb_desktop::{Command, Config};
use bb_inject::recording::RecordingInjector;
use common::*;

/// The day of the test clock in the test time zone.
const DAY: &str = "2026-12-15";
const STAMP: &str = "2026-12-15T10:20:30.000+01:00";
const SCANNED: &str = "2026-12-15T10:20:30.123+01:00";

fn options(c: &mut Config) {
    c.offset = Some(Arc::new(|_| 60));
    c.log.retry = Duration::from_millis(100);
}

async fn start(dir: &Path) -> Pc {
    Pc::start_config(dir, RecordingInjector::new(), start_clock(), options).await
}

fn folder(dir: &Path) -> PathBuf {
    Dirs::in_dir(dir).default_scan_log()
}

fn files(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return vec![];
    };
    let mut names: Vec<String> = entries
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn read(path: &Path) -> Vec<Vec<String>> {
    let bytes = fs::read(path).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let text = text.strip_prefix('\u{feff}').expect("BOM");
    bb_desktop::csv::records(text, ',')
}

/// The `(code, status)` of every row of a file.
fn codes(path: &Path) -> Vec<(String, String)> {
    read(path)
        .into_iter()
        .skip(1)
        .map(|r| (r[6].clone(), r[2].clone()))
        .collect()
}

fn typed_codes(codes: &[&str]) -> Vec<(String, String)> {
    codes
        .iter()
        .map(|c| ((*c).to_owned(), "typed".to_owned()))
        .collect()
}

async fn view(pc: &Pc) -> ScanLogView {
    pc.handle.snapshot().await.unwrap().scan_log
}

async fn wait_view(pc: &Pc, what: &str, ok: impl Fn(&ScanLogView) -> bool) -> ScanLogView {
    let until = Instant::now() + T;
    loop {
        let v = view(pc).await;
        if ok(&v) {
            return v;
        }
        assert!(Instant::now() < until, "waiting for {what}: {v:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn wait_file(path: &Path, rows: usize) {
    let until = Instant::now() + T;
    // A new file is there before its content is.
    let ready = || {
        fs::read(path).is_ok_and(|bytes| {
            bytes
                .strip_prefix(bb_desktop::csv::BOM)
                .is_some_and(|text| {
                    let text = String::from_utf8_lossy(text);
                    bb_desktop::csv::records(&text, ',').len() > rows
                })
        })
    };
    while !ready() {
        assert!(
            Instant::now() < until,
            "waiting for {rows} rows in {path:?}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Every pending row is written and removed.
async fn wait_written(pc: &Pc) {
    wait_view(pc, "no pending rows", |v| {
        v.pending == 0 && v.error.is_none()
    })
    .await;
}

async fn scan(phone: &mut Phone, seq: u64, code: &str) {
    phone.scan(seq, code).await;
    assert_eq!(phone.final_ack(seq).await, (Status::Typed, None));
}

async fn settings(pc: &Pc, change: impl FnOnce(&mut Settings)) {
    let mut s = pc.handle.snapshot().await.unwrap().settings;
    change(&mut s);
    pc.handle.send(Command::UpdateSettings(Box::new(s)));
    // Commands are taken in order: once this answers, the change is in.
    pc.handle.snapshot().await.unwrap();
}

fn row(device: DeviceId, seq: u64, code: &str) -> Row {
    Row {
        scanned_at: SCANNED.into(),
        phone: "Test phone".into(),
        device_id: device.to_hex(),
        seq,
        code: code.into(),
        format: "ean13".into(),
        profile: "Default".into(),
        fields: vec![],
    }
}

/// The record of a row as the writer puts it in a comma file.
fn line(row: &Row, status: &str, typed_at: &str) -> String {
    let seq = row.seq.to_string();
    bb_desktop::csv::record(
        &[
            typed_at,
            &row.scanned_at,
            status,
            &row.phone,
            &row.device_id,
            &seq,
            &row.code,
            &row.format,
            &row.profile,
        ],
        ',',
        true,
    )
}

/// Leaves in a stopped PC's ledger what a run that died would leave: `row` with its entry in
/// `typing` (`end` is `None`) or finished.
fn leave(dir: &Path, device: DeviceId, row: &Row, typed_at: &str, end: Option<Status>) {
    let mut l = Ledger::open(&Dirs::in_dir(dir).ledger()).unwrap();
    l.delete_device(&device).unwrap();
    l.insert_received(&device, row.seq, 0).unwrap();
    let data = serde_json::to_string(row).unwrap();
    let id = l
        .begin_typing(&device, row.seq, Some(&data), typed_at, 0)
        .unwrap();
    if let Some(end) = end {
        l.finish_typing(&device, row.seq, id, end, None, typed_at, 0)
            .unwrap();
    }
}

#[tokio::test]
async fn typed_and_uncertain_scans_are_logged_and_the_rest_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    let device = phone.key.device_id().to_hex();

    scan(&mut phone, 1, "=2+2,\"x\"").await;
    pc.inj.with(|s| s.fail_next = true);
    phone.scan(2, "FAILED").await;
    assert_eq!(phone.final_ack(2).await.0, Status::Failed);
    // The focus moves while typing.
    pc.inj.with(|s| {
        let other = Some(("win-2".into(), "Other".into()));
        s.switch_focus_after_keys = Some((s.keys + 2, other));
    });
    phone.scan(3, "CUT-SHORT").await;
    assert_eq!(phone.final_ack(3).await.0, Status::Uncertain);
    // Nothing is typed with the screen locked.
    pc.inj.with(|s| s.locked = true);
    phone.scan(4, "DEFERRED").await;

    let path = folder(dir.path()).join(format!("{DAY}_default.csv"));
    wait_file(&path, 2).await;
    wait_written(&pc).await;
    let records = read(&path);
    assert_eq!(
        records[0],
        [
            "typed_at",
            "scanned_at",
            "status",
            "phone",
            "device_id",
            "seq",
            "code",
            "format",
            "profile"
        ]
    );
    assert_eq!(
        records[1],
        [
            STAMP,
            SCANNED,
            "typed",
            "Test phone",
            &device,
            "1",
            "'=2+2,\"x\"",
            "ean13",
            "Default"
        ]
    );
    assert_eq!(
        (records[2][2].as_str(), records[2][6].as_str()),
        ("uncertain", "CUT-SHORT")
    );
    assert_eq!(records.len(), 3);
    assert_eq!(files(&folder(dir.path())), [format!("{DAY}_default.csv")]);
    pc.stop().await;
}

#[tokio::test]
async fn each_profile_has_its_file_and_a_change_of_columns_or_format_starts_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut profile = Profile {
        id: "stock".into(),
        name: "../Stock: A".into(),
        fields: vec![FieldDef {
            id: "lot".into(),
            label: "=Lot".into(),
            kind: FieldType::Text,
            mode: FieldMode::Each,
            required: false,
            default: Some("-7".into()),
            options: vec![],
        }],
        ..Profile::builtin_default()
    };
    pc.handle.save_profile(profile.clone()).await.unwrap();
    let mut phone = pc.paired_phone(1).await;
    let in_stock = async |phone: &mut Phone, seq: u64, code: &str| {
        phone
            .send(&bb_core::msg::PhoneMsg::Scan(bb_core::msg::Scan {
                seq,
                code: code.into(),
                fmt: "ean13".into(),
                at: SCANNED.into(),
                profile: "stock".into(),
                fields: Default::default(),
                release: None,
            }))
            .await;
        assert_eq!(phone.final_ack(seq).await.0, Status::Typed);
    };
    let log = folder(dir.path());

    scan(&mut phone, 1, "A").await;
    in_stock(&mut phone, 2, "B").await;
    let first = log.join(format!("{DAY}_stock-a.csv"));
    wait_file(&first, 1).await;
    let records = read(&first);
    assert_eq!(records[0][9], "'=Lot");
    assert_eq!(
        (records[1][8].as_str(), records[1][9].as_str()),
        ("../Stock: A", "'-7")
    );

    profile.fields[0].label = "Batch".into();
    pc.handle.save_profile(profile).await.unwrap();
    in_stock(&mut phone, 3, "C").await;
    let second = log.join(format!("{DAY}_stock-a_2.csv"));
    wait_file(&second, 1).await;
    assert_eq!(read(&second)[0][9], "Batch");

    // The formula guard off: never mixed with guarded rows in one file.
    settings(&pc, |s| s.csv_formula_guard = false).await;
    in_stock(&mut phone, 4, "=D").await;
    let third = log.join(format!("{DAY}_stock-a_3.csv"));
    wait_file(&third, 1).await;
    assert_eq!(codes(&third), typed_codes(&["=D"]));
    in_stock(&mut phone, 5, "E").await;
    wait_file(&third, 2).await;

    // The semicolon has its own header, so its own file.
    settings(&pc, |s| s.csv_separator = "semicolon".into()).await;
    in_stock(&mut phone, 6, "F").await;
    wait_written(&pc).await;
    let fourth = fs::read_to_string(log.join(format!("{DAY}_stock-a_4.csv"))).unwrap();
    assert!(
        fourth.starts_with("\u{feff}typed_at;scanned_at;status;"),
        "{fourth}"
    );

    assert_eq!(
        files(&log),
        [
            format!("{DAY}_default.csv"),
            format!("{DAY}_stock-a.csv"),
            format!("{DAY}_stock-a_2.csv"),
            format!("{DAY}_stock-a_3.csv"),
            format!("{DAY}_stock-a_4.csv"),
        ]
    );
    pc.stop().await;
}

/// A crash right after `typing`: the row is logged as `uncertain` on the next start.
#[tokio::test]
async fn a_crash_while_typing_logs_the_scan_as_uncertain() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let phone = pc.paired_phone(1).await;
    let device = phone.key.device_id();
    pc.stop().await;
    leave(dir.path(), device, &row(device, 5, "A"), STAMP, None);

    let pc = start(dir.path()).await;
    let path = folder(dir.path()).join(format!("{DAY}_default.csv"));
    wait_file(&path, 1).await;
    wait_written(&pc).await;
    assert_eq!(codes(&path), [("A".to_owned(), "uncertain".to_owned())]);
    pc.stop().await;
}

/// A crash at every step from the final state to the removal of the pending row: the row is in
/// the file exactly once afterwards.
#[tokio::test]
async fn a_crash_while_writing_neither_loses_nor_repeats_a_row() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    let device = phone.key.device_id();
    scan(&mut phone, 1, "A").await;
    let path = folder(dir.path()).join(format!("{DAY}_default.csv"));
    wait_file(&path, 1).await;
    wait_written(&pc).await;
    pc.stop().await;
    let header_and_a = fs::read_to_string(&path).unwrap();
    let b = row(device, 2, "B,\nb");
    let line_b = line(&b, "typed", STAMP);

    let restart = async |left: &str, row: &Row, typed_at: &str| {
        fs::write(&path, left).unwrap();
        leave(dir.path(), device, row, typed_at, Some(Status::Typed));
        let pc = start(dir.path()).await;
        wait_written(&pc).await;
        pc.stop().await;
        fs::read_to_string(&path).unwrap()
    };
    let whole = format!("{header_and_a}{line_b}");

    // Before the append.
    assert_eq!(restart(&header_and_a, &b, STAMP).await, whole);
    // In the middle of it, also inside a quoted line break.
    for cut in [1, line_b.find('\n').unwrap() + 1, line_b.len() - 1] {
        let left = format!("{header_and_a}{}", &line_b[..cut]);
        assert_eq!(restart(&left, &b, STAMP).await, whole, "cut at {cut}");
    }
    // In the middle of the header of a new file.
    let a = row(device, 1, "A");
    assert_eq!(restart(&header_and_a[..10], &a, STAMP).await, header_and_a);
    // After the append, before the row was removed.
    assert_eq!(restart(&whole, &b, STAMP).await, whole);
    assert_eq!(restart(&whole, &a, STAMP).await, whole);
    // After the removal: nothing is left to write.
    let pc = start(dir.path()).await;
    wait_written(&pc).await;
    pc.stop().await;
    assert_eq!(fs::read_to_string(&path).unwrap(), whole);

    // The same phone and `seq` typed at another time is another scan (the phone forgot the PC
    // and paired again): it is not taken for the row already there.
    let later = "2026-12-15T11:00:00.000+01:00";
    let all = restart(&whole, &a, later).await;
    assert_eq!(all, format!("{whole}{}", line(&a, "typed", later)));
    assert_eq!(files(&folder(dir.path())), [format!("{DAY}_default.csv")]);
}

#[tokio::test]
async fn a_new_row_is_never_taken_for_one_already_written() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    let device = phone.key.device_id();
    scan(&mut phone, 1, "A").await;
    let path = folder(dir.path()).join(format!("{DAY}_default.csv"));
    wait_file(&path, 1).await;

    // The phone is removed and paired again with the same key: `seq` starts over, and with a
    // still clock even the typing time is the same.
    pc.handle.send(Command::Revoke(device));
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "A").await;
    wait_file(&path, 2).await;
    wait_written(&pc).await;
    assert_eq!(codes(&path), typed_codes(&["A", "A"]));
    pc.stop().await;
}

/// A file that cannot be written, as one open in Excel.
#[tokio::test]
async fn a_locked_file_sends_the_rows_to_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "A").await;
    let log = folder(dir.path());
    let first = log.join(format!("{DAY}_default.csv"));
    wait_file(&first, 1).await;

    let mut perms = fs::metadata(&first).unwrap().permissions();
    perms.set_readonly(true);
    fs::set_permissions(&first, perms).unwrap();
    scan(&mut phone, 2, "B").await;
    scan(&mut phone, 3, "C").await;
    let second = log.join(format!("{DAY}_default_2.csv"));
    wait_file(&second, 2).await;
    wait_written(&pc).await;
    assert_eq!(codes(&first), typed_codes(&["A"]));
    assert_eq!(codes(&second), typed_codes(&["B", "C"]));
    assert!(
        view(&pc).await.error.is_none(),
        "a locked file is no failure"
    );
    pc.stop().await;
}

/// Excel opens a file letting others only read it.
#[cfg(windows)]
#[tokio::test]
async fn a_file_shared_for_reading_only_sends_the_rows_to_the_next_one() {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;

    let dir = tempfile::tempdir().unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "A").await;
    let log = folder(dir.path());
    let first = log.join(format!("{DAY}_default.csv"));
    wait_file(&first, 1).await;
    wait_written(&pc).await;

    let excel = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .share_mode(FILE_SHARE_READ)
        .open(&first)
        .unwrap();
    scan(&mut phone, 2, "B").await;
    let second = log.join(format!("{DAY}_default_2.csv"));
    wait_file(&second, 1).await;
    drop(excel);
    assert_eq!(codes(&first), typed_codes(&["A"]));
    assert_eq!(codes(&second), typed_codes(&["B"]));
    pc.stop().await;
}

#[tokio::test]
async fn an_unwritable_folder_does_not_stop_typing_and_is_recovered_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let log = folder(dir.path());
    // A file where the folder should be.
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "in the way").unwrap();

    let pc = start(dir.path()).await;
    // Found at start, before any scan.
    let v = wait_view(&pc, "the failure", |v| v.error.is_some()).await;
    assert_eq!(v.error.unwrap().kind, "folder_missing");
    let notice = v.notice.unwrap();
    assert!(notice.failing);

    let mut phone = pc.paired_phone(1).await;
    let device = phone.key.device_id();
    for (seq, code) in [(1, "A"), (2, "B")] {
        scan(&mut phone, seq, code).await;
    }
    // Removing the phone does not lose what was typed for it.
    pc.handle.send(Command::Revoke(device));
    let mut phone = pc.paired_phone(2).await;
    scan(&mut phone, 1, "C").await;
    assert_eq!(pc.typed(), "A<Enter>B<Enter>C<Enter>");
    let v = wait_view(&pc, "three pending rows", |v| v.pending == 3).await;
    assert_eq!(v.notice.unwrap().id, notice.id, "one notification");
    let snapshot = pc.handle.snapshot().await.unwrap();
    assert_eq!(snapshot.warnings, ["scan_log_failing"]);

    // The phone is told too, and told when it is over.
    phone.send(&bb_core::msg::PhoneMsg::Ping { n: 1 }).await;
    fs::remove_file(&log).unwrap();
    phone.warnings_become(&[]).await;
    let v = wait_view(&pc, "recovery", |v| v.error.is_none() && v.pending == 0).await;
    let done = v.notice.unwrap();
    assert!(!done.failing);
    assert_eq!((done.id, done.rows), (notice.id + 1, 3));
    assert!(pc.handle.snapshot().await.unwrap().warnings.is_empty());
    assert_eq!(
        codes(&log.join(format!("{DAY}_default.csv"))),
        typed_codes(&["A", "B", "C"])
    );
    pc.stop().await;
}

#[tokio::test]
async fn pending_rows_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let log = folder(dir.path());
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "in the way").unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "A").await;
    scan(&mut phone, 2, "B").await;
    pc.stop().await;

    fs::remove_file(&log).unwrap();
    let pc = start(dir.path()).await;
    wait_written(&pc).await;
    let path = log.join(format!("{DAY}_default.csv"));
    wait_file(&path, 2).await;
    assert_eq!(codes(&path), typed_codes(&["A", "B"]));
    pc.stop().await;
}

/// A folder of the user's choice that is not there is a failure: it is not created.
#[tokio::test]
async fn a_chosen_folder_must_exist_and_choosing_one_that_does_writes_what_waits() {
    let dir = tempfile::tempdir().unwrap();
    let unplugged = dir.path().join("drive").join("log");
    let chosen = dir.path().join("chosen");
    fs::create_dir(&chosen).unwrap();
    let pc = start(dir.path()).await;
    pc.handle
        .send(Command::SetScanLogDir(unplugged.display().to_string()));
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "A").await;
    let v = wait_view(&pc, "the failure", |v| v.error.is_some() && v.pending == 1).await;
    assert_eq!(v.folder, unplugged.display().to_string());
    assert!(!unplugged.exists());

    pc.handle
        .send(Command::SetScanLogDir(chosen.display().to_string()));
    wait_written(&pc).await;
    assert_eq!(files(&chosen), [format!("{DAY}_default.csv")]);
    pc.stop().await;
}

/// A drive that does not answer blocks its writer, never the typing or the answers.
#[tokio::test]
async fn a_folder_that_hangs_delays_nothing_and_another_one_can_be_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("other");
    fs::create_dir(&other).unwrap();
    // The first access to the folder hangs until the test lets it go.
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let accesses = Arc::new(AtomicUsize::new(0));
    let (held, count) = (gate.clone(), accesses.clone());
    let pc = Pc::start_config(dir.path(), RecordingInjector::new(), start_clock(), |c| {
        options(c);
        c.log.stall = Duration::from_millis(200);
        c.log.hook = Some(Arc::new(move || {
            if count.fetch_add(1, Ordering::SeqCst) == 0 {
                let (open, changed) = &*held;
                let mut open = open.lock().unwrap();
                while !*open {
                    open = changed.wait(open).unwrap();
                }
            }
        }));
    })
    .await;
    let mut phone = pc.paired_phone(1).await;
    for (seq, code) in [(1, "A"), (2, "B")] {
        scan(&mut phone, seq, code).await;
    }
    let v = wait_view(&pc, "the stall", |v| v.error.is_some()).await;
    assert_eq!(v.error.unwrap().kind, "not_responding");
    assert_eq!(v.pending, 2);
    assert_eq!(accesses.load(Ordering::SeqCst), 1);

    pc.handle
        .send(Command::SetScanLogDir(other.display().to_string()));
    wait_written(&pc).await;
    let path = other.join(format!("{DAY}_default.csv"));
    assert_eq!(codes(&path), typed_codes(&["A", "B"]));

    // The old writer comes back and writes nothing.
    {
        let (open, changed) = &*gate;
        *open.lock().unwrap() = true;
        changed.notify_all();
    }
    scan(&mut phone, 3, "C").await;
    wait_file(&path, 3).await;
    assert_eq!(codes(&path), typed_codes(&["A", "B", "C"]));
    assert!(files(&folder(dir.path())).is_empty());
    pc.stop().await;
}

#[tokio::test]
async fn with_the_log_off_no_row_data_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let log = folder(dir.path());
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "in the way").unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    scan(&mut phone, 1, "KEPT-WHILE-ON").await;
    wait_view(&pc, "a pending row", |v| {
        v.pending == 1 && v.error.is_some()
    })
    .await;

    settings(&pc, |s| s.scan_log_enabled = false).await;
    let v = wait_view(&pc, "off", |v| !v.enabled).await;
    assert_eq!((v.pending, v.error), (0, None));
    assert!(pc.handle.snapshot().await.unwrap().warnings.is_empty());
    scan(&mut phone, 2, "NOT-KEPT").await;
    pc.stop().await;
    let stored = Ledger::open(&Dirs::in_dir(dir.path()).ledger())
        .unwrap()
        .last_log_row()
        .unwrap();
    assert_eq!(stored, 0);

    // Still off after a restart, and nothing is made of the folder.
    fs::remove_file(&log).unwrap();
    let pc = start(dir.path()).await;
    let mut phone = pc.paired_phone(2).await;
    scan(&mut phone, 1, "C").await;
    assert!(!log.exists());

    settings(&pc, |s| s.scan_log_enabled = true).await;
    scan(&mut phone, 2, "D").await;
    let path = log.join(format!("{DAY}_default.csv"));
    wait_file(&path, 1).await;
    wait_written(&pc).await;
    assert_eq!(codes(&path), typed_codes(&["D"]));
    pc.stop().await;
}

//! Diagnostic logs never carry what was scanned (SPEC §10, §17), also when the scan log
//! fails and recovers. A test binary of its own: it takes the global subscriber.

mod common;

use std::fs;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bb_core::msg::Status;
use bb_desktop::store::Dirs;
use bb_inject::recording::RecordingInjector;
use common::*;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Captured {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }

    async fn wait_for(&self, what: &str) {
        tokio::time::timeout(T, async {
            while !self.text().contains(what) {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {what:?} in the log: {}", self.text()));
    }
}

#[tokio::test]
async fn scanned_values_are_never_in_the_diagnostic_log() {
    let captured = Captured::default();
    let writer = captured.clone();
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(move || writer.clone())
        .init();

    let dir = tempfile::tempdir().unwrap();
    let log = Dirs::in_dir(dir.path()).default_scan_log();
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, "in the way").unwrap();
    let pc = Pc::start_config(dir.path(), RecordingInjector::new(), start_clock(), |c| {
        c.log.retry = Duration::from_millis(100);
    })
    .await;
    let mut phone = pc.paired_phone(1).await;
    phone.scan(1, "SECRET-TYPED").await;
    assert_eq!(phone.final_ack(1).await.0, Status::Typed);
    pc.inj.with(|s| s.fail_next = true);
    phone.scan(2, "SECRET-FAILED").await;
    assert_eq!(phone.final_ack(2).await.0, Status::Failed);
    captured.wait_for("cannot write the scan log").await;

    fs::remove_file(&log).unwrap();
    captured.wait_for("the scan log is written again").await;
    pc.stop().await;
    let text = captured.text();
    assert!(!text.contains("SECRET"), "{text}");
}

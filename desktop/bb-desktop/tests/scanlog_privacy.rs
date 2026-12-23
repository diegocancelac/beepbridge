//! Diagnostic logs never carry what was scanned (SPEC §10, §17), also when the scan log
//! fails and recovers, nor what a message the PC refuses held. A test binary of its own: it
//! takes the global subscriber, once, so it has one test.

mod common;

use std::fs;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bb_core::msg::{PROTOCOL_VERSION, PcMsg, Status, Version};
use bb_core::rng::SharedRng;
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
async fn what_phones_send_is_never_in_the_diagnostic_log() {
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

    nothing_received_is_repeated(&captured).await;
}

/// Sends `json` and reads the `error` the PC closes with.
async fn refusal_of(phone: &mut Phone, json: &str) -> String {
    phone.send_raw_json(json).await;
    match phone.recv().await {
        Some(PcMsg::Error { msg, .. }) => msg,
        other => panic!("expected an error, got {other:?}"),
    }
}

/// A message the PC cannot take is reported by its type and the kind of mistake. Nothing it
/// carried goes to the diagnostic log or back in the `error`.
async fn nothing_received_is_repeated(captured: &Captured) {
    let dir = tempfile::tempdir().unwrap();
    // A devices.json from another version, holding the name of a phone.
    let dirs = Dirs::in_dir(dir.path());
    fs::create_dir_all(dirs.devices().parent().unwrap()).unwrap();
    fs::write(dirs.devices(), r#"{"items":"SECRET-PHONE-NAME"}"#).unwrap();
    let pc = Pc::start(dir.path()).await;

    let mut replies = Vec::new();
    for (seed, json) in [
        // A code and a field value where a string is wanted: serde quotes them.
        r#"{"t":"scan","seq":1,"code":8412345678905,"fmt":"qr","at":"x","profile":"default"}"#,
        r#"{"t":"scan","seq":1,"code":"a","fmt":"qr","at":"x","profile":"d","fields":{"lot":8412345678905}}"#,
        r#"{"t":"cancel","seq":"SECRET-SEQ"}"#,
        r#"{"t":"SECRET-TYPE"}"#,
    ]
    .into_iter()
    .enumerate()
    {
        let mut phone = pc.paired_phone(10 + seed as u64).await;
        replies.push(refusal_of(&mut phone, json).await);
    }
    // From a newer minor version an unknown type is only skipped.
    let code = pc.open_pairing().await;
    let key = bb_core::ident::StaticKey::generate(&SharedRng::deterministic_for_tests(20));
    let mut newer = Phone::pair(pc.addr(), &key, &code).await.unwrap();
    let v = Version {
        minor: PROTOCOL_VERSION.minor + 1,
        ..PROTOCOL_VERSION
    };
    newer.hello_v(v, 1, vec![]).await;
    newer.send_raw_json(r#"{"t":"SECRET-FUTURE"}"#).await;
    captured.wait_for("message of unknown type").await;
    pc.stop().await;

    let text = captured.text();
    for secret in ["SECRET", "8412345678905"] {
        assert!(!text.contains(secret), "{text}");
        assert!(!replies.iter().any(|r| r.contains(secret)), "{replies:?}");
    }
    assert!(text.contains("bad message"), "{text}");
}

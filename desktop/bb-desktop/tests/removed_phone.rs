//! A phone is removed, or pairs again, while one of its scans is being typed or about to be
//! (SPEC §6.5, §6.7). The ledger entry that scan had is gone, and its `seq` may come back with
//! another code: the old scan must answer for nothing.

mod common;

use std::fs;
use std::time::Duration;

use bb_core::ident::DeviceId;
use bb_core::msg::{Reason, Status};
use bb_desktop::Command;
use bb_desktop::store::Dirs;
use common::*;

fn id(phone: &Phone) -> DeviceId {
    DeviceId::of(phone.key.public())
}

/// Pairs `phone` again with the key it has, and greets the PC from `seq` 1.
async fn pair_again(pc: &Pc, phone: &Phone) -> Result<Phone, String> {
    let code = pc.open_pairing().await;
    let mut fresh = Phone::pair(pc.addr(), &phone.key, &code).await?;
    fresh.hello(1, vec![]).await;
    Ok(fresh)
}

/// Sends a scan and reads that the PC has it.
async fn scan_received(phone: &mut Phone, seq: u64, code: &str) {
    phone.scan(seq, code).await;
    let a = phone.ack().await;
    assert_eq!((a.seq, a.status), (seq, Status::Received));
}

/// Waits until the injector is at the start of a scan, which the ledger holds as `typing`.
async fn typing_has_started(pc: &Pc) {
    tokio::time::timeout(T, async {
        while !pc.inj.with(|s| s.waiting) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("a scan reached the injector");
}

/// Lets the scan that waits go on; the one after it waits again.
fn let_one_scan_through(pc: &Pc) {
    pc.inj.with(|s| {
        s.allowed = Some(1);
        s.waiting = false;
    });
}

async fn nothing_more_arrives(phone: &mut Phone) {
    if let Ok(m) = tokio::time::timeout(Duration::from_millis(200), phone.recv()).await {
        panic!("nothing was expected, got {m:?}");
    }
}

async fn recent(pc: &Pc) -> Vec<(String, u64, Status)> {
    let snapshot = pc.handle.snapshot().await.unwrap();
    snapshot
        .recent
        .into_iter()
        .map(|r| (r.device_id, r.seq, r.status))
        .collect()
}

/// Waits until the scan log has `code`.
async fn logged(pc: &Pc, code: &str) {
    let folder = Dirs::in_dir(&pc.dir).default_scan_log();
    let has_it = || {
        fs::read_dir(&folder).is_ok_and(|entries| {
            entries
                .flatten()
                .any(|e| fs::read_to_string(e.path()).is_ok_and(|text| text.contains(code)))
        })
    };
    tokio::time::timeout(T, async {
        while !has_it() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{code} in the scan log"));
}

#[tokio::test]
async fn revoking_a_phone_whose_scan_waits_leaves_the_others_alone() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut gone = pc.paired_phone(1).await;
    let mut kept = pc.paired_phone(2).await;
    pc.inj.with(|s| s.modifiers_held = true);
    scan_received(&mut gone, 1, "GONE").await;
    pc.wait_for_modifier_check().await;
    scan_received(&mut kept, 1, "KEPT").await;

    pc.handle.send(Command::Revoke(id(&gone)));
    pc.handle.snapshot().await.unwrap();
    pc.inj.with(|s| s.modifiers_held = false);

    assert_eq!(kept.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "KEPT<Enter>");
    assert_eq!(
        recent(&pc).await,
        vec![(id(&kept).to_hex(), 1, Status::Typed)]
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_scan_waiting_from_before_a_new_pairing_is_never_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.modifiers_held = true);
    scan_received(&mut phone, 1, "OLD").await;
    pc.wait_for_modifier_check().await;

    let mut phone = pair_again(&pc, &phone).await.unwrap();
    scan_received(&mut phone, 1, "NEW").await;
    pc.inj.with(|s| s.modifiers_held = false);

    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    nothing_more_arrives(&mut phone).await;
    assert_eq!(pc.typed(), "NEW<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn a_scan_being_typed_from_before_a_new_pairing_confirms_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.allowed = Some(0));
    scan_received(&mut phone, 1, "OLD").await;
    typing_has_started(&pc).await;

    let mut phone = pair_again(&pc, &phone).await.unwrap();
    scan_received(&mut phone, 1, "NEW").await;
    let_one_scan_through(&pc);

    // The old scan is over and the new one has not typed a thing: nothing to confirm.
    typing_has_started(&pc).await;
    assert_eq!(pc.typed(), "OLD<Enter>");
    nothing_more_arrives(&mut phone).await;
    assert_eq!(recent(&pc).await, vec![]);

    let_one_scan_through(&pc);
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "OLD<Enter>NEW<Enter>");
    assert_eq!(
        recent(&pc).await,
        vec![(id(&phone).to_hex(), 1, Status::Typed)]
    );
    // What was typed is logged, whoever it came from.
    logged(&pc, "OLD").await;
    logged(&pc, "NEW").await;
    pc.stop().await;
}

#[tokio::test]
async fn a_scan_being_typed_for_a_revoked_phone_is_logged_and_not_listed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut gone = pc.paired_phone(1).await;
    let mut kept = pc.paired_phone(2).await;
    pc.inj.with(|s| s.allowed = Some(0));
    scan_received(&mut gone, 1, "GONE").await;
    typing_has_started(&pc).await;
    scan_received(&mut kept, 1, "KEPT").await;

    pc.handle.send(Command::Revoke(id(&gone)));
    pc.handle.snapshot().await.unwrap();
    pc.inj.with(|s| s.allowed = None);

    assert_eq!(kept.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "GONE<Enter>KEPT<Enter>");
    assert_eq!(
        recent(&pc).await,
        vec![(id(&kept).to_hex(), 1, Status::Typed)]
    );
    logged(&pc, "GONE").await;
    pc.stop().await;
}

/// The window changed under the scan of a phone that is gone: the scans waiting behind it
/// were still meant for the window the user left.
#[tokio::test]
async fn a_window_change_under_a_removed_phones_scan_still_hands_back_what_waits() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut gone = pc.paired_phone(1).await;
    let mut kept = pc.paired_phone(2).await;
    pc.inj.with(|s| s.allowed = Some(0));
    scan_received(&mut gone, 1, "GONE").await;
    typing_has_started(&pc).await;
    scan_received(&mut kept, 1, "KEPT").await;

    pc.handle.send(Command::Revoke(id(&gone)));
    pc.handle.snapshot().await.unwrap();
    pc.inj.with(|s| {
        let other = Some(("win-9".into(), "Terminal".into()));
        s.switch_focus_after_keys = Some((s.keys + 1, other));
        s.allowed = None;
    });

    assert_eq!(
        kept.final_ack(1).await,
        (Status::Deferred, Some(Reason::FocusChanged))
    );
    assert_eq!(pc.typed(), "G");
    pc.stop().await;
}

/// The ledger cannot drop the old entries: the pairing is refused, and the scan that was
/// stopped for it is handed back like any other.
#[tokio::test]
async fn a_pairing_the_ledger_refuses_hands_the_waiting_scan_back() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.modifiers_held = true);
    scan_received(&mut phone, 1, "HELD").await;
    pc.wait_for_modifier_check().await;
    let db = rusqlite::Connection::open(Dirs::in_dir(dir.path()).ledger()).unwrap();
    db.busy_timeout(T).unwrap();
    db.execute_batch(
        "CREATE TRIGGER keep BEFORE DELETE ON entries BEGIN SELECT RAISE(ABORT, 'test'); END",
    )
    .unwrap();

    // The handshake is over before the PC decides; then it closes the connection.
    let code = pc.open_pairing().await;
    let mut refused = Phone::pair(pc.addr(), &phone.key, &code).await.unwrap();
    assert!(refused.recv().await.is_none());
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::ReleaseCancelled))
    );
    pc.inj.with(|s| s.modifiers_held = false);
    assert_eq!(pc.typed(), "");

    // Sent again it is typed, once.
    phone.scan(1, "HELD").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "HELD<Enter>");
    pc.stop().await;
}

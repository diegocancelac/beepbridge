//! "Never type twice, never claim typed when it was not" (SPEC §6.5, §16 phase 1 done
//! criteria, §17). Each test drives the real desktop core over TCP with a fake phone.

mod common;

use std::sync::atomic::Ordering;

use bb_core::ident::DeviceId;
use bb_core::msg::{Reason, Status};
use bb_desktop::Command;
use bb_desktop::ledger::Ledger;
use bb_desktop::store::Dirs;
use bb_inject::recording::RecordingInjector;
use common::*;

const DAY: i64 = 24 * 60 * 60 * 1000;

#[tokio::test]
async fn scan_is_typed_once_and_acked_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    phone.scan(1, "8412345678905").await;
    let a = phone.ack().await;
    assert_eq!((a.seq, a.status), (1, Status::Received));
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "8412345678905<Enter>");
    assert_eq!(pc.calls(), 1);
}

#[tokio::test]
async fn retransmitted_seq_is_answered_not_retyped() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(2).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    // Same seq again, same connection.
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    // Same seq again after a reconnect, with different content: still not typed.
    phone.reconnect(pc.addr()).await;
    phone.hello(2, vec![]).await;
    phone.scan(1, "B").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.calls(), 1);
    assert_eq!(pc.typed(), "A<Enter>");
}

#[tokio::test]
async fn crash_between_typing_and_typed_is_uncertain_and_never_retyped() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(3).await;
    let device = phone.key.device_id();
    let (_inj, clock) = pc.stop().await;

    // Simulate a crash: seq 5 was written as `typing` and the process died.
    {
        let mut l = Ledger::open(&Dirs::in_dir(dir.path()).ledger()).unwrap();
        l.insert_received(&device, 5, 0).unwrap();
        l.set_status(&device, 5, Status::Typing, None, 0).unwrap();
    }

    let pc = Pc::start_with(dir.path(), RecordingInjector::new(), clock).await;
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(6, vec![5]).await;
    assert_eq!(sync.len(), 1);
    assert_eq!(
        (sync[0].seq, sync[0].status, sync[0].reason),
        (5, Status::Uncertain, Some(Reason::Crashed))
    );
    // Even if the phone sends it again, it is not typed.
    phone.scan(5, "X").await;
    assert_eq!(
        phone.final_ack(5).await,
        (Status::Uncertain, Some(Reason::Crashed))
    );
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn injector_crash_mid_scan_is_uncertain_and_never_retyped() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(4).await;
    pc.inj.with(|s| s.panic_next = true);
    phone.scan(1, "A").await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Uncertain, Some(Reason::Crashed))
    );
    phone.scan(1, "A").await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Uncertain, Some(Reason::Crashed))
    );
    assert_eq!(pc.calls(), 0);
    // The core keeps working.
    phone.scan(2, "B").await;
    assert_eq!(phone.final_ack(2).await, (Status::Typed, None));
}

#[tokio::test]
async fn injection_error_is_failed_not_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(5).await;
    pc.inj.with(|s| s.fail_next = true);
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Failed, None));
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Failed, None));
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn reconnect_with_unconfirmed_reports_each_status() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(6).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    // seq 2 was "sent" but the Wi-Fi dropped before it arrived.
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(3, vec![1, 2]).await;
    let got: Vec<_> = sync.iter().map(|i| (i.seq, i.status)).collect();
    assert_eq!(got, vec![(1, Status::Typed), (2, Status::Unknown)]);
    assert_eq!(pc.calls(), 1);
}

#[tokio::test]
async fn pc_killed_mid_queue_never_types_on_restart() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(7).await;
    let device = phone.key.device_id();
    let (_inj, clock) = pc.stop().await;
    // seq 9 was received and queued when the PC died.
    {
        let mut l = Ledger::open(&Dirs::in_dir(dir.path()).ledger()).unwrap();
        l.insert_received(&device, 9, 0).unwrap();
    }
    let pc = Pc::start_with(dir.path(), RecordingInjector::new(), clock).await;
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(10, vec![9]).await;
    assert_eq!(sync[0].status, Status::Deferred, "handed back, not typed");
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn purged_seq_at_or_below_watermark_is_never_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(8).await;
    for seq in 1..=3 {
        phone.scan(seq, "A").await;
        assert_eq!(phone.final_ack(seq).await, (Status::Typed, None));
    }
    pc.wait_for_log_rows().await;
    let (_inj, clock) = pc.stop().await;
    // 31 days later the PC starts and purges.
    clock.fetch_add(31 * DAY, Ordering::SeqCst);
    let pc = Pc::start_with(dir.path(), RecordingInjector::new(), clock).await;
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(4, vec![2]).await;
    assert_eq!(
        (sync[0].status, sync[0].reason),
        (Status::Uncertain, Some(Reason::Purged))
    );
    // A very late retransmission of an old seq is never typed.
    phone.scan(2, "A").await;
    assert_eq!(
        phone.final_ack(2).await,
        (Status::Uncertain, Some(Reason::Purged))
    );
    assert_eq!(pc.calls(), 0);
    // New seqs still work.
    phone.scan(4, "B").await;
    assert_eq!(phone.final_ack(4).await, (Status::Typed, None));
}

#[tokio::test]
async fn unsafe_conditions_defer_without_typing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(9).await;

    pc.inj.with(|s| s.locked = true);
    phone.scan(1, "A").await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::ScreenLocked))
    );
    pc.inj.with(|s| s.locked = false);

    pc.inj.with(|s| s.secure_input = true);
    phone.scan(5, "E").await;
    assert_eq!(
        phone.final_ack(5).await,
        (Status::Deferred, Some(Reason::SecureInput))
    );
    pc.inj.with(|s| s.secure_input = false);

    pc.handle.set_self_focused(true);
    phone.scan(2, "B").await;
    assert_eq!(
        phone.final_ack(2).await,
        (Status::Deferred, Some(Reason::SelfFocused))
    );
    pc.handle.set_self_focused(false);

    pc.inj.with(|s| s.modifiers_held = true);
    phone.scan(3, "C").await;
    assert_eq!(
        phone.final_ack(3).await,
        (Status::Deferred, Some(Reason::ModifiersHeld))
    );
    pc.inj.with(|s| s.modifiers_held = false);

    pc.handle.send(Command::SetPaused(true));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    phone.scan(4, "D").await;
    assert_eq!(
        phone.final_ack(4).await,
        (Status::Deferred, Some(Reason::Paused))
    );
    assert_eq!(pc.calls(), 0, "nothing was typed while unsafe");

    // A deferred scan was guaranteed untyped, so delivering it again types it exactly once.
    pc.handle.send(Command::SetPaused(false));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Enter>");
}

#[tokio::test]
async fn pausing_during_the_modifier_wait_hands_back_the_scan_before_typing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.modifiers_held = true);
    phone.scan(1, "A").await;
    pc.wait_for_modifier_check().await;

    pc.handle.send(Command::SetPaused(true));
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::Paused))
    );
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn cancelling_by_seq_during_the_modifier_wait_hands_back_the_scan_before_typing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.modifiers_held = true);
    phone.scan(1, "A").await;
    pc.wait_for_modifier_check().await;

    phone
        .send(&bb_core::msg::PhoneMsg::Cancel {
            seq: Some(1),
            release: None,
        })
        .await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::ReleaseCancelled))
    );
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn invalid_codes_are_rejected_not_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(10).await;
    phone.scan(1, "\u{0}\u{1}").await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Rejected, Some(Reason::Binary))
    );
    phone.scan(2, &"9".repeat(600)).await;
    assert_eq!(
        phone.final_ack(2).await,
        (Status::Rejected, Some(Reason::TooLong))
    );
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn cancel_before_typing_is_final() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(11).await;
    pc.handle.send(Command::SetPaused(true));
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await.0, Status::Deferred);
    phone
        .send(&bb_core::msg::PhoneMsg::Cancel {
            seq: Some(1),
            release: None,
        })
        .await;
    assert_eq!(phone.final_ack(1).await, (Status::Cancelled, None));
    pc.handle.send(Command::SetPaused(false));
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Cancelled, None));
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn two_phones_never_interleave_and_keep_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(12).await;
    let mut b = pc.paired_phone(13).await;
    for i in 1..=5u64 {
        a.scan(i, &format!("A{i}")).await;
        b.scan(i, &format!("B{i}")).await;
    }
    let typed: Vec<_> = (1..=5u64).map(|i| (i, Status::Typed)).collect();
    assert_eq!(a.finals(5).await, typed, "per-phone order is preserved");
    assert_eq!(b.finals(5).await, typed);
    let calls = pc.inj.with(|s| s.calls.clone());
    assert_eq!(
        calls.len(),
        10,
        "one injector call per scan: scans are atomic"
    );
    let text = pc.typed();
    let pos = |s: &str| text.find(&format!("{s}<Enter>")).unwrap();
    for i in 1..5 {
        assert!(pos(&format!("A{i}")) < pos(&format!("A{}", i + 1)));
        assert!(pos(&format!("B{i}")) < pos(&format!("B{}", i + 1)));
    }
}

#[tokio::test]
async fn revoked_phone_cannot_connect_and_its_ledger_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(14).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await.0, Status::Typed);
    let id = DeviceId::of(phone.key.public());
    pc.handle.send(Command::Revoke(id));
    match phone.recv().await {
        Some(bb_core::msg::PcMsg::Error { code, .. }) => assert_eq!(code, "revoked"),
        other => panic!("expected revoked error, got {other:?}"),
    }
    let mut again = common::Phone::connect(pc.addr(), &phone.key, phone.pc_public).await;
    match again.recv().await {
        Some(bb_core::msg::PcMsg::Error { code, .. }) => assert_eq!(code, "not_paired"),
        other => panic!("expected not_paired, got {other:?}"),
    }
    assert_eq!(pc.calls(), 1);
}

#[tokio::test]
async fn pairing_again_with_the_same_key_starts_a_fresh_seq_space() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(10).await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Enter>");

    // The same phone key pairs again: the phone starts over at seq 1, so the old ledger
    // rows must not answer for the new seqs.
    let code = pc.open_pairing().await;
    let mut again = Phone::pair(pc.addr(), &phone.key, &code).await.unwrap();
    again.hello(1, vec![]).await;
    again.scan(1, "B").await;
    assert_eq!(again.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    assert_eq!(pc.calls(), 2);
}

#[tokio::test]
async fn pairing_again_with_the_same_key_clears_the_purge_watermark() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(11).await;
    for seq in 1..=3 {
        phone.scan(seq, "A").await;
        assert_eq!(phone.final_ack(seq).await, (Status::Typed, None));
    }
    pc.wait_for_log_rows().await;
    let (inj, clock) = pc.stop().await;
    // 31 days later the PC starts and purges: the watermark is now 3.
    clock.fetch_add(31 * DAY, Ordering::SeqCst);
    let pc = Pc::start_with(dir.path(), inj, clock).await;

    let code = pc.open_pairing().await;
    let mut again = Phone::pair(pc.addr(), &phone.key, &code).await.unwrap();
    again.hello(1, vec![]).await;
    again.scan(2, "B").await;
    assert_eq!(again.final_ack(2).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Enter>A<Enter>A<Enter>B<Enter>");
}

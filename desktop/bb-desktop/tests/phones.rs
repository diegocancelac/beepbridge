//! Several phones at once (SPEC §6.7): one global FIFO, one seq space and one set of
//! releases per phone, and nothing a phone does touches another phone's scans.

mod common;

use std::time::Duration;

use bb_core::ident::DeviceId;
use bb_core::msg::{PcMsg, Reason, Status};
use bb_desktop::Command;
use common::*;

async fn settle() {
    tokio::time::sleep(Duration::from_millis(600)).await;
}

/// Sends `codes` as one release and waits for its countdown.
async fn release(phone: &mut Phone, first_seq: u64, id: &str, codes: &[&str]) {
    for (i, c) in codes.iter().enumerate() {
        phone.scan_in(first_seq + i as u64, c, id).await;
    }
    phone.countdown().await;
}

/// Reads until `n` scans have a final or deferred answer.
async fn answers(phone: &mut Phone, n: usize) -> Vec<(u64, Status, Option<Reason>)> {
    let mut out = Vec::new();
    while out.len() < n {
        let a = phone.ack().await;
        if a.status.is_final() || a.status == Status::Deferred {
            out.push((a.seq, a.status, a.reason));
        }
    }
    out
}

#[tokio::test]
async fn live_scans_of_two_phones_are_typed_while_a_third_counts_down_then_its_block_follows() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    let mut c = pc.paired_phone(3).await;

    release(&mut c, 1, "backlog", &["C1", "C2"]).await;
    a.scan(1, "A1").await;
    b.scan(1, "B1").await;
    a.scan(2, "A2").await;
    assert_eq!(
        a.finals(2).await,
        vec![(1, Status::Typed), (2, Status::Typed)]
    );
    assert_eq!(b.finals(1).await, vec![(1, Status::Typed)]);
    let live = pc.typed();
    assert!(
        !live.contains("C1"),
        "the countdown holds only its own scans: {live}"
    );
    assert!(live.contains("A1<Enter>") && live.contains("B1<Enter>") && live.contains("A2<Enter>"));

    pc.advance(5_100);
    assert_eq!(
        c.finals(2).await,
        vec![(1, Status::Typed), (2, Status::Typed)]
    );
    let text = pc.typed();
    assert!(
        text.ends_with("C1<Enter>C2<Enter>"),
        "the block is contiguous: {text}"
    );
    assert_eq!(pc.calls(), 5, "one injector call per scan, none shared");
    pc.stop().await;
}

#[tokio::test]
async fn two_phones_may_use_the_same_seq_and_the_same_release_id() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;

    release(&mut a, 1, "same", &["A1", "A2"]).await;
    pc.advance(2_000);
    release(&mut b, 1, "same", &["B1", "B2"]).await;
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(
        snap.releases.len(),
        2,
        "one countdown per phone, not one shared by ID"
    );

    // The first phone's countdown ends first, so its block is typed first.
    pc.advance(3_100);
    assert_eq!(
        a.finals(2).await,
        vec![(1, Status::Typed), (2, Status::Typed)]
    );
    pc.advance(2_100);
    assert_eq!(
        b.finals(2).await,
        vec![(1, Status::Typed), (2, Status::Typed)]
    );
    assert_eq!(pc.typed(), "A1<Enter>A2<Enter>B1<Enter>B2<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn cancelling_one_phones_release_leaves_the_other_phones_alone() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    release(&mut a, 1, "r", &["A1"]).await;
    release(&mut b, 1, "r", &["B1"]).await;

    a.send(&bb_core::msg::PhoneMsg::Cancel {
        seq: None,
        release: Some("r".into()),
    })
    .await;
    assert_eq!(
        answers(&mut a, 1).await,
        vec![(1, Status::Deferred, Some(Reason::ReleaseCancelled))]
    );
    pc.advance(5_100);
    assert_eq!(b.finals(1).await, vec![(1, Status::Typed)]);
    assert_eq!(pc.typed(), "B1<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn revoking_a_phone_during_its_countdown_types_nothing_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    release(&mut a, 1, "r", &["A1", "A2"]).await;
    release(&mut b, 1, "r", &["B1"]).await;

    pc.handle
        .send(Command::Revoke(DeviceId::of(a.key.public())));
    // Whatever the PC says about its scans on the way out, it ends with `revoked`.
    loop {
        match a.recv().await {
            Some(PcMsg::Error { code, .. }) => {
                assert_eq!(code, "revoked");
                break;
            }
            Some(PcMsg::Ack(x)) => assert_ne!(x.status, Status::Typed, "nothing of it is typed"),
            other => panic!("expected revoked, got {other:?}"),
        }
    }
    pc.advance(5_100);
    assert_eq!(b.finals(1).await, vec![(1, Status::Typed)]);
    settle().await;
    assert_eq!(
        pc.typed(),
        "B1<Enter>",
        "nothing of the revoked phone is typed"
    );
    assert_eq!(pc.handle.snapshot().await.unwrap().releases.len(), 0);
    pc.stop().await;
}

#[tokio::test]
async fn a_newer_connection_of_the_same_phone_hands_back_its_countdown() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut old = pc.paired_phone(1).await;
    release(&mut old, 1, "r", &["A1", "A2"]).await;

    // The phone reconnects before the old connection is noticed as dead.
    let mut fresh = Phone::connect(pc.addr(), &old.key, old.pc_public).await;
    let sync = fresh.hello(3, vec![1, 2]).await;
    assert!(
        sync.iter()
            .all(|i| i.status == Status::Deferred && i.reason == Some(Reason::ReleaseCancelled)),
        "{sync:?}"
    );
    pc.advance(6_000);
    settle().await;
    assert_eq!(pc.typed(), "", "the new session never asked for it");
    pc.stop().await;
}

#[tokio::test]
async fn the_queue_limit_is_shared_by_all_phones() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    for seq in 1..=150u64 {
        a.scan_in(seq, &format!("A{seq}"), "big").await;
    }
    // The hub reads each phone's connection on its own, so wait until it has taken them all.
    let mut taken = 0;
    while taken < 150 {
        match a.recv().await {
            Some(PcMsg::Ack(x)) if x.status == Status::Received => taken += 1,
            Some(PcMsg::Countdown { .. }) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    for seq in 1..=60u64 {
        b.scan_in(seq, &format!("B{seq}"), "big").await;
    }
    let mut received = 0;
    let mut full = Vec::new();
    while received + full.len() < 60 {
        match b.recv().await {
            Some(PcMsg::Ack(x)) if x.status == Status::Received => received += 1,
            Some(PcMsg::Ack(x)) => full.push((x.seq, x.status, x.reason)),
            Some(PcMsg::Countdown { .. }) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(received, 50, "200 minus the 150 of the other phone");
    assert_eq!(full.len(), 10);
    assert!(
        full.iter()
            .all(|f| f.1 == Status::Deferred && f.2 == Some(Reason::QueueFull))
    );
    pc.stop().await;
}

#[tokio::test]
async fn the_window_names_the_phone_of_every_scan_and_of_every_countdown() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    pc.handle.send(Command::RenameDevice(
        DeviceId::of(a.key.public()),
        "Alpha".into(),
    ));
    pc.handle.send(Command::RenameDevice(
        DeviceId::of(b.key.public()),
        "Beta".into(),
    ));
    settle().await;

    a.scan(1, "A1").await;
    assert_eq!(a.finals(1).await, vec![(1, Status::Typed)]);
    release(&mut b, 1, "r", &["B1", "B2"]).await;
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(
        snap.recent
            .iter()
            .map(|s| s.phone.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha"]
    );
    assert_eq!(snap.releases.len(), 1);
    assert_eq!(snap.releases[0].phone, "Beta");
    assert_eq!(snap.releases[0].count, 2);
    assert_eq!(snap.phones.iter().filter(|p| p.connected).count(), 2);
    pc.stop().await;
}

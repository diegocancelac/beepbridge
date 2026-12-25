//! A PC that slept wakes up with whatever it held still to be typed, into whatever window is in
//! front by then (SPEC §6.6 rule 8). Nothing of it is typed.
//!
//! "The PC slept" is the fake clock moving on by more than the idle timeout at once.

mod common;

use std::time::Duration;

use bb_core::msg::{PcMsg, PhoneMsg, Reason, Scan, Status};
use bb_core::profile::{Profile, Token};
use common::*;

const ASLEEP: i64 = 25_000;

async fn settle() {
    tokio::time::sleep(Duration::from_millis(600)).await;
}

/// What the PC has on `seq`, asked by the phone after connecting again.
async fn sync_of(pc: &Pc, phone: &mut Phone, seq: u64) -> (Status, Option<Reason>) {
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(seq + 1, vec![seq]).await;
    assert_eq!(sync[0].seq, seq);
    (sync[0].status, sync[0].reason)
}

/// Reads until the PC closes the connection; returns the answers that came before.
async fn until_closed(phone: &mut Phone) -> Vec<(u64, Status, Option<Reason>)> {
    let mut answers = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(m) = phone.recv().await {
            if let PcMsg::Ack(a) = m
                && (a.status.is_final() || a.status == Status::Deferred)
            {
                answers.push((a.seq, a.status, a.reason));
            }
        }
    })
    .await
    .expect("the PC closes the connection");
    answers.sort_by_key(|a| a.0);
    answers
}

fn handed_back(seqs: &[u64]) -> Vec<(u64, Status, Option<Reason>)> {
    seqs.iter()
        .map(|&seq| (seq, Status::Deferred, Some(Reason::FocusChanged)))
        .collect()
}

#[tokio::test]
async fn a_scan_that_arrives_after_the_pc_slept_is_not_processed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    pc.advance(ASLEEP);
    phone.scan(1, "A").await;
    settle().await;
    assert_eq!(pc.typed(), "");
    assert_eq!(until_closed(&mut phone).await, vec![]);
    assert_eq!(sync_of(&pc, &mut phone, 1).await.0, Status::Unknown);
    pc.stop().await;
}

/// The connection looks for itself, whatever the rest of the core has seen: here the clock
/// moves on while the core is running.
#[tokio::test]
async fn a_frame_after_too_long_without_one_is_not_processed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    for _ in 0..2 {
        pc.advance(10_000);
        settle().await;
    }
    phone.scan(1, "A").await;
    settle().await;
    assert_eq!(pc.typed(), "");
    assert_eq!(until_closed(&mut phone).await, vec![]);
    pc.stop().await;
}

#[tokio::test]
async fn sleeping_through_a_countdown_hands_the_release_back_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;

    pc.advance(ASLEEP);
    settle().await;
    assert_eq!(pc.typed(), "");
    assert_eq!(until_closed(&mut phone).await, handed_back(&[1, 2]));
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());

    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(3, vec![1, 2]).await;
    for item in sync {
        assert_eq!(
            (item.status, item.reason),
            (Status::Deferred, Some(Reason::FocusChanged))
        );
    }
    phone.scan_in(3, "C", "r-1").await;
    assert_eq!(answers(&mut phone, 1).await, handed_back(&[3]));
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());

    release(&mut phone, 4, "r-2", &["D"]).await;
    pc.advance(5_100);
    assert_eq!(answers(&mut phone, 1).await, vec![(4, Status::Typed, None)]);
    assert_eq!(pc.typed(), "D<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn live_scans_waiting_their_turn_go_back_after_a_sleep() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // The first one waits for a key to be released, with two behind it.
    pc.inj.with(|s| s.modifiers_held = true);
    for seq in 1..=3 {
        phone.scan(seq, "A").await;
    }
    for _ in 0..3 {
        assert_eq!(phone.ack().await.status, Status::Received);
    }
    pc.wait_for_modifier_check().await;

    pc.advance(ASLEEP);
    settle().await;
    pc.inj.with(|s| s.modifiers_held = false);
    settle().await;
    assert_eq!(pc.typed(), "");
    // The one the typing thread held is settled when it lets go of it, after the connection
    // was dropped: `sync` tells.
    assert_eq!(until_closed(&mut phone).await, handed_back(&[2, 3]));
    assert_eq!(
        sync_of(&pc, &mut phone, 1).await,
        (Status::Deferred, Some(Reason::FocusChanged))
    );
    pc.stop().await;
}

/// The ledger already says `typing` while the delay of the profile is waited out, but no key
/// has gone out.
#[tokio::test]
async fn a_scan_that_has_not_typed_its_first_key_is_stopped_too() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    let profile = Profile {
        id: String::new(),
        name: "Slow".into(),
        before: vec![Token::Delay { delay_ms: 1_500 }],
        ..Profile::builtin_default()
    };
    let id = pc.handle.save_profile(profile).await.unwrap();
    phone
        .send(&PhoneMsg::Scan(Scan {
            seq: 1,
            code: "A".into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: id,
            fields: Default::default(),
            release: None,
        }))
        .await;
    assert_eq!(phone.ack().await.status, Status::Received);
    settle().await;

    pc.advance(ASLEEP);
    assert_eq!(until_closed(&mut phone).await, vec![]);
    // Past the delay of the profile, when the first key would have gone out.
    settle().await;
    settle().await;
    assert_eq!(pc.typed(), "");
    assert_eq!(
        sync_of(&pc, &mut phone, 1).await,
        (Status::Deferred, Some(Reason::FocusChanged))
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_clock_set_back_hands_back_instead_of_typing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;

    pc.advance(-3_600_000);
    assert_eq!(until_closed(&mut phone).await, handed_back(&[1]));
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

#[tokio::test]
async fn a_profile_test_counting_down_is_not_typed_after_a_sleep() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    pc.handle
        .test_profile("default".into(), "123".into())
        .await
        .unwrap();

    pc.advance(ASLEEP);
    settle().await;
    assert_eq!(pc.typed(), "");
    let test = pc.handle.snapshot().await.unwrap().profile_test.unwrap();
    assert_eq!(
        (test.state, test.reason),
        ("refused", Some(Reason::FocusChanged))
    );
    pc.stop().await;
}

#[tokio::test]
async fn without_a_jump_nothing_changes() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    // As long without a frame as is allowed, twice.
    pc.advance(14_000);
    settle().await;
    phone.send(&PhoneMsg::Ping { n: 1 }).await;
    assert_eq!(phone.recv().await, Some(PcMsg::Pong { n: 1 }));
    pc.advance(14_000);
    settle().await;
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));

    release(&mut phone, 2, "r-1", &["B"]).await;
    pc.advance(5_100);
    assert_eq!(answers(&mut phone, 1).await, vec![(2, Status::Typed, None)]);
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    pc.stop().await;
}

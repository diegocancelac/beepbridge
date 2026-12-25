//! A release the PC handed back stays handed back (SPEC §6.6 rule 5): whatever still arrives
//! with its ID is deferred for the same reason, with no countdown and nothing typed.
//!
//! The ledger is slow, so the scans of a release go in one by one and everything else happens
//! while the rest are still on their way. That blocks the thread the core runs on, hence the
//! multi-threaded runtime.

mod common;

use std::sync::Arc;
use std::time::Duration;

use bb_core::msg::{PcMsg, PhoneMsg, Reason, Status};
use bb_desktop::Command;
use bb_inject::recording::RecordingInjector;
use common::*;

const SCANS: u64 = 200;

async fn slow_pc(dir: &std::path::Path) -> Pc {
    Pc::start_config(dir, RecordingInjector::new(), start_clock(), |c| {
        c.ledger_hook = Some(Arc::new(|| std::thread::sleep(Duration::from_millis(5))));
    })
    .await
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(600)).await;
}

async fn send(phone: &mut Phone, seqs: std::ops::RangeInclusive<u64>, release: &str) {
    for seq in seqs {
        phone.scan_in(seq, &format!("C{seq:03}"), release).await;
    }
}

/// Reads until `n` scans have been accepted.
async fn accepted(phone: &mut Phone, n: usize) {
    let mut seen = 0;
    while seen < n {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status == Status::Received => seen += 1,
            Some(PcMsg::Countdown { .. }) => {}
            other => panic!("expected received, got {other:?}"),
        }
    }
}

/// Reads until every one of [`SCANS`] is handed back for `reason`. No countdown may be
/// announced once the first one is.
async fn all_handed_back(phone: &mut Phone, reason: Reason) {
    let mut back = Vec::new();
    while back.len() < SCANS as usize {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status == Status::Received => {}
            Some(PcMsg::Ack(a)) => {
                assert_eq!((a.status, a.reason), (Status::Deferred, Some(reason)));
                back.push(a.seq);
            }
            // The one of the release before it was handed back.
            Some(PcMsg::Countdown { .. }) if back.is_empty() => {}
            other => panic!("after {} handed back, got {other:?}", back.len()),
        }
    }
    back.sort_unstable();
    assert_eq!(back, (1..=SCANS).collect::<Vec<_>>());
}

/// The countdown that would have run is over: nothing was typed and nothing still waits.
async fn nothing_comes_later(pc: &Pc) {
    pc.advance(6_000);
    settle().await;
    let snapshot = pc.handle.snapshot().await.unwrap();
    assert!(snapshot.releases.is_empty(), "no countdown is left");
    assert_eq!(snapshot.queue, 0);
    assert_eq!(pc.typed(), "");
}

/// The banner of the window and the tray menu send the same command.
#[tokio::test(flavor = "multi_thread")]
async fn cancelling_on_the_pc_part_way_hands_back_the_rest_as_it_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let pc = slow_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    send(&mut phone, 1..=SCANS, "r-1").await;
    accepted(&mut phone, 50).await;
    pc.handle.send(Command::CancelReleases);

    all_handed_back(&mut phone, Reason::ReleaseCancelled).await;
    nothing_comes_later(&pc).await;
    pc.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancelling_on_the_phone_part_way_hands_back_what_follows() {
    let dir = tempfile::tempdir().unwrap();
    let pc = slow_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    send(&mut phone, 1..=SCANS / 2, "r-1").await;
    phone
        .send(&PhoneMsg::Cancel {
            seq: None,
            release: Some("r-1".into()),
        })
        .await;
    send(&mut phone, SCANS / 2 + 1..=SCANS, "r-1").await;

    all_handed_back(&mut phone, Reason::ReleaseCancelled).await;
    nothing_comes_later(&pc).await;
    pc.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_part_way_hands_back_what_follows_it_even_after_resuming() {
    let dir = tempfile::tempdir().unwrap();
    let pc = slow_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    send(&mut phone, 1..=SCANS, "r-1").await;
    accepted(&mut phone, 50).await;
    pc.handle.send(Command::SetPaused(true));
    // The first one handed back shows the pause is in; the rest are still on their way.
    loop {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status == Status::Deferred => {
                assert_eq!(a.reason, Some(Reason::Paused));
                break;
            }
            Some(PcMsg::Ack(_) | PcMsg::Countdown { .. }) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    pc.handle.send(Command::SetPaused(false));

    let mut back = 1;
    while back < SCANS {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status == Status::Received => {}
            Some(PcMsg::Ack(a)) => {
                assert_eq!(
                    (a.status, a.reason),
                    (Status::Deferred, Some(Reason::Paused))
                );
                back += 1;
            }
            other => panic!("after {back} handed back, got {other:?}"),
        }
    }
    nothing_comes_later(&pc).await;
    pc.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_window_hands_back_the_scans_still_arriving() {
    let dir = tempfile::tempdir().unwrap();
    let pc = slow_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // The user clicks another window once the second scan of the block is being typed.
    pc.inj.with(|s| {
        s.switch_focus_after_keys = Some((7, Some(("win-2".into(), "Terminal".into()))));
    });

    send(&mut phone, 1..=SCANS, "r-1").await;
    accepted(&mut phone, 20).await;
    pc.advance(5_100);

    let mut outcomes = std::collections::BTreeMap::new();
    while outcomes.len() < SCANS as usize {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status.is_final() || a.status == Status::Deferred => {
                outcomes.insert(a.seq, (a.status, a.reason));
            }
            // The scans that arrive between the launch and the change of window count down
            // again, as after any release that is going well.
            Some(PcMsg::Ack(_) | PcMsg::Countdown { .. }) => {}
            None => panic!(
                "only {} of {SCANS} answered: the rest wait behind a new countdown",
                outcomes.len()
            ),
            other => panic!("unexpected {other:?}"),
        }
    }
    let typed_after = pc.typed();
    assert_eq!(outcomes[&1], (Status::Typed, None));
    assert_eq!(
        outcomes[&2],
        (Status::Uncertain, Some(Reason::FocusChanged))
    );
    for seq in 3..=SCANS {
        assert_eq!(
            outcomes[&seq],
            (Status::Deferred, Some(Reason::FocusChanged)),
            "seq {seq}"
        );
    }
    pc.advance(6_000);
    settle().await;
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());
    assert_eq!(pc.typed(), typed_after);
    assert_eq!(typed_after, "C001<Enter>C0");
    pc.stop().await;
}

#[tokio::test]
async fn a_scan_joining_a_cancelled_release_is_handed_back_and_the_next_release_works() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    pc.handle.send(Command::CancelReleases);
    answers(&mut phone, 2).await;

    // The phone has not heard of the cancel yet when it reads this one.
    phone.scan_in(3, "C", "r-1").await;
    assert_eq!(
        answers(&mut phone, 1).await,
        vec![(3, Status::Deferred, Some(Reason::ReleaseCancelled))]
    );
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());

    release(&mut phone, 4, "r-2", &["D", "E"]).await;
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 2).await,
        vec![(4, Status::Typed, None), (5, Status::Typed, None)]
    );
    assert_eq!(pc.typed(), "D<Enter>E<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn a_release_refused_when_its_countdown_ends_stays_refused_after_unlocking() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    pc.inj.with(|s| s.locked = true);
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 1).await,
        vec![(1, Status::Deferred, Some(Reason::ScreenLocked))]
    );
    pc.inj.with(|s| s.locked = false);

    phone.scan_in(2, "B", "r-1").await;
    assert_eq!(
        answers(&mut phone, 1).await,
        vec![(2, Status::Deferred, Some(Reason::ScreenLocked))]
    );
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

/// A release that was typed to the end is not remembered: more of it counts down again.
#[tokio::test]
async fn more_of_a_release_that_ended_well_counts_down_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    pc.advance(5_100);
    answers(&mut phone, 1).await;

    release(&mut phone, 2, "r-1", &["B"]).await;
    pc.advance(5_100);
    assert_eq!(answers(&mut phone, 1).await, vec![(2, Status::Typed, None)]);
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    pc.stop().await;
}

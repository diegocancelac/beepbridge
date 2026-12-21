//! Backlog release (SPEC §6.6 rules 5–7): countdown, focus watch, cancel, hand back.
//!
//! The clock is fake, so a countdown "ends" when a test moves it; the hub looks at it every
//! 250 ms of real time.

mod common;

use std::time::Duration;

use bb_core::msg::{PcMsg, PhoneMsg, Reason, Status};
use bb_desktop::Command;
use bb_inject::{BackendKind, recording::RecordingInjector};
use common::*;

async fn settle() {
    tokio::time::sleep(Duration::from_millis(600)).await;
}

/// Sends `codes` as one release and waits for the countdown, which proves they were accepted.
async fn release(phone: &mut Phone, first_seq: u64, id: &str, codes: &[&str]) -> Option<String> {
    for (i, c) in codes.iter().enumerate() {
        phone.scan_in(first_seq + i as u64, c, id).await;
    }
    let (seconds, target, acks) = phone.countdown().await;
    assert_eq!(seconds, 5, "the default countdown is 5 s");
    assert!(acks.iter().all(|a| a.status == Status::Received));
    // The countdown can arrive before the `received` of the last scans: read them all, so no
    // later step sees one of them out of turn.
    let mut received = acks.len();
    while received < codes.len() {
        let a = phone.ack().await;
        assert_eq!(a.status, Status::Received);
        received += 1;
    }
    target
}

/// Reads until `n` scans have a final or deferred answer; returns `(seq, status, reason)`.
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
async fn nothing_is_typed_until_the_countdown_is_over_then_the_block_is_typed_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    let target = release(&mut phone, 1, "r-1", &["A", "B", "C"]).await;
    assert_eq!(target.as_deref(), Some("Recording"));
    pc.advance(4_000);
    settle().await;
    assert_eq!(pc.typed(), "", "one second before the end nothing is typed");
    assert_eq!(pc.handle.snapshot().await.unwrap().releases.len(), 1);

    pc.advance(1_100);
    let done = answers(&mut phone, 3).await;
    assert_eq!(
        done,
        vec![
            (1, Status::Typed, None),
            (2, Status::Typed, None),
            (3, Status::Typed, None)
        ]
    );
    assert_eq!(pc.typed(), "A<Enter>B<Enter>C<Enter>");
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());
    pc.stop().await;
}

#[tokio::test]
async fn the_countdown_is_the_one_in_settings() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    let mut settings = pc.handle.snapshot().await.unwrap().settings;
    settings.backlog_countdown_s = 3;
    pc.handle.send(Command::UpdateSettings(Box::new(settings)));
    settle().await;

    phone.scan_in(1, "A", "r-1").await;
    let (seconds, _, _) = phone.countdown().await;
    assert_eq!(seconds, 3);
    pc.advance(3_100);
    assert_eq!(answers(&mut phone, 1).await[0].1, Status::Typed);
    pc.stop().await;
}

#[tokio::test]
async fn the_target_follows_the_window_in_focus_and_the_scans_go_where_the_focus_ends() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    assert_eq!(
        release(&mut phone, 1, "r-1", &["A", "B"]).await.as_deref(),
        Some("Recording")
    );
    // The user clicks another window during the countdown.
    pc.inj
        .with(|s| s.focus = Some(("win-2".into(), "Inventory.xlsx - Excel".into())));
    let (seconds, target, _) = phone.countdown().await;
    assert_eq!(target.as_deref(), Some("Inventory.xlsx - Excel"));
    assert!(seconds <= 5);
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(
        snap.releases[0].target.as_deref(),
        Some("Inventory.xlsx - Excel")
    );

    // The countdown ends with that window in focus: it is where they are typed.
    pc.advance(5_100);
    let done = answers(&mut phone, 2).await;
    assert!(done.iter().all(|d| d.1 == Status::Typed), "{done:?}");
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn a_window_that_does_not_change_is_not_announced_again() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    // Two seconds pass with the same window in focus: no further countdown message.
    settle().await;
    settle().await;
    pc.advance(5_100);
    let done = answers(&mut phone, 1).await;
    assert_eq!(done[0].1, Status::Typed, "only acks followed, no countdown");
    pc.stop().await;
}

#[tokio::test]
async fn the_phone_cancels_a_release_and_gets_every_scan_back_to_send_again() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B", "C"]).await;

    phone
        .send(&PhoneMsg::Cancel {
            seq: None,
            release: Some("r-1".into()),
        })
        .await;
    let back = answers(&mut phone, 3).await;
    assert_eq!(
        back,
        vec![
            (1, Status::Deferred, Some(Reason::ReleaseCancelled)),
            (2, Status::Deferred, Some(Reason::ReleaseCancelled)),
            (3, Status::Deferred, Some(Reason::ReleaseCancelled)),
        ]
    );
    pc.advance(6_000);
    settle().await;
    assert_eq!(pc.typed(), "", "a cancelled release never types");
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());

    // The same seqs can be sent again (they were handed back, not final) and now go live.
    phone.scan(1, "A").await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "A<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn cancelling_one_release_leaves_the_others_alone() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    release(&mut phone, 2, "r-2", &["B"]).await;
    phone
        .send(&PhoneMsg::Cancel {
            seq: None,
            release: Some("r-1".into()),
        })
        .await;
    assert_eq!(
        answers(&mut phone, 1).await[0].2,
        Some(Reason::ReleaseCancelled)
    );
    pc.advance(5_500);
    let done = answers(&mut phone, 1).await;
    assert_eq!(done[0].0, 2);
    assert_eq!(pc.typed(), "B<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn the_pc_can_cancel_the_countdown_too() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    pc.handle.send(Command::CancelReleases);
    let back = answers(&mut phone, 2).await;
    assert!(
        back.iter()
            .all(|b| b.1 == Status::Deferred && b.2 == Some(Reason::ReleaseCancelled))
    );
    pc.advance(6_000);
    settle().await;
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

#[tokio::test]
async fn cancelling_a_release_during_the_modifier_wait_hands_back_the_whole_block() {
    for from_pc in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let pc = Pc::start(dir.path()).await;
        let mut phone = pc.paired_phone(1).await;
        release(&mut phone, 1, "r-1", &["A", "B"]).await;
        pc.inj.with(|s| s.modifiers_held = true);
        pc.advance(5_100);
        pc.wait_for_modifier_check().await;

        if from_pc {
            pc.handle.send(Command::CancelReleases);
        } else {
            phone
                .send(&PhoneMsg::Cancel {
                    seq: None,
                    release: Some("r-1".into()),
                })
                .await;
        }
        let mut back = answers(&mut phone, 2).await;
        back.sort_by_key(|a| a.0);
        assert_eq!(
            back,
            vec![
                (1, Status::Deferred, Some(Reason::ReleaseCancelled)),
                (2, Status::Deferred, Some(Reason::ReleaseCancelled)),
            ]
        );
        assert_eq!(pc.calls(), 0);
    }
}

#[tokio::test]
async fn a_scan_cancelled_by_seq_leaves_the_rest_of_the_release_to_type() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B", "C"]).await;
    phone
        .send(&PhoneMsg::Cancel {
            seq: Some(2),
            release: None,
        })
        .await;
    assert_eq!(
        answers(&mut phone, 1).await[0],
        (2, Status::Cancelled, None)
    );
    pc.advance(5_100);
    let done = answers(&mut phone, 2).await;
    assert_eq!(done.iter().map(|d| d.0).collect::<Vec<_>>(), vec![1, 3]);
    assert_eq!(pc.typed(), "A<Enter>C<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn a_window_change_while_typing_stops_the_release_and_hands_back_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B", "C", "D"]).await;
    // After the second scan the user (or the application) moves to another window.
    pc.inj
        .with(|s| s.switch_focus_after_keys = Some((4, Some(("win-9".into(), "Other".into())))));
    pc.advance(5_100);

    let done = answers(&mut phone, 4).await;
    assert_eq!(done[0], (1, Status::Typed, None));
    assert_eq!(done[1], (2, Status::Typed, None));
    assert_eq!(done[2], (3, Status::Deferred, Some(Reason::FocusChanged)));
    assert_eq!(done[3], (4, Status::Deferred, Some(Reason::FocusChanged)));
    assert_eq!(
        pc.typed(),
        "A<Enter>B<Enter>",
        "nothing went to the new window"
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_window_change_does_not_stop_scans_of_another_phone() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;
    release(&mut a, 1, "r-1", &["A", "B"]).await;
    pc.inj
        .with(|s| s.switch_focus_after_keys = Some((2, Some(("win-9".into(), "Other".into())))));
    pc.advance(5_100);
    let done = answers(&mut a, 2).await;
    assert_eq!(done[0].1, Status::Typed);
    assert_eq!(done[1], (2, Status::Deferred, Some(Reason::FocusChanged)));

    // Live scans have no expected window: they type wherever the focus is.
    b.scan(1, "LIVE").await;
    assert_eq!(b.final_ack(1).await, (Status::Typed, None));
    pc.stop().await;
}

#[tokio::test]
async fn pausing_during_the_countdown_hands_everything_back() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    pc.handle.send(Command::SetPaused(true));
    let back = answers(&mut phone, 2).await;
    assert!(
        back.iter()
            .all(|b| b.1 == Status::Deferred && b.2 == Some(Reason::Paused)),
        "{back:?}"
    );
    pc.advance(6_000);
    settle().await;
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

#[tokio::test]
async fn a_screen_locked_when_the_countdown_ends_types_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B", "C"]).await;
    pc.inj.with(|s| s.locked = true);
    pc.advance(5_100);
    let back = answers(&mut phone, 3).await;
    assert!(
        back.iter()
            .all(|b| b.1 == Status::Deferred && b.2 == Some(Reason::ScreenLocked)),
        "{back:?}"
    );
    assert_eq!(pc.typed(), "");
    assert_eq!(pc.calls(), 0);
    pc.stop().await;
}

#[tokio::test]
async fn the_pc_in_another_state_at_the_end_hands_back_with_that_reason() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    pc.inj.with(|s| s.self_focused = true);
    pc.advance(5_100);
    let back = answers(&mut phone, 1).await;
    assert_eq!(back[0], (1, Status::Deferred, Some(Reason::SelfFocused)));
    pc.stop().await;
}

#[tokio::test]
async fn a_phone_that_drops_during_the_countdown_gets_its_scans_back_on_return() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    phone.reconnect(pc.addr()).await;
    settle().await;
    pc.advance(6_000);
    settle().await;
    assert_eq!(pc.typed(), "", "the phone was gone: nothing is typed");

    let sync = phone.hello(3, vec![1, 2]).await;
    assert!(
        sync.iter()
            .all(|i| i.status == Status::Deferred && i.reason == Some(Reason::ReleaseCancelled)),
        "{sync:?}"
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_restart_with_a_release_waiting_types_nothing_and_answers_deferred() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    let (inj, clock) = pc.stop().await;

    let pc = Pc::start_with(dir.path(), inj, clock).await;
    pc.advance(10_000);
    settle().await;
    assert_eq!(pc.typed(), "");
    phone.reconnect(pc.addr()).await;
    let sync = phone.hello(3, vec![1, 2]).await;
    assert!(
        sync.iter().all(|i| i.status == Status::Deferred),
        "{sync:?}"
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_scan_sent_again_after_it_was_typed_is_never_typed_twice() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    pc.advance(5_100);
    answers(&mut phone, 2).await;

    phone.scan_in(1, "A", "r-1").await;
    let a = phone.ack().await;
    assert_eq!((a.seq, a.status), (1, Status::Typed));
    settle().await;
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    pc.stop().await;
}

#[tokio::test]
async fn live_scans_are_not_held_by_a_countdown_and_two_releases_type_as_two_blocks() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut a = pc.paired_phone(1).await;
    let mut b = pc.paired_phone(2).await;

    release(&mut a, 1, "ra", &["A1", "A2"]).await;
    pc.advance(1_000);
    release(&mut b, 1, "rb", &["B1", "B2"]).await;
    // A live scan from phone B types now, while both countdowns run.
    b.scan(3, "LIVE").await;
    assert_eq!(b.final_ack(3).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "LIVE<Enter>");

    // Both are over: A started first, so A's block is typed first and neither is split.
    pc.advance(6_000);
    assert_eq!(answers(&mut a, 2).await.len(), 2);
    assert_eq!(answers(&mut b, 2).await.len(), 2);
    assert_eq!(
        pc.typed(),
        "LIVE<Enter>A1<Enter>A2<Enter>B1<Enter>B2<Enter>"
    );
    pc.stop().await;
}

#[tokio::test]
async fn a_release_counts_toward_the_queue_limit() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    for seq in 1..=201u64 {
        phone.scan_in(seq, &format!("C{seq}"), "big").await;
    }
    let mut full = Vec::new();
    let mut received = 0;
    // 200 are accepted (and one countdown message), the 201st goes straight back.
    while received + full.len() < 201 {
        match phone.recv().await {
            Some(PcMsg::Ack(a)) if a.status == Status::Received => received += 1,
            Some(PcMsg::Ack(a)) => full.push((a.seq, a.status, a.reason)),
            Some(PcMsg::Countdown { .. }) => {}
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(received, 200);
    assert_eq!(full, vec![(201, Status::Deferred, Some(Reason::QueueFull))]);
    pc.stop().await;
}

#[tokio::test]
async fn missing_focus_at_the_deadline_hands_back_the_whole_block_after_retrying() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;

    let before = pc.inj.with(|s| {
        s.focus = None;
        s.focus_reads
    });
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 2).await,
        vec![
            (1, Status::Deferred, Some(Reason::FocusChanged)),
            (2, Status::Deferred, Some(Reason::FocusChanged)),
        ]
    );
    assert!(pc.inj.with(|s| s.focus_reads >= before + 2));
    assert_eq!(pc.calls(), 0);
    assert!(pc.handle.snapshot().await.unwrap().releases.is_empty());
}

#[tokio::test]
async fn missing_focus_at_the_deadline_can_recover_and_guard_the_release() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;

    let before = pc.inj.with(|s| {
        s.focus = None;
        s.focus_reads
    });
    pc.advance(5_100);
    tokio::time::timeout(T, async {
        while pc.inj.with(|s| s.focus_reads == before) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("focus read at the deadline");
    pc.inj.with(|s| {
        s.focus = Some(("win-2".into(), "Recovered".into()));
        s.switch_focus_after_keys = Some((2, Some(("win-3".into(), "Other".into()))));
    });

    assert_eq!(
        answers(&mut phone, 2).await,
        vec![
            (1, Status::Typed, None),
            (2, Status::Deferred, Some(Reason::FocusChanged)),
        ]
    );
    assert_eq!(pc.typed(), "A<Enter>");
}

#[tokio::test]
async fn without_focus_information_the_countdown_is_the_only_guard() {
    // Wayland: the OS exposes no focused window, so there is no title and no focus watch.
    let dir = tempfile::tempdir().unwrap();
    let inj = RecordingInjector::default();
    inj.with(|s| s.backend = Some(BackendKind::Portal));
    let pc = Pc::start_with(dir.path(), inj, start_clock()).await;
    let mut phone = pc.paired_phone(1).await;
    let target = release(&mut phone, 1, "r-1", &["A", "B"]).await;
    assert_eq!(target, None);
    pc.advance(5_100);
    let done = answers(&mut phone, 2).await;
    assert!(done.iter().all(|d| d.1 == Status::Typed));
    pc.stop().await;
}

#[tokio::test]
async fn a_huge_window_title_fits_in_countdown_and_state_frames() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| {
        s.focus = Some(("win-2".into(), "😀".repeat(20_000)));
    });

    let target = release(&mut phone, 1, "r-1", &["A"]).await;
    assert_eq!(target, Some("😀".repeat(1024)));
    let target = tokio::time::timeout(T, async {
        loop {
            let frame = phone.io.read().await.unwrap().expect("session stays open");
            let plain = phone.t.decrypt(&frame).unwrap();
            if let bb_core::msg::Decoded::Msg(PcMsg::State(state)) =
                PcMsg::decode(&plain, Some(bb_core::msg::PROTOCOL_VERSION)).unwrap()
                && let Some(target) = state.target
            {
                break target;
            }
        }
    })
    .await
    .expect("state with the focused target");
    assert_eq!(target, "😀".repeat(1024));

    pc.advance(5_100);
    assert_eq!(answers(&mut phone, 1).await, vec![(1, Status::Typed, None)]);
}

#[tokio::test]
async fn the_state_shows_the_target_only_while_a_countdown_runs() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A"]).await;
    // The phone is told where the scans would go, through the state message too.
    let mut saw = None;
    for _ in 0..40 {
        let frame = tokio::time::timeout(Duration::from_millis(200), phone.io.read()).await;
        let Ok(Ok(Some(f))) = frame else { continue };
        let plain = phone.t.decrypt(&f).unwrap();
        if let Ok(bb_core::msg::Decoded::Msg(PcMsg::State(s))) =
            PcMsg::decode(&plain, Some(bb_core::msg::PROTOCOL_VERSION))
            && s.target.is_some()
        {
            saw = s.target;
            break;
        }
    }
    assert_eq!(saw.as_deref(), Some("Recording"));
    pc.advance(5_100);
    answers(&mut phone, 1).await;
    pc.stop().await;
}

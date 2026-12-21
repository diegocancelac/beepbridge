//! The focused window changes or becomes unreadable while a scan is being typed (SPEC §7).
//!
//! The recording injector types keystroke by keystroke and moves the focus after a chosen
//! one, as a user clicking another window would.

mod common;

use std::time::Duration;

use bb_core::msg::{Reason, Status};
use bb_inject::recording::FocusBlip;
use common::*;

/// 80 characters, as in the report that led here.
const LONG: &str =
    "01234567890123456789012345678901234567890123456789012345678901234567890123456789";

type Window = Option<(String, String)>;

fn other() -> Window {
    Some(("win-9".into(), "Terminal".into()))
}

/// Moves the focus once `keys` more characters and keys have been typed.
fn switch_after(pc: &Pc, keys: usize, to: Window) {
    pc.inj
        .with(|s| s.switch_focus_after_keys = Some((s.keys + keys, to)));
}

/// (a) and (c) on a released block: typing stops dead, without the rest of the code or the
/// Enter that follows it.
async fn a_release_is_cut_off(to: Window) {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &[LONG, "B", "C"]).await;
    switch_after(&pc, 30, to);
    pc.advance(5_100);

    assert_eq!(
        answers(&mut phone, 3).await,
        vec![
            (1, Status::Uncertain, Some(Reason::FocusChanged)),
            (2, Status::Deferred, Some(Reason::FocusChanged)),
            (3, Status::Deferred, Some(Reason::FocusChanged)),
        ]
    );
    assert_eq!(pc.typed(), LONG[..30], "no rest of the code and no Enter");

    // The cut off scan is final: sending it again never types it again.
    phone.scan_in(1, LONG, "r-1").await;
    let again = phone.ack().await;
    assert_eq!((again.seq, again.status), (1, Status::Uncertain));
    assert_eq!(pc.typed(), LONG[..30]);
    pc.stop().await;
}

#[tokio::test]
async fn a_window_change_in_the_middle_of_a_released_scan_stops_it() {
    a_release_is_cut_off(other()).await;
}

#[tokio::test]
async fn an_unreadable_focus_in_the_middle_of_a_released_scan_stops_it() {
    a_release_is_cut_off(None).await;
}

#[tokio::test]
async fn the_enter_is_not_pressed_when_the_window_changes_after_the_last_character() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    switch_after(&pc, LONG.len(), other());
    phone.scan(1, LONG).await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Uncertain, Some(Reason::FocusChanged))
    );
    assert_eq!(pc.typed(), LONG, "the whole code but no Enter");
    pc.stop().await;
}

/// (a) and (c) on a direct scan, with more direct scans waiting behind it: in burst mode
/// they would otherwise go to the new window, Enter included.
async fn a_direct_scan_is_cut_off(to: Window) {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // A held modifier keeps the first scan waiting while the other two queue behind it.
    pc.inj.with(|s| s.modifiers_held = true);
    phone.scan(1, LONG).await;
    pc.wait_for_modifier_check().await;
    phone.scan(2, "B").await;
    phone.scan(3, "C").await;
    let mut received = 0;
    while received < 3 {
        assert_eq!(phone.ack().await.status, Status::Received);
        received += 1;
    }
    switch_after(&pc, 30, to);
    pc.inj.with(|s| s.modifiers_held = false);

    assert_eq!(
        answers(&mut phone, 3).await,
        vec![
            (1, Status::Uncertain, Some(Reason::FocusChanged)),
            (2, Status::Deferred, Some(Reason::FocusChanged)),
            (3, Status::Deferred, Some(Reason::FocusChanged)),
        ]
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(pc.typed(), LONG[..30]);
    pc.stop().await;
}

#[tokio::test]
async fn a_window_change_stops_a_direct_scan_and_hands_back_the_ones_behind_it() {
    a_direct_scan_is_cut_off(other()).await;
}

#[tokio::test]
async fn an_unreadable_focus_stops_a_direct_scan_and_hands_back_the_ones_behind_it() {
    a_direct_scan_is_cut_off(None).await;
}

/// (b) The window changes after the scan was recorded as `typing` and before its first
/// character: nothing was typed, so it is handed back and can be sent again.
#[tokio::test]
async fn a_window_change_before_the_first_character_defers_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // The first read picks the window to type into; the focus moves right after it.
    pc.inj
        .with(|s| s.switch_focus_after_reads = Some((s.focus_reads + 1, other())));
    phone.scan(1, LONG).await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::FocusChanged))
    );
    assert_eq!(pc.typed(), "");

    phone.scan(1, LONG).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), format!("{LONG}<Enter>"));
    pc.stop().await;
}

#[tokio::test]
async fn an_unreadable_focus_when_a_direct_scan_starts_defers_it() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    pc.inj.with(|s| s.focus = None);
    phone.scan(1, "A").await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Deferred, Some(Reason::FocusChanged))
    );
    assert_eq!(pc.calls(), 0);
    pc.stop().await;
}

/// Makes the next reads of the focus, once `keys` more have been typed, show `shows`. Three
/// reads are well within the time a scan waits for its window.
fn blip_after(pc: &Pc, keys: usize, shows: Window) {
    pc.inj.with(|s| {
        s.focus_blip = Some(FocusBlip {
            after_keys: s.keys + keys,
            reads: 3,
            shows,
        });
    });
}

/// A direct scan and then a release block, each with a passing blip after `keys` of it: both
/// are typed whole, once and in order.
async fn a_blip_is_waited_out(keys: usize, shows: Window) {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;

    blip_after(&pc, keys, shows.clone());
    phone.scan(1, LONG).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert!(pc.inj.with(|s| s.focus_blip.is_none()), "the blip was read");
    assert_eq!(pc.typed(), format!("{LONG}<Enter>"));

    release(&mut phone, 2, "r-1", &[LONG, "B"]).await;
    // The countdown reads the focus too: place the blip after a key still to be typed.
    blip_after(&pc, keys.max(1), shows);
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 2).await,
        vec![(2, Status::Typed, None), (3, Status::Typed, None)]
    );
    assert!(pc.inj.with(|s| s.focus_blip.is_none()), "the blip was read");
    assert_eq!(pc.typed(), format!("{LONG}<Enter>{LONG}<Enter>B<Enter>"));
    assert_eq!(pc.calls(), 3, "each scan typed once");
    pc.stop().await;
}

#[tokio::test]
async fn an_empty_read_in_the_middle_of_a_scan_is_waited_out() {
    a_blip_is_waited_out(30, None).await;
}

#[tokio::test]
async fn an_empty_read_when_a_scan_starts_is_waited_out() {
    a_blip_is_waited_out(0, None).await;
}

#[tokio::test]
async fn another_window_that_gives_the_focus_back_is_waited_out() {
    a_blip_is_waited_out(30, other()).await;
}

#[tokio::test]
async fn an_empty_read_between_two_scans_of_a_release_is_waited_out() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &["A", "B"]).await;
    blip_after(&pc, 2, None);
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 2).await,
        vec![(1, Status::Typed, None), (2, Status::Typed, None)]
    );
    assert_eq!(pc.typed(), "A<Enter>B<Enter>");
    pc.stop().await;
}

/// (d) With the same window in focus all along, everything is typed as before.
#[tokio::test]
async fn without_a_focus_change_direct_and_released_scans_are_typed_whole() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    phone.scan(1, LONG).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    release(&mut phone, 2, "r-1", &[LONG, "B"]).await;
    pc.advance(5_100);
    assert_eq!(
        answers(&mut phone, 2).await,
        vec![(2, Status::Typed, None), (3, Status::Typed, None)]
    );
    assert_eq!(pc.typed(), format!("{LONG}<Enter>{LONG}<Enter>B<Enter>"));
    assert_eq!(pc.calls(), 3, "one call per scan");
    pc.stop().await;
}

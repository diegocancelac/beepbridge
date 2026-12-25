//! The screen locks while a scan is being typed on a backend without a focus watch (the
//! Wayland portal and `uinput`, SPEC §7).

mod common;

use std::time::Duration;

use bb_core::msg::{Reason, Status};
use bb_inject::BackendKind;
use bb_inject::recording::RecordingInjector;
use common::*;

const LONG: &str =
    "01234567890123456789012345678901234567890123456789012345678901234567890123456789";

async fn portal_pc(dir: &std::path::Path) -> Pc {
    let inj = RecordingInjector::new();
    inj.with(|s| {
        s.backend = Some(BackendKind::Portal);
        // Such a backend has no window to report.
        s.focus = None;
    });
    Pc::start_with(dir, inj, start_clock()).await
}

/// Locks the screen once five more characters are out, at 10 ms each.
fn lock_soon(pc: &Pc) {
    pc.inj.with(|s| {
        s.key_time = Duration::from_millis(10);
        s.lock_after_keys = Some(s.keys + 5);
    });
}

const ANSWERS: [(u64, Status, Option<Reason>); 3] = [
    // Part of it is out: never typed again by itself.
    (1, Status::Uncertain, Some(Reason::FocusChanged)),
    // Nothing of these is: they say why.
    (2, Status::Deferred, Some(Reason::ScreenLocked)),
    (3, Status::Deferred, Some(Reason::ScreenLocked)),
];

/// What was typed: the start of the code, without its end or the Enter.
fn assert_cut_off(pc: &Pc) -> String {
    let typed = pc.typed();
    assert!(typed.len() >= 5 && typed.len() < 30, "{typed}");
    assert_eq!(typed, LONG[..typed.len()]);
    typed
}

#[tokio::test]
async fn a_lock_in_the_middle_of_a_released_scan_stops_the_release() {
    let dir = tempfile::tempdir().unwrap();
    let pc = portal_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    release(&mut phone, 1, "r-1", &[LONG, "B", "C"]).await;
    lock_soon(&pc);
    pc.advance(5_100);
    assert_eq!(answers(&mut phone, 3).await, ANSWERS);
    let typed = assert_cut_off(&pc);

    // Final, also once unlocked: sending it again never types it again.
    pc.inj.with(|s| s.locked = false);
    phone.scan_in(1, LONG, "r-1").await;
    let again = phone.ack().await;
    assert_eq!((again.seq, again.status), (1, Status::Uncertain));
    assert_eq!(pc.typed(), typed);
    pc.stop().await;
}

#[tokio::test]
async fn a_lock_stops_a_direct_scan_and_hands_back_the_ones_behind_it() {
    let dir = tempfile::tempdir().unwrap();
    let pc = portal_pc(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // A held modifier keeps the first scan waiting while the other two queue behind it.
    pc.inj.with(|s| s.modifiers_held = true);
    phone.scan(1, LONG).await;
    pc.wait_for_modifier_check().await;
    phone.scan(2, "B").await;
    phone.scan(3, "C").await;
    for _ in 0..3 {
        assert_eq!(phone.ack().await.status, Status::Received);
    }
    lock_soon(&pc);
    pc.inj.with(|s| s.modifiers_held = false);
    assert_eq!(answers(&mut phone, 3).await, ANSWERS);
    assert_cut_off(&pc);
    pc.stop().await;
}

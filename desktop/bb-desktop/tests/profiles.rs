//! Profiles on the PC (SPEC §8): edited on the PC, pushed to phones, followed by typing.

mod common;

use bb_core::msg::{Reason, Status};
use bb_core::profile::{DEFAULT_PROFILE_ID, Profile, Token};
use bb_desktop::Command;
use bb_desktop::profiles::ProfileError;
use common::*;

fn text(t: &str) -> Token {
    Token::Text { text: t.into() }
}

fn key(k: &str) -> Token {
    Token::Key {
        key: k.into(),
        mods: vec![],
    }
}

fn inventory() -> Profile {
    Profile {
        id: String::new(),
        name: "Inventory".into(),
        before: vec![text("LOT-"), key("Tab")],
        after: vec![key("Tab")],
        ..Profile::builtin_default()
    }
}

async fn scan_with(phone: &mut Phone, seq: u64, code: &str, profile: &str) {
    use bb_core::msg::{PhoneMsg, Scan};
    phone
        .send(&PhoneMsg::Scan(Scan {
            seq,
            code: code.into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: profile.into(),
            fields: Default::default(),
            release: None,
        }))
        .await;
}

#[tokio::test]
async fn a_connected_phone_gets_the_new_set_without_reconnecting() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(1).await;
    // The hello of the harness announces rev 0, so the initial set was pushed already.
    let (rev0, items) = phone.profiles_after(0).await;
    assert_eq!(items.len(), 1);

    let id = pc.handle.save_profile(inventory()).await.unwrap();
    let (rev1, items) = phone.profiles_after(rev0).await;
    assert!(rev1 > rev0);
    assert!(items.iter().any(|p| p.id == id && p.name == "Inventory"));

    pc.handle.delete_profile(id.clone()).await.unwrap();
    let (rev2, items) = phone.profiles_after(rev1).await;
    assert!(rev2 > rev1);
    assert!(items.iter().all(|p| p.id != id));
}

#[tokio::test]
async fn typing_follows_the_edited_profile() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(2).await;
    let id = pc.handle.save_profile(inventory()).await.unwrap();
    scan_with(&mut phone, 1, "123", &id).await;
    assert_eq!(phone.final_ack(1).await, (Status::Typed, None));
    assert_eq!(pc.typed(), "LOT-<Tab>123<Tab>");

    // Edit the same profile: the next scan uses the new version.
    let mut p = inventory();
    p.id = id.clone();
    p.before = vec![text("B-")];
    p.after = vec![key("Enter")];
    pc.handle.save_profile(p).await.unwrap();
    scan_with(&mut phone, 2, "456", &id).await;
    assert_eq!(phone.final_ack(2).await, (Status::Typed, None));
    assert!(pc.typed().ends_with("B-456<Enter>"));
}

#[tokio::test]
async fn a_scan_for_a_deleted_profile_is_rejected_not_typed() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(3).await;
    let id = pc.handle.save_profile(inventory()).await.unwrap();
    pc.handle.delete_profile(id.clone()).await.unwrap();
    scan_with(&mut phone, 1, "123", &id).await;
    assert_eq!(
        phone.final_ack(1).await,
        (Status::Rejected, Some(Reason::ProfileMissing))
    );
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn profiles_survive_a_restart_and_the_phone_is_told_the_revision() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let id = pc.handle.save_profile(inventory()).await.unwrap();
    let rev = pc.handle.snapshot().await.unwrap().profiles.rev;
    let (inj, clock) = pc.stop().await;

    let pc = Pc::start_with(dir.path(), inj, clock).await;
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(snap.profiles.rev, rev);
    assert!(snap.profiles.get(&id).is_some());
    assert!(snap.profiles.get(DEFAULT_PROFILE_ID).is_some());
}

#[tokio::test]
async fn invalid_profiles_are_refused_and_change_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let rev = pc.handle.snapshot().await.unwrap().profiles.rev;
    let mut bad = inventory();
    bad.after = vec![key("Hyper")];
    assert!(matches!(
        pc.handle.save_profile(bad).await,
        Err(ProfileError::Invalid(_))
    ));
    let mut newline = inventory();
    newline.before = vec![text("a\nb")];
    assert!(matches!(
        pc.handle.save_profile(newline).await,
        Err(ProfileError::Invalid(_))
    ));
    assert_eq!(
        pc.handle.delete_profile(DEFAULT_PROFILE_ID.into()).await,
        Err(ProfileError::DefaultUndeletable)
    );
    assert_eq!(pc.handle.snapshot().await.unwrap().profiles.rev, rev);
}

#[tokio::test]
async fn export_then_import_restores_the_profiles() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let id = pc.handle.save_profile(inventory()).await.unwrap();
    let exported = serde_json::to_string(&pc.handle.snapshot().await.unwrap().profiles).unwrap();
    pc.handle.delete_profile(id.clone()).await.unwrap();
    assert!(
        pc.handle
            .snapshot()
            .await
            .unwrap()
            .profiles
            .get(&id)
            .is_none()
    );
    pc.handle.import_profiles(exported).await.unwrap();
    assert!(
        pc.handle
            .snapshot()
            .await
            .unwrap()
            .profiles
            .get(&id)
            .is_some()
    );
}

#[tokio::test]
async fn the_test_types_after_the_delay_through_the_same_safety_checks() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let id = pc.handle.save_profile(inventory()).await.unwrap();
    pc.handle
        .test_profile(id.clone(), "999".into())
        .await
        .unwrap();
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(snap.profile_test.as_ref().unwrap().state, "waiting");
    assert_eq!(pc.calls(), 0, "nothing is typed before the delay is over");

    // Not yet: 4 s later it is still waiting.
    pc.clock
        .fetch_add(4_000, std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(1_200)).await;
    assert_eq!(pc.calls(), 0);

    pc.clock
        .fetch_add(1_500, std::sync::atomic::Ordering::SeqCst);
    wait_until(|| pc.calls() == 1).await;
    assert_eq!(pc.typed(), "LOT-<Tab>999<Tab>");
    let snap = pc.handle.snapshot().await.unwrap();
    assert!(snap.recent.is_empty(), "a test is not a scan");

    // With the BeepBridge window focused the same test is refused and types nothing.
    pc.inj.with(|s| s.self_focused = true);
    pc.handle.test_profile(id, "1".into()).await.unwrap();
    pc.clock
        .fetch_add(6_000, std::sync::atomic::Ordering::SeqCst);
    let until = std::time::Instant::now() + T;
    while std::time::Instant::now() < until {
        let v = pc.handle.snapshot().await.unwrap().profile_test;
        if v.as_ref().is_some_and(|v| v.state == "refused") {
            assert_eq!(v.unwrap().reason, Some(Reason::SelfFocused));
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let v = pc.handle.snapshot().await.unwrap().profile_test.unwrap();
    assert_eq!(v.state, "refused");
    assert_eq!(pc.calls(), 1);
}

#[tokio::test]
async fn a_test_cannot_start_while_typing_is_paused_or_the_code_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    pc.handle.send(Command::SetPaused(true));
    let r = pc
        .handle
        .test_profile(DEFAULT_PROFILE_ID.into(), "1".into())
        .await;
    assert_eq!(r, Err(ProfileError::CannotTest("paused".into())));
    pc.handle.send(Command::SetPaused(false));
    let r = pc
        .handle
        .test_profile(DEFAULT_PROFILE_ID.into(), "\u{0}".into())
        .await;
    assert!(matches!(r, Err(ProfileError::CannotTest(_))));
    assert_eq!(
        pc.handle.test_profile("nope".into(), "1".into()).await,
        Err(ProfileError::NotFound)
    );
}

async fn wait_until(f: impl Fn() -> bool) {
    tokio::time::timeout(T, async {
        while !f() {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("condition not met in time");
}

/// Waits for the editor's "Test in 5 s" to end and returns how.
async fn test_result(pc: &Pc) -> (&'static str, Option<Reason>) {
    tokio::time::timeout(T, async {
        loop {
            let test = pc.handle.snapshot().await.unwrap().profile_test;
            match test {
                Some(t) if !matches!(t.state, "waiting" | "typing") => return (t.state, t.reason),
                _ => tokio::time::sleep(std::time::Duration::from_millis(10)).await,
            }
        }
    })
    .await
    .expect("the profile test ends")
}

#[tokio::test]
async fn pausing_stops_a_profile_test_that_waits_for_a_modifier() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    pc.inj.with(|s| s.modifiers_held = true);
    pc.handle
        .test_profile(DEFAULT_PROFILE_ID.into(), "123".into())
        .await
        .unwrap();
    pc.advance(5_100);
    pc.wait_for_modifier_check().await;

    pc.handle.send(Command::SetPaused(true));
    pc.handle.snapshot().await.unwrap();
    pc.inj.with(|s| s.modifiers_held = false);

    assert_eq!(test_result(&pc).await, ("refused", Some(Reason::Paused)));
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

#[tokio::test]
async fn pausing_stops_a_profile_test_that_has_not_typed_its_first_key() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut slow = inventory();
    slow.before = vec![Token::Delay { delay_ms: 2_000 }];
    let id = pc.handle.save_profile(slow).await.unwrap();
    let reads = pc.inj.with(|s| s.focus_reads);
    pc.handle.test_profile(id, "123".into()).await.unwrap();
    pc.advance(5_100);
    // The window to type into is read, and then the profile waits.
    tokio::time::timeout(T, async {
        while pc.inj.with(|s| s.focus_reads) == reads {
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("the test reached its delay");

    pc.handle.send(Command::SetPaused(true));

    assert_eq!(test_result(&pc).await, ("refused", Some(Reason::Paused)));
    assert_eq!(pc.typed(), "");
    pc.stop().await;
}

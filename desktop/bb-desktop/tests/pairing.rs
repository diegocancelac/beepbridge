//! Pairing window rules (SPEC §5.2) over real TCP.

mod common;

use bb_core::ident::StaticKey;
use bb_core::intro::{Intro, Mode};
use bb_core::msg::{PcMsg, Version};
use bb_core::rng::SharedRng;
use bb_desktop::Command;
use bb_desktop::conn::HANDSHAKE_TIMEOUT;
use bb_desktop::net::FramedStream;
use common::*;

fn key(seed: u64) -> StaticKey {
    StaticKey::generate(&SharedRng::deterministic_for_tests(seed))
}

fn wrong(code: &str) -> String {
    let n: u32 = code.parse().unwrap();
    format!("{:06}", (n + 1) % 1_000_000)
}

#[tokio::test]
async fn pairing_registers_the_phone_and_confirms_with_welcome() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let code = pc.open_pairing().await;
    let k = key(1);
    let mut phone = Phone::pair(pc.addr(), &k, &code).await.unwrap();
    phone.hello(1, vec![]).await;
    let w = phone.welcome.clone().unwrap();
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(w.name, snap.name);
    assert!(snap.pairing.is_none(), "a success closes the window");
    assert!(snap.pairing_result.unwrap().starts_with("paired:"));
    assert_eq!(snap.phones.len(), 1);
    assert_eq!(snap.phones[0].fingerprint, k.device_id().fingerprint());
    assert!(snap.phones[0].connected);
    // The pinned PC key from pairing opens later sessions.
    let mut again = Phone::connect(pc.addr(), &k, phone.pc_public).await;
    again.hello(1, vec![]).await;
}

#[tokio::test]
async fn wrong_code_fails_and_three_failures_close_the_window() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let code = pc.open_pairing().await;
    for i in 0..3 {
        let r = Phone::pair(pc.addr(), &key(10 + i), &wrong(&code)).await;
        // The phone completes its side but the PC never confirms: no welcome can arrive.
        if let Ok(mut p) = r {
            p.hello_v(bb_core::msg::PROTOCOL_VERSION, 1, vec![]).await;
            assert!(
                p.recv().await.is_none(),
                "a wrong code never gets a welcome"
            );
        }
    }
    let snap = pc.handle.snapshot().await.unwrap();
    assert!(snap.pairing.is_none());
    assert_eq!(snap.pairing_result.as_deref(), Some("too_many_attempts"));
    assert!(snap.phones.is_empty());
    // Even the right code is refused now.
    assert!(Phone::pair(pc.addr(), &key(20), &code).await.is_err());
}

#[tokio::test]
async fn no_pairing_without_an_open_window() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    assert!(Phone::pair(pc.addr(), &key(1), "123456").await.is_err());
    let code = pc.open_pairing().await;
    pc.handle.send(Command::ClosePairing);
    assert!(Phone::pair(pc.addr(), &key(1), &code).await.is_err());
}

#[tokio::test]
async fn pairing_window_expires_after_five_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let code = pc.open_pairing().await;
    pc.clock
        .fetch_add(5 * 60 * 1000 + 1, std::sync::atomic::Ordering::SeqCst);
    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    assert!(Phone::pair(pc.addr(), &key(1), &code).await.is_err());
    let snap = pc.handle.snapshot().await.unwrap();
    assert_eq!(snap.pairing_result.as_deref(), Some("expired"));
}

#[tokio::test]
async fn unpaired_key_is_told_not_paired() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let snap_key = {
        // Learn the PC public key through a real pairing with another phone.
        let p = pc.paired_phone(30).await;
        p.pc_public
    };
    let mut stranger = Phone::connect(pc.addr(), &key(31), snap_key).await;
    match stranger.recv().await {
        Some(PcMsg::Error { code, .. }) => assert_eq!(code, "not_paired"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn different_major_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(40).await;
    phone.reconnect(pc.addr()).await;
    phone
        .hello_v(Version { major: 2, minor: 0 }, 1, vec![])
        .await;
    match phone.recv().await {
        Some(PcMsg::Error { code, .. }) => assert_eq!(code, "version"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn messages_before_hello_close_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(41).await;
    phone.reconnect(pc.addr()).await;
    phone.scan(1, "A").await;
    match phone.recv().await {
        Some(PcMsg::Error { code, .. }) => assert_eq!(code, "protocol"),
        other => panic!("{other:?}"),
    }
    assert_eq!(pc.calls(), 0);
}

#[tokio::test]
async fn ping_gets_pong() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let mut phone = pc.paired_phone(42).await;
    phone.send(&bb_core::msg::PhoneMsg::Ping { n: 77 }).await;
    match phone.recv().await {
        Some(PcMsg::Pong { n }) => assert_eq!(n, 77),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_stalled_pairing_connection_frees_the_window_when_the_handshake_times_out() {
    let dir = tempfile::tempdir().unwrap();
    let pc = Pc::start(dir.path()).await;
    let code = pc.open_pairing().await;

    // A client takes the pairing slot and then goes silent.
    let mut stalled = FramedStream::new(tokio::net::TcpStream::connect(pc.addr()).await.unwrap());
    stalled
        .write(&Intro::new(Mode::Pair).encode())
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(
        Phone::pair(pc.addr(), &key(50), &code).await.is_err(),
        "the slot is taken while the stalled client is connected"
    );

    // Once the handshake times out the slot is free again for the right phone.
    tokio::time::sleep(HANDSHAKE_TIMEOUT).await;
    let mut phone = Phone::pair(pc.addr(), &key(51), &code)
        .await
        .expect("the window is usable again");
    phone.hello(1, vec![]).await;
    let snap = pc.handle.snapshot().await.unwrap();
    assert!(snap.pairing_result.unwrap().starts_with("paired:"));
}

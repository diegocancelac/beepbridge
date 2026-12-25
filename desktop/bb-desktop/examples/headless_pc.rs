//! A desktop core without a window, typing into a recording injector. Used by the phone
//! app's end-to-end test (mobile/test/e2e_test.dart) and handy for manual protocol work.
//!
//! Prints `READY <port>`, then answers one command per line on stdin:
//! `pair` → `CODE <6 digits>`, `typed` → `TYPED <JSON string>`, `lock` / `unlock`
//! (screen lock refusal), `profile <JSON>` (save one profile → `PROFILE <id>` or
//! `PROFILE_ERROR <code>`), `delete-profile <id>` (→ `DELETED` or `PROFILE_ERROR <code>`),
//! `countdown <3-15>` (backlog countdown in seconds → `COUNTDOWN`), `cancel-releases` (the
//! tray's "Cancel scheduled typing" → `CANCELLED`), `quit`.

use std::io::BufRead;

use bb_core::rng::SharedRng;
use bb_desktop::store::Dirs;
use bb_desktop::{Command, Config};
use bb_inject::recording::RecordingInjector;

#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn main() {
    let dir = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::env::temp_dir().join(format!("bb-headless-{}", std::process::id()))
        });
    std::fs::create_dir_all(&dir).expect("state folder");
    let inj = RecordingInjector::new();
    let handle = bb_desktop::start(Config {
        dirs: Dirs::in_dir(&dir),
        injector: Box::new(inj.clone()),
        rng: SharedRng::os(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        bind: Some("127.0.0.1:0".parse().unwrap()),
        mdns: Some(false),
        clock: None,
        system_language: "en".into(),
        offset: None,
        log: Default::default(),
        ledger_hook: None,
    })
    .await
    .expect("desktop core starts");
    println!("READY {}", handle.local_addr.port());

    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    while let Some(line) = rx.recv().await {
        if let Some(json) = line.strip_prefix("profile ") {
            match serde_json::from_str::<bb_core::profile::Profile>(json) {
                Ok(p) => match handle.save_profile(p).await {
                    Ok(id) => println!("PROFILE {id}"),
                    Err(e) => println!("PROFILE_ERROR {}", e.code()),
                },
                Err(_) => println!("PROFILE_ERROR import_format"),
            }
            continue;
        }
        if let Some(id) = line.strip_prefix("delete-profile ") {
            match handle.delete_profile(id.trim().to_string()).await {
                Ok(()) => println!("DELETED"),
                Err(e) => println!("PROFILE_ERROR {}", e.code()),
            }
            continue;
        }
        if let Some(n) = line.strip_prefix("countdown ") {
            if let (Some(mut s), Ok(n)) = (
                handle.snapshot().await.map(|s| s.settings),
                n.trim().parse::<u32>(),
            ) {
                s.backlog_countdown_s = n;
                handle.send(Command::UpdateSettings(Box::new(s)));
                // The snapshot below only answers after the hub handled the command.
                let _ = handle.snapshot().await;
                println!("COUNTDOWN");
            }
            continue;
        }
        match line.trim() {
            "cancel-releases" => {
                handle.send(Command::CancelReleases);
                let _ = handle.snapshot().await;
                println!("CANCELLED");
            }
            "pair" => {
                handle.send(Command::OpenPairing);
                let code = handle
                    .snapshot()
                    .await
                    .and_then(|s| s.pairing)
                    .map(|p| p.code)
                    .unwrap_or_default();
                println!("CODE {code}");
            }
            "typed" => {
                let t = inj.with(|r| r.typed_text());
                println!("TYPED {}", serde_json::to_string(&t).unwrap());
            }
            "lock" => inj.with(|r| r.locked = true),
            "unlock" => inj.with(|r| r.locked = false),
            "quit" | "" => break,
            other => eprintln!("unknown command {other}"),
        }
    }
    handle.shutdown().await;
}

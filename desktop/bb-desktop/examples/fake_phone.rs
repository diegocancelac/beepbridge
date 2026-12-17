//! A command-line phone for manual testing of the desktop app without a real phone.
//!
//! ```text
//! cargo run -p bb-desktop --example fake_phone -- pair 'beepbridge://pair?v=1&a=…'
//! cargo run -p bb-desktop --example fake_phone -- scan 8412345678905 HELLO
//! cargo run -p bb-desktop --example fake_phone -- release A B C
//! cargo run -p bb-desktop --example fake_phone -- release --cancel-after 2 A B C
//! ```
//!
//! `release` sends the codes as one backlog release: the PC counts down, shows where they
//! would go and types them as a block. With `--cancel-after N` the phone cancels the release
//! after N seconds, which must leave everything untyped.
//!
//! State (key, PC key, address, next seq) is kept in `fake-phone.json` in the current folder
//! or in the file named by `BB_FAKE_PHONE`.

use std::net::SocketAddr;
use std::time::Duration;

use bb_core::ident::{StaticKey, from_hex, to_hex};
use bb_core::intro::{Intro, Mode};
use bb_core::msg::{Decoded, Hello, PROTOCOL_VERSION, PcMsg, PhoneMsg, Scan};
use bb_core::noise::{PeerInfo, Transport};
use bb_core::pair_uri::PairUri;
use bb_core::pairing::PhonePairing;
use bb_core::rng::SharedRng;
use bb_core::session::PhoneSession;
use bb_desktop::net::FramedStream;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;

const T: Duration = Duration::from_secs(10);

#[derive(Serialize, Deserialize)]
struct State {
    secret: String,
    pc_public: String,
    addr: SocketAddr,
    next_seq: u64,
}

fn state_path() -> std::path::PathBuf {
    std::env::var_os("BB_FAKE_PHONE")
        .map(Into::into)
        .unwrap_or_else(|| "fake-phone.json".into())
}

fn now_rfc3339() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    bb_core::time::rfc3339_utc(ms)
}

async fn recv(io: &mut FramedStream, t: &mut Transport) -> PcMsg {
    let f = io.read_within(T).await.expect("frame from the PC");
    let p = t.decrypt(&f).expect("decrypt");
    match PcMsg::decode(&p, Some(PROTOCOL_VERSION)).expect("valid message") {
        Decoded::Msg(m) => m,
        Decoded::Ignored(t) => panic!("unknown message {t}"),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rng = SharedRng::os();
    match args.first().map(String::as_str) {
        Some("pair") => {
            let uri = PairUri::parse(args.get(1).expect("pairing link")).expect("valid link");
            let key = StaticKey::generate(&rng);
            let mut last_err = None;
            for ip in &uri.addrs {
                let addr = SocketAddr::new(*ip, uri.port);
                let Ok(s) = TcpStream::connect(addr).await else {
                    last_err = Some(format!("cannot connect to {addr}"));
                    continue;
                };
                let mut io = FramedStream::new(s);
                io.write(&Intro::new(Mode::Pair).encode()).await.unwrap();
                let info = PeerInfo {
                    name: "Fake phone".into(),
                    platform: "cli".into(),
                    app: env!("CARGO_PKG_VERSION").into(),
                };
                let (mut p, a) = PhonePairing::start(&uri.code, &key, info, &rng);
                io.write(&a).await.unwrap();
                let paired = loop {
                    let f = io.read_within(T).await.expect("pairing reply");
                    let step = p.read(&f).expect("pairing step");
                    if let Some(out) = step.send {
                        io.write(&out).await.unwrap();
                    }
                    if let Some(d) = step.done {
                        break d;
                    }
                };
                let mut t = paired.transport;
                let hello = PhoneMsg::Hello(Hello {
                    v: PROTOCOL_VERSION,
                    app: env!("CARGO_PKG_VERSION").into(),
                    name: "Fake phone".into(),
                    platform: "cli".into(),
                    next_seq: 1,
                    unconfirmed: vec![],
                    profiles_rev: 0,
                });
                io.write(&t.encrypt(&hello.encode()).unwrap())
                    .await
                    .unwrap();
                match recv(&mut io, &mut t).await {
                    PcMsg::Welcome(w) => println!("paired with {} ({})", w.name, w.id),
                    other => panic!("pairing not confirmed: {other:?}"),
                }
                let st = State {
                    secret: to_hex(key.secret()),
                    pc_public: to_hex(&paired.peer_public),
                    addr,
                    next_seq: 1,
                };
                std::fs::write(state_path(), serde_json::to_vec_pretty(&st).unwrap()).unwrap();
                return;
            }
            panic!("{}", last_err.unwrap_or_default());
        }
        Some("scan") => {
            let mut st: State =
                serde_json::from_slice(&std::fs::read(state_path()).expect("pair first"))
                    .expect("valid state");
            let key = StaticKey::from_secret_slice(&from_hex(&st.secret).unwrap()).unwrap();
            let pc: [u8; 32] = from_hex(&st.pc_public).unwrap().try_into().unwrap();
            let mut io = FramedStream::new(TcpStream::connect(st.addr).await.expect("connect"));
            io.write(&Intro::new(Mode::Session).encode()).await.unwrap();
            let (s, m1) = PhoneSession::start(&key, &pc, &rng).unwrap();
            io.write(&m1).await.unwrap();
            let mut t = s
                .finish(&io.read_within(T).await.unwrap())
                .expect("PC key matches");
            let hello = PhoneMsg::Hello(Hello {
                v: PROTOCOL_VERSION,
                app: env!("CARGO_PKG_VERSION").into(),
                name: "Fake phone".into(),
                platform: "cli".into(),
                next_seq: st.next_seq,
                unconfirmed: vec![],
                profiles_rev: 0,
            });
            io.write(&t.encrypt(&hello.encode()).unwrap())
                .await
                .unwrap();
            let codes = &args[1..];
            let mut pending = codes.len();
            for code in codes {
                let scan = PhoneMsg::Scan(Scan {
                    seq: st.next_seq,
                    code: code.clone(),
                    fmt: "manual".into(),
                    at: now_rfc3339(),
                    profile: "default".into(),
                    fields: Default::default(),
                    release: None,
                });
                st.next_seq += 1;
                std::fs::write(state_path(), serde_json::to_vec_pretty(&st).unwrap()).unwrap();
                io.write(&t.encrypt(&scan.encode()).unwrap()).await.unwrap();
            }
            while pending > 0 {
                match recv(&mut io, &mut t).await {
                    PcMsg::Ack(a) => {
                        println!("seq {}: {:?} {:?}", a.seq, a.status, a.reason);
                        if a.status.is_final() || a.status == bb_core::msg::Status::Deferred {
                            pending -= 1;
                        }
                    }
                    PcMsg::Error { code, msg } => panic!("PC error {code}: {msg}"),
                    other => println!("{other:?}"),
                }
            }
        }
        Some("release") => {
            let mut rest: Vec<String> = args[1..].to_vec();
            let cancel_after = if rest.first().map(String::as_str) == Some("--cancel-after") {
                let n: u64 = rest.get(1).and_then(|n| n.parse().ok()).expect("seconds");
                rest.drain(..2);
                Some(Duration::from_secs(n))
            } else {
                None
            };
            let mut st: State =
                serde_json::from_slice(&std::fs::read(state_path()).expect("pair first"))
                    .expect("valid state");
            let key = StaticKey::from_secret_slice(&from_hex(&st.secret).unwrap()).unwrap();
            let pc: [u8; 32] = from_hex(&st.pc_public).unwrap().try_into().unwrap();
            let mut io = FramedStream::new(TcpStream::connect(st.addr).await.expect("connect"));
            io.write(&Intro::new(Mode::Session).encode()).await.unwrap();
            let (s, m1) = PhoneSession::start(&key, &pc, &rng).unwrap();
            io.write(&m1).await.unwrap();
            let mut t = s
                .finish(&io.read_within(T).await.unwrap())
                .expect("PC key matches");
            let hello = PhoneMsg::Hello(Hello {
                v: PROTOCOL_VERSION,
                app: env!("CARGO_PKG_VERSION").into(),
                name: "Fake phone".into(),
                platform: "cli".into(),
                next_seq: st.next_seq,
                unconfirmed: vec![],
                profiles_rev: 0,
            });
            io.write(&t.encrypt(&hello.encode()).unwrap())
                .await
                .unwrap();
            let release = format!("fake-{}", st.next_seq);
            for code in &rest {
                let scan = PhoneMsg::Scan(Scan {
                    seq: st.next_seq,
                    code: code.clone(),
                    fmt: "manual".into(),
                    at: now_rfc3339(),
                    profile: "default".into(),
                    fields: Default::default(),
                    release: Some(release.clone()),
                });
                st.next_seq += 1;
                std::fs::write(state_path(), serde_json::to_vec_pretty(&st).unwrap()).unwrap();
                io.write(&t.encrypt(&scan.encode()).unwrap()).await.unwrap();
            }
            let mut pending = rest.len();
            let cancel_at = cancel_after.map(|d| std::time::Instant::now() + d);
            let mut cancelled = false;
            while pending > 0 {
                if let Some(at) = cancel_at
                    && !cancelled
                    && std::time::Instant::now() >= at
                {
                    let cancel = PhoneMsg::Cancel {
                        seq: None,
                        release: Some(release.clone()),
                    };
                    io.write(&t.encrypt(&cancel.encode()).unwrap())
                        .await
                        .unwrap();
                    println!("cancelled release {release}");
                    cancelled = true;
                }
                let f = match io.read_within(Duration::from_millis(500)).await {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
                    Err(e) => panic!("connection lost: {e}"),
                };
                let p = t.decrypt(&f).expect("decrypt");
                match PcMsg::decode(&p, Some(PROTOCOL_VERSION)).expect("valid message") {
                    Decoded::Msg(PcMsg::Ack(a)) => {
                        println!("seq {}: {:?} {:?}", a.seq, a.status, a.reason);
                        if a.status.is_final() || a.status == bb_core::msg::Status::Deferred {
                            pending -= 1;
                        }
                    }
                    Decoded::Msg(PcMsg::Countdown {
                        seconds, target, ..
                    }) => println!(
                        "countdown {seconds} s, target: {}",
                        target.as_deref().unwrap_or("(none)")
                    ),
                    Decoded::Msg(PcMsg::Error { code, msg }) => panic!("PC error {code}: {msg}"),
                    _ => {}
                }
            }
        }
        _ => eprintln!(
            "usage: fake_phone pair '<pairing link>' | scan <code>... | release [--cancel-after N] <code>..."
        ),
    }
}

//! Test harness: a desktop core with a recording injector and a fake phone that speaks the
//! real protocol over loopback TCP.

#![allow(dead_code)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use bb_core::ident::StaticKey;
use bb_core::intro::{Intro, Mode};
use bb_core::msg::{
    Ack, Decoded, Hello, PROTOCOL_VERSION, PcMsg, PhoneMsg, Reason, Scan, Status, SyncItem,
    Version, Welcome,
};
use bb_core::noise::{PeerInfo, Transport};
use bb_core::pairing::PhonePairing;
use bb_core::profile::Profile;
use bb_core::rng::SharedRng;
use bb_core::session::PhoneSession;
use bb_desktop::net::FramedStream;
use bb_desktop::store::Dirs;
use bb_desktop::{Command, Config, Handle};
use bb_inject::recording::RecordingInjector;
use tokio::net::TcpStream;

pub const T: Duration = Duration::from_secs(30);

pub struct Pc {
    pub handle: Handle,
    pub inj: RecordingInjector,
    pub dir: PathBuf,
    pub clock: Arc<AtomicI64>,
}

pub fn start_clock() -> Arc<AtomicI64> {
    Arc::new(AtomicI64::new(1_797_326_430_000))
}

impl Pc {
    pub async fn start(dir: &Path) -> Self {
        Self::start_with(dir, RecordingInjector::new(), start_clock()).await
    }

    pub async fn start_with(dir: &Path, inj: RecordingInjector, clock: Arc<AtomicI64>) -> Self {
        Self::start_config(dir, inj, clock, |_| {}).await
    }

    /// The same, with changes to the configuration.
    pub async fn start_config(
        dir: &Path,
        inj: RecordingInjector,
        clock: Arc<AtomicI64>,
        change: impl FnOnce(&mut Config),
    ) -> Self {
        let c = clock.clone();
        let mut config = Config {
            dirs: Dirs::in_dir(dir),
            injector: Box::new(inj.clone()),
            rng: SharedRng::os(),
            app_version: "0.1.0-test".into(),
            bind: Some("127.0.0.1:0".parse().unwrap()),
            mdns: Some(false),
            clock: Some(Arc::new(move || c.load(Ordering::SeqCst))),
            system_language: "en".into(),
            offset: None,
            log: Default::default(),
            ledger_hook: None,
        };
        change(&mut config);
        let handle = bb_desktop::start(config)
            .await
            .expect("desktop core starts");
        // Let the typing thread report availability.
        tokio::time::sleep(Duration::from_millis(50)).await;
        Self {
            handle,
            inj,
            dir: dir.to_owned(),
            clock,
        }
    }

    pub fn addr(&self) -> SocketAddr {
        self.handle.local_addr
    }

    /// The CSV rows are written after the `ack`, and the ledger entry of a row still
    /// pending is never purged.
    pub async fn wait_for_log_rows(&self) {
        tokio::time::timeout(T, async {
            while self.handle.snapshot().await.unwrap().scan_log.pending > 0 {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the pending log rows are written");
    }

    pub async fn stop(self) -> (RecordingInjector, Arc<AtomicI64>) {
        self.handle.shutdown().await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        (self.inj, self.clock)
    }

    pub async fn open_pairing(&self) -> String {
        self.handle.send(Command::OpenPairing);
        let snap = self.handle.snapshot().await.unwrap();
        snap.pairing.expect("pairing open").code
    }

    /// Moves the fake clock forward.
    pub fn advance(&self, ms: i64) {
        self.clock.fetch_add(ms, Ordering::SeqCst);
    }

    pub fn typed(&self) -> String {
        self.inj.with(|s| s.typed_text())
    }

    pub fn calls(&self) -> usize {
        self.inj.with(|s| s.calls.len())
    }

    pub async fn wait_for_modifier_check(&self) {
        tokio::time::timeout(T, async {
            while self.inj.with(|s| s.modifier_checks == 0) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("typist entered the modifier wait");
    }

    /// Pairs a new phone and returns it, already connected and greeted.
    pub async fn paired_phone(&self, seed: u64) -> Phone {
        let code = self.open_pairing().await;
        let key = StaticKey::generate(&SharedRng::deterministic_for_tests(seed));
        let mut phone = Phone::pair(self.addr(), &key, &code)
            .await
            .expect("pairing succeeds");
        phone.hello(1, vec![]).await;
        phone
    }
}

/// Sends `codes` as one release and waits for the countdown, which proves they were accepted.
pub async fn release(
    phone: &mut Phone,
    first_seq: u64,
    id: &str,
    codes: &[&str],
) -> Option<String> {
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
pub async fn answers(phone: &mut Phone, n: usize) -> Vec<(u64, Status, Option<Reason>)> {
    let mut out = Vec::new();
    while out.len() < n {
        let a = phone.ack().await;
        if a.status.is_final() || a.status == Status::Deferred {
            out.push((a.seq, a.status, a.reason));
        }
    }
    out
}

pub struct Phone {
    pub io: FramedStream,
    pub t: Transport,
    pub key: StaticKey,
    pub pc_public: [u8; 32],
    pub welcome: Option<Welcome>,
    pub pending: Vec<PcMsg>,
    /// Every `profiles` message received so far, in order.
    pub profiles_seen: Vec<(u64, Vec<Profile>)>,
}

fn info() -> PeerInfo {
    PeerInfo {
        name: "Test phone".into(),
        platform: "test".into(),
        app: "0.1.0".into(),
    }
}

impl Phone {
    pub async fn pair(addr: SocketAddr, key: &StaticKey, code: &str) -> Result<Self, String> {
        let rng = SharedRng::os();
        let mut io = FramedStream::new(TcpStream::connect(addr).await.map_err(|e| e.to_string())?);
        io.write(&Intro::new(Mode::Pair).encode()).await.unwrap();
        let (mut p, msg_a) = PhonePairing::start(code, key, info(), &rng);
        io.write(&msg_a).await.map_err(|e| e.to_string())?;
        loop {
            let frame = io.read_within(T).await.map_err(|e| e.to_string())?;
            let step = p.read(&frame).map_err(|e| e.to_string())?;
            if let Some(out) = step.send {
                io.write(&out).await.map_err(|e| e.to_string())?;
            }
            if let Some(done) = step.done {
                return Ok(Self {
                    io,
                    t: done.transport,
                    key: key.clone(),
                    pc_public: done.peer_public,
                    welcome: None,
                    pending: vec![],
                    profiles_seen: vec![],
                });
            }
        }
    }

    pub async fn connect(addr: SocketAddr, key: &StaticKey, pc_public: [u8; 32]) -> Self {
        let rng = SharedRng::os();
        let mut io = FramedStream::new(TcpStream::connect(addr).await.unwrap());
        io.write(&Intro::new(Mode::Session).encode()).await.unwrap();
        let (s, m1) = PhoneSession::start(key, &pc_public, &rng).unwrap();
        io.write(&m1).await.unwrap();
        let m2 = io.read_within(T).await.unwrap();
        let t = s.finish(&m2).unwrap();
        Self {
            io,
            t,
            key: key.clone(),
            pc_public,
            welcome: None,
            pending: vec![],
            profiles_seen: vec![],
        }
    }

    pub async fn reconnect(&mut self, addr: SocketAddr) {
        self.io.shutdown().await;
        let fresh = Self::connect(addr, &self.key, self.pc_public).await;
        *self = fresh;
    }

    pub async fn send(&mut self, m: &PhoneMsg) {
        let c = self.t.encrypt(&m.encode()).unwrap();
        self.io.write(&c).await.unwrap();
    }

    pub async fn send_raw_json(&mut self, json: &str) {
        let c = self.t.encrypt(json.as_bytes()).unwrap();
        self.io.write(&c).await.unwrap();
    }

    /// Next message from the PC, skipping `state` and `profiles`. `None` on close.
    pub async fn recv(&mut self) -> Option<PcMsg> {
        if !self.pending.is_empty() {
            return Some(self.pending.remove(0));
        }
        loop {
            let frame = match tokio::time::timeout(T, self.io.read()).await {
                Ok(Ok(Some(f))) => f,
                Ok(_) => return None,
                Err(_) => panic!("timed out waiting for the PC"),
            };
            let plain = self.t.decrypt(&frame).expect("decrypts");
            match PcMsg::decode(&plain, Some(PROTOCOL_VERSION)).unwrap() {
                Decoded::Msg(PcMsg::State(_)) => continue,
                Decoded::Msg(PcMsg::Profiles { rev, items }) => {
                    self.profiles_seen.push((rev, items));
                    continue;
                }
                Decoded::Msg(m) => return Some(m),
                Decoded::Ignored => continue,
            }
        }
    }

    /// Waits for a `state` whose warnings are these. Other messages are kept for `recv`.
    pub async fn warnings_become(&mut self, expected: &[&str]) {
        loop {
            let frame = match tokio::time::timeout(T, self.io.read()).await {
                Ok(Ok(Some(f))) => f,
                Ok(_) => panic!("connection closed while waiting for a state"),
                Err(_) => panic!("timed out waiting for warnings {expected:?}"),
            };
            let plain = self.t.decrypt(&frame).expect("decrypts");
            match PcMsg::decode(&plain, Some(PROTOCOL_VERSION)).unwrap() {
                Decoded::Msg(PcMsg::State(s)) if s.warnings == expected => return,
                Decoded::Msg(PcMsg::State(_)) | Decoded::Ignored => {}
                Decoded::Msg(PcMsg::Profiles { rev, items }) => {
                    self.profiles_seen.push((rev, items));
                }
                Decoded::Msg(m) => self.pending.push(m),
            }
        }
    }

    /// Waits until a `profiles` message newer than `rev` has arrived and returns it. Other
    /// messages that arrive meanwhile are kept for the next `recv`.
    pub async fn profiles_after(&mut self, rev: u64) -> (u64, Vec<Profile>) {
        loop {
            if let Some(p) = self.profiles_seen.iter().rev().find(|(r, _)| *r > rev) {
                return p.clone();
            }
            let frame = match tokio::time::timeout(T, self.io.read()).await {
                Ok(Ok(Some(f))) => f,
                Ok(_) => panic!("connection closed while waiting for profiles"),
                Err(_) => panic!("timed out waiting for profiles"),
            };
            let plain = self.t.decrypt(&frame).expect("decrypts");
            match PcMsg::decode(&plain, Some(PROTOCOL_VERSION)).unwrap() {
                Decoded::Msg(PcMsg::Profiles { rev, items }) => {
                    self.profiles_seen.push((rev, items));
                }
                Decoded::Msg(PcMsg::State(_)) | Decoded::Ignored => {}
                Decoded::Msg(m) => self.pending.push(m),
            }
        }
    }

    pub async fn hello_v(&mut self, v: Version, next_seq: u64, unconfirmed: Vec<u64>) {
        self.send(&PhoneMsg::Hello(Hello {
            v,
            app: "0.1.0".into(),
            name: "Test phone".into(),
            platform: "test".into(),
            next_seq,
            unconfirmed,
            profiles_rev: 0,
        }))
        .await;
    }

    /// Sends `hello` and returns the `sync` items.
    pub async fn hello(&mut self, next_seq: u64, unconfirmed: Vec<u64>) -> Vec<SyncItem> {
        self.hello_v(PROTOCOL_VERSION, next_seq, unconfirmed).await;
        match self.recv().await {
            Some(PcMsg::Welcome(w)) => self.welcome = Some(w),
            other => panic!("expected welcome, got {other:?}"),
        }
        match self.recv().await {
            Some(PcMsg::Sync { items }) => items,
            other => panic!("expected sync, got {other:?}"),
        }
    }

    pub async fn scan(&mut self, seq: u64, code: &str) {
        self.send(&PhoneMsg::Scan(Scan {
            seq,
            code: code.into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: "default".into(),
            fields: BTreeMap::new(),
            release: None,
        }))
        .await;
    }

    /// A scan sent as part of a backlog release.
    pub async fn scan_in(&mut self, seq: u64, code: &str, release: &str) {
        self.send(&PhoneMsg::Scan(Scan {
            seq,
            code: code.into(),
            fmt: "ean13".into(),
            at: "2026-12-15T10:20:30.123+01:00".into(),
            profile: "default".into(),
            fields: BTreeMap::new(),
            release: Some(release.into()),
        }))
        .await;
    }

    /// Reads until the next `countdown`, returning it together with the acks seen before it.
    pub async fn countdown(&mut self) -> (u32, Option<String>, Vec<Ack>) {
        let mut acks = Vec::new();
        loop {
            match self.recv().await {
                Some(PcMsg::Countdown {
                    seconds, target, ..
                }) => return (seconds, target, acks),
                Some(PcMsg::Ack(a)) => acks.push(a),
                other => panic!("expected countdown or ack, got {other:?}"),
            }
        }
    }

    pub async fn ack(&mut self) -> Ack {
        match self.recv().await {
            Some(PcMsg::Ack(a)) => a,
            other => panic!("expected ack, got {other:?}"),
        }
    }

    /// Waits for the final status of `seq`, skipping `received`.
    pub async fn final_ack(&mut self, seq: u64) -> (Status, Option<Reason>) {
        loop {
            let a = self.ack().await;
            assert_eq!(a.seq, seq, "acks arrive in order");
            if a.status != Status::Received && a.status != Status::Typing {
                return (a.status, a.reason);
            }
        }
    }

    /// Collects acks until `n` seqs reached a final status. Returns them in arrival order.
    pub async fn finals(&mut self, n: usize) -> Vec<(u64, Status)> {
        let mut out = Vec::new();
        while out.len() < n {
            let a = self.ack().await;
            if a.status.is_final() {
                out.push((a.seq, a.status));
            }
        }
        out
    }
}

//! Phone side of one TCP connection to a PC, as a sans-IO state machine.
//!
//! Dart owns the socket: it writes [`PhoneLink::take_initial`], feeds every received chunk to
//! [`PhoneLink::push`] and writes whatever comes back. Framing, the handshakes, encryption and
//! message validation all happen here, in `bb-core` (SPEC P2).

use std::collections::HashMap;

use bb_core::frame::{self, FrameDecoder};
use bb_core::ident::{DeviceId, KEY_LEN, StaticKey};
use bb_core::intro::{Intro, Mode};
use bb_core::msg::{
    Ack, CANCEL_RELEASE_SINCE, Decoded, Hello, MAX_UNCONFIRMED, PROTOCOL_VERSION, PcMsg, PcState,
    PhoneMsg, Scan, SyncItem, Version,
};
use bb_core::noise::{HandshakeError, PeerInfo, Transport};
use bb_core::pairing::PhonePairing;
use bb_core::rng::SharedRng;
use bb_core::session::PhoneSession;

/// Why a link failed. Any error means the connection must be closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkErrorKind {
    /// Pairing: the code typed on the phone does not match the PC's.
    WrongCode,
    /// Session: the PC did not prove the pinned key (not the paired PC).
    NotThePc,
    /// Malformed data, bad framing, failed decryption or an invalid message.
    Protocol,
    /// Bad arguments from the app (a key of the wrong length, an invalid scan).
    Invalid,
    /// The link failed before and cannot be used any more.
    Closed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkError {
    pub kind: LinkErrorKind,
    /// Diagnostic text. Never contains scanned values.
    pub detail: String,
}

impl LinkError {
    fn new(kind: LinkErrorKind, detail: impl Into<String>) -> Self {
        Self {
            kind,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.detail)
    }
}

impl std::error::Error for LinkError {}

fn protocol(e: impl std::fmt::Display) -> LinkError {
    LinkError::new(LinkErrorKind::Protocol, e.to_string())
}

/// What the phone tells the PC about itself while pairing.
#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub name: String,
    pub platform: String,
    pub app: String,
}

/// The PC learned while pairing. Reported with the `Welcome` event only: in `XXpsk3` the phone
/// finishes the handshake before the PC has checked the code, so pairing is complete only once
/// an encrypted message from the PC has been read (SPEC §5.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairedPc {
    pub public_key: Vec<u8>,
    pub id: String,
    pub fingerprint: String,
    pub name: String,
    pub platform: String,
    pub app: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcStateInfo {
    /// `armed`, `paused` or `unavailable`.
    pub typing: String,
    pub reason: Option<String>,
    pub queue: u32,
    pub warnings: Vec<String>,
}

/// Status of one scan, from `ack` or `sync`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanStatus {
    pub seq: i64,
    pub status: String,
    pub reason: Option<String>,
    pub is_final: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PcEventKind {
    /// Handshake done; send `hello` now and wait for `Welcome`.
    Connected,
    /// First message of the PC. On a pairing link it carries `paired`: save the PC then.
    Welcome,
    Sync,
    Profiles,
    Ack,
    State,
    Countdown,
    Pong,
    /// The PC is closing the session; `error_code` says why.
    Error,
    /// A message type from a newer minor version, ignored.
    Ignored,
}

/// One thing that happened on the link. Flat so it maps to a plain Dart class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcEvent {
    pub kind: PcEventKind,
    /// Only on the `Welcome` of a pairing link.
    pub paired: Option<PairedPc>,
    pub pc_name: Option<String>,
    pub pc_id: Option<String>,
    pub pc_app: Option<String>,
    pub state: Option<PcStateInfo>,
    /// One item for `Ack`, all items for `Sync`.
    pub statuses: Vec<ScanStatus>,
    pub profiles_rev: Option<i64>,
    /// `profiles.items` as JSON, kept by the phone as a read-only cache.
    pub profiles_json: Option<String>,
    pub countdown_seconds: Option<u32>,
    /// The release the countdown belongs to.
    pub countdown_release: Option<String>,
    /// Window the scans will be typed into, if the PC knows it. Shown to the user only.
    pub countdown_target: Option<String>,
    pub error_code: Option<String>,
    pub error_msg: Option<String>,
}

impl PcEvent {
    fn of(kind: PcEventKind) -> Self {
        Self {
            kind,
            paired: None,
            pc_name: None,
            pc_id: None,
            pc_app: None,
            state: None,
            statuses: Vec::new(),
            profiles_rev: None,
            profiles_json: None,
            countdown_seconds: None,
            countdown_release: None,
            countdown_target: None,
            error_code: None,
            error_msg: None,
        }
    }
}

/// Result of [`PhoneLink::push`].
#[derive(Debug, Default)]
pub struct Pushed {
    /// Bytes to write to the socket now (may be empty).
    pub send: Vec<u8>,
    pub events: Vec<PcEvent>,
}

enum Phase {
    Pairing(Box<PhonePairing>),
    Session(Box<PhoneSession>),
    Open(Box<Transport>),
    Failed,
}

pub struct PhoneLink {
    decoder: FrameDecoder,
    phase: Phase,
    initial: Vec<u8>,
    peer_version: Option<Version>,
    /// Pairing: the PC, held until its `welcome` proves it accepted the code.
    pending_pc: Option<PairedPc>,
    ping_n: u64,
}

fn key(secret: &[u8]) -> Result<StaticKey, LinkError> {
    StaticKey::from_secret_slice(secret)
        .map_err(|e| LinkError::new(LinkErrorKind::Invalid, e.to_string()))
}

fn seq(v: i64) -> Result<u64, LinkError> {
    u64::try_from(v).map_err(|_| LinkError::new(LinkErrorKind::Invalid, "negative seq"))
}

fn framed(payload: &[u8]) -> Result<Vec<u8>, LinkError> {
    frame::encode(payload).map_err(protocol)
}

fn status(
    seq: u64,
    status: bb_core::msg::Status,
    reason: Option<bb_core::msg::Reason>,
) -> ScanStatus {
    ScanStatus {
        seq: seq as i64,
        status: status.as_str().to_owned(),
        reason: reason.map(|r| r.as_str().to_owned()),
        is_final: status.is_final(),
    }
}

fn state_info(s: &PcState) -> PcStateInfo {
    let typing = match s.typing {
        bb_core::msg::Typing::Armed => "armed",
        bb_core::msg::Typing::Paused => "paused",
        bb_core::msg::Typing::Unavailable => "unavailable",
    };
    PcStateInfo {
        typing: typing.to_owned(),
        reason: s.reason.map(|r| r.as_str().to_owned()),
        queue: s.queue,
        warnings: s.warnings.clone(),
    }
}

impl PhoneLink {
    /// A pairing connection with the 6-digit code from the PC.
    pub fn pair(
        code: &str,
        secret: &[u8],
        info: DeviceInfo,
        rng: &SharedRng,
    ) -> Result<Self, LinkError> {
        let code = bb_core::pair_uri::normalize_code(code)
            .ok_or_else(|| LinkError::new(LinkErrorKind::Invalid, "the code has 6 digits"))?;
        let key = key(secret)?;
        let info = PeerInfo {
            name: info.name,
            platform: info.platform,
            app: info.app,
        };
        let (p, msg1) = PhonePairing::start(&code, &key, info, rng);
        let mut initial = framed(&Intro::new(Mode::Pair).encode())?;
        initial.extend(framed(&msg1)?);
        Ok(Self {
            decoder: FrameDecoder::new(),
            phase: Phase::Pairing(Box::new(p)),
            initial,
            peer_version: None,
            pending_pc: None,
            ping_n: 0,
        })
    }

    /// A session with an already paired PC, whose static key is pinned.
    pub fn session(secret: &[u8], pc_public: &[u8], rng: &SharedRng) -> Result<Self, LinkError> {
        let key = key(secret)?;
        let pc: [u8; KEY_LEN] = pc_public
            .try_into()
            .map_err(|_| LinkError::new(LinkErrorKind::Invalid, "PC key length"))?;
        let (s, msg1) = PhoneSession::start(&key, &pc, rng).map_err(protocol)?;
        let mut initial = framed(&Intro::new(Mode::Session).encode())?;
        initial.extend(framed(&msg1)?);
        Ok(Self {
            decoder: FrameDecoder::new(),
            phase: Phase::Session(Box::new(s)),
            initial,
            peer_version: None,
            pending_pc: None,
            ping_n: 0,
        })
    }

    /// The first bytes to write after connecting. Returns them once.
    pub fn take_initial(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.initial)
    }

    /// Feeds bytes read from the socket.
    pub fn push(&mut self, bytes: &[u8]) -> Result<Pushed, LinkError> {
        if matches!(self.phase, Phase::Failed) {
            return Err(LinkError::new(LinkErrorKind::Closed, "link failed before"));
        }
        self.decoder.push(bytes);
        let mut out = Pushed::default();
        loop {
            let f = match self.decoder.next_frame() {
                Ok(Some(f)) => f,
                Ok(None) => return Ok(out),
                Err(e) => return Err(self.fail(protocol(e))),
            };
            if let Err(e) = self.on_frame(&f, &mut out) {
                return Err(self.fail(e));
            }
        }
    }

    fn fail(&mut self, e: LinkError) -> LinkError {
        self.phase = Phase::Failed;
        e
    }

    fn on_frame(&mut self, f: &[u8], out: &mut Pushed) -> Result<(), LinkError> {
        match std::mem::replace(&mut self.phase, Phase::Failed) {
            Phase::Pairing(mut p) => {
                let step = p.read(f).map_err(|e| match e {
                    HandshakeError::WrongCode => {
                        LinkError::new(LinkErrorKind::WrongCode, "wrong pairing code")
                    }
                    other => protocol(other),
                })?;
                if let Some(s) = step.send {
                    out.send.extend(framed(&s)?);
                }
                match step.done {
                    Some(d) => {
                        self.pending_pc = Some(PairedPc {
                            public_key: d.peer_public.to_vec(),
                            id: d.peer_id.to_hex(),
                            fingerprint: d.peer_id.fingerprint(),
                            name: d.peer_info.name,
                            platform: d.peer_info.platform,
                            app: d.peer_info.app,
                        });
                        out.events.push(PcEvent::of(PcEventKind::Connected));
                        self.phase = Phase::Open(Box::new(d.transport));
                    }
                    None => self.phase = Phase::Pairing(p),
                }
            }
            Phase::Session(s) => {
                let t = s.finish(f).map_err(|_| {
                    LinkError::new(LinkErrorKind::NotThePc, "the PC did not prove its key")
                })?;
                out.events.push(PcEvent::of(PcEventKind::Connected));
                self.phase = Phase::Open(Box::new(t));
            }
            Phase::Open(mut t) => {
                let plain = t.decrypt(f).map_err(protocol)?;
                let ev = self.on_message(&plain)?;
                out.events.push(ev);
                self.phase = Phase::Open(t);
            }
            Phase::Failed => return Err(LinkError::new(LinkErrorKind::Closed, "link failed")),
        }
        Ok(())
    }

    fn on_message(&mut self, plain: &[u8]) -> Result<PcEvent, LinkError> {
        let msg = match PcMsg::decode(plain, self.peer_version).map_err(protocol)? {
            Decoded::Msg(m) => m,
            Decoded::Ignored => return Ok(PcEvent::of(PcEventKind::Ignored)),
        };
        Ok(match msg {
            PcMsg::Welcome(w) => {
                self.peer_version = Some(w.v);
                let mut ev = PcEvent::of(PcEventKind::Welcome);
                ev.paired = self.pending_pc.take();
                ev.pc_name = Some(w.name);
                ev.pc_id = Some(w.id);
                ev.pc_app = Some(w.app);
                ev.state = Some(state_info(&w.state));
                ev.profiles_rev = Some(w.profiles_rev as i64);
                ev
            }
            PcMsg::Sync { items } => {
                let mut ev = PcEvent::of(PcEventKind::Sync);
                ev.statuses = items
                    .iter()
                    .map(
                        |SyncItem {
                             seq,
                             status: s,
                             reason,
                             ..
                         }| status(*seq, *s, *reason),
                    )
                    .collect();
                ev
            }
            PcMsg::Profiles { rev, items } => {
                let mut ev = PcEvent::of(PcEventKind::Profiles);
                ev.profiles_rev = Some(rev as i64);
                ev.profiles_json = Some(serde_json::to_string(&items).map_err(protocol)?);
                ev
            }
            PcMsg::Ack(Ack {
                seq,
                status: s,
                reason,
                ..
            }) => {
                let mut ev = PcEvent::of(PcEventKind::Ack);
                ev.statuses = vec![status(seq, s, reason)];
                ev
            }
            PcMsg::State(s) => {
                let mut ev = PcEvent::of(PcEventKind::State);
                ev.state = Some(state_info(&s));
                ev
            }
            PcMsg::Countdown {
                release,
                seconds,
                target,
            } => {
                let mut ev = PcEvent::of(PcEventKind::Countdown);
                ev.countdown_seconds = Some(seconds);
                ev.countdown_release = Some(release);
                ev.countdown_target = target;
                ev
            }
            PcMsg::Pong { .. } => PcEvent::of(PcEventKind::Pong),
            PcMsg::Error { code, msg } => {
                let mut ev = PcEvent::of(PcEventKind::Error);
                ev.error_code = Some(code);
                ev.error_msg = Some(msg);
                ev
            }
        })
    }

    fn send(&mut self, msg: PhoneMsg) -> Result<Vec<u8>, LinkError> {
        msg.validate()
            .map_err(|e| LinkError::new(LinkErrorKind::Invalid, e.to_string()))?;
        let Phase::Open(t) = &mut self.phase else {
            return Err(LinkError::new(LinkErrorKind::Closed, "not connected"));
        };
        let c = t.encrypt(&msg.encode()).map_err(protocol)?;
        framed(&c)
    }

    /// `hello`: first message of every session (also right after pairing).
    pub fn hello(
        &mut self,
        info: DeviceInfo,
        next_seq: i64,
        unconfirmed: &[i64],
        profiles_rev: i64,
    ) -> Result<Vec<u8>, LinkError> {
        // Only the oldest fit; the rest stay unconfirmed and go in later connections.
        let mut unconfirmed = unconfirmed
            .iter()
            .map(|s| seq(*s))
            .collect::<Result<Vec<_>, _>>()?;
        unconfirmed.sort_unstable();
        unconfirmed.truncate(MAX_UNCONFIRMED);
        self.send(PhoneMsg::Hello(Hello {
            v: PROTOCOL_VERSION,
            app: info.app,
            name: info.name,
            platform: info.platform,
            next_seq: seq(next_seq)?,
            unconfirmed,
            profiles_rev: seq(profiles_rev)?,
        }))
    }

    /// `scan`. `fields` maps field ID to value, as the user gave them; the PC filters them.
    /// `release` is the ID of the backlog release the scan is part of.
    #[allow(clippy::too_many_arguments)] // one per field of the message
    pub fn scan(
        &mut self,
        seq_: i64,
        code: String,
        fmt: String,
        at_ms: i64,
        profile: String,
        fields: HashMap<String, String>,
        release: Option<String>,
    ) -> Result<Vec<u8>, LinkError> {
        self.send(PhoneMsg::Scan(Scan {
            seq: seq(seq_)?,
            code,
            fmt,
            at: bb_core::time::rfc3339_utc(at_ms),
            profile,
            fields: fields.into_iter().collect(),
            release,
        }))
    }

    pub fn ping(&mut self) -> Result<Vec<u8>, LinkError> {
        self.ping_n += 1;
        let n = self.ping_n;
        self.send(PhoneMsg::Ping { n })
    }

    pub fn cancel(&mut self, seq_: i64) -> Result<Vec<u8>, LinkError> {
        self.send(PhoneMsg::Cancel {
            seq: Some(seq(seq_)?),
            release: None,
        })
    }

    /// Whether the PC understands `cancel` by release (protocol 1.1 or later, from its
    /// `welcome`).
    pub fn can_cancel_release(&self) -> bool {
        self.peer_version.is_some_and(|v| v >= CANCEL_RELEASE_SINCE)
    }

    /// Withdraws every scan of a release that is not typed yet. Refused for an older PC,
    /// which would not know the message.
    pub fn cancel_release(&mut self, release: String) -> Result<Vec<u8>, LinkError> {
        if !self.can_cancel_release() {
            return Err(LinkError::new(
                LinkErrorKind::Invalid,
                "this PC cannot cancel a release",
            ));
        }
        self.send(PhoneMsg::Cancel {
            seq: None,
            release: Some(release),
        })
    }

    pub fn rename(&mut self, name: String) -> Result<Vec<u8>, LinkError> {
        self.send(PhoneMsg::Rename { name })
    }
}

/// Device ID of a public key, as hex (matches the mDNS `id` TXT record).
pub fn device_id(public: &[u8]) -> Result<DeviceId, LinkError> {
    let p: [u8; KEY_LEN] = public
        .try_into()
        .map_err(|_| LinkError::new(LinkErrorKind::Invalid, "key length"))?;
    Ok(DeviceId::of(&p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use bb_core::msg::{Status, Typing};
    use bb_core::pairing::PcPairing;
    use bb_core::session::PcSession;

    fn info() -> DeviceInfo {
        DeviceInfo {
            name: "Phone".into(),
            platform: "android".into(),
            app: "0.1.0".into(),
        }
    }

    fn pc_info() -> PeerInfo {
        PeerInfo {
            name: "PC".into(),
            platform: "linux".into(),
            app: "0.1.0".into(),
        }
    }

    /// Splits framed bytes into payloads.
    fn frames(bytes: &[u8]) -> Vec<Vec<u8>> {
        let mut d = FrameDecoder::new();
        d.push(bytes);
        let mut out = vec![];
        while let Some(f) = d.next_frame().unwrap() {
            out.push(f);
        }
        out
    }

    struct Pc {
        t: Transport,
    }

    impl Pc {
        fn send(&mut self, m: &PcMsg) -> Vec<u8> {
            framed(&self.t.encrypt(&m.encode()).unwrap()).unwrap()
        }

        fn recv(&mut self, bytes: &[u8]) -> PhoneMsg {
            let f = frames(bytes);
            assert_eq!(f.len(), 1);
            let p = self.t.decrypt(&f[0]).unwrap();
            match PhoneMsg::decode(&p, None).unwrap() {
                Decoded::Msg(m) => m,
                Decoded::Ignored => panic!(),
            }
        }
    }

    fn welcome() -> PcMsg {
        PcMsg::Welcome(bb_core::msg::Welcome {
            v: PROTOCOL_VERSION,
            app: "0.1.0".into(),
            name: "PC".into(),
            id: "00".repeat(16),
            state: PcState {
                typing: Typing::Armed,
                reason: None,
                queue: 0,
                target: None,
                warnings: vec![],
            },
            profiles_rev: 1,
        })
    }

    /// Runs pairing between a PhoneLink and a PcPairing, with the codes given.
    fn pair(
        phone_code: &str,
        pc_code: &str,
    ) -> (
        Result<PhoneLink, LinkError>,
        Option<Pc>,
        Vec<PcEvent>,
        StaticKey,
    ) {
        let rng = SharedRng::deterministic_for_tests(7);
        let phone_key = StaticKey::generate(&rng);
        let pc_key = StaticKey::generate(&rng);
        let mut link = PhoneLink::pair(phone_code, phone_key.secret(), info(), &rng).unwrap();
        let mut pc = PcPairing::new(pc_code, &pc_key, pc_info(), &rng);
        let init = frames(&link.take_initial());
        assert_eq!(init.len(), 2);
        assert_eq!(Intro::decode(&init[0]).unwrap().mode, Mode::Pair);
        let mut to_pc = vec![init[1].clone()];
        let mut events = vec![];
        let mut pc_done = None;
        for _ in 0..4 {
            let mut to_phone = vec![];
            for f in to_pc.drain(..) {
                let step = match pc.read(&f) {
                    Ok(s) => s,
                    Err(_) => {
                        return (
                            Err(LinkError::new(LinkErrorKind::WrongCode, "pc")),
                            None,
                            events,
                            pc_key,
                        );
                    }
                };
                if let Some(s) = step.send {
                    to_phone.extend(framed(&s).unwrap());
                }
                if let Some(d) = step.done {
                    pc_done = Some(Pc { t: d.transport });
                }
            }
            if to_phone.is_empty() {
                break;
            }
            match link.push(&to_phone) {
                Ok(p) => {
                    events.extend(p.events);
                    to_pc.extend(frames(&p.send));
                }
                Err(e) => return (Err(e), None, events, pc_key),
            }
        }
        (Ok(link), pc_done, events, pc_key)
    }

    #[test]
    fn pairing_reports_the_pc_and_completes_with_welcome() {
        let (link, pc, events, pc_key) = pair("123456", "123456");
        let mut link = link.unwrap();
        let mut pc = pc.expect("PC finished");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].kind, PcEventKind::Connected);
        assert!(events[0].paired.is_none());

        let hello = link.hello(info(), 1, &[], 0).unwrap();
        assert!(matches!(pc.recv(&hello), PhoneMsg::Hello(_)));
        let p = link.push(&pc.send(&welcome())).unwrap();
        assert_eq!(p.events[0].kind, PcEventKind::Welcome);
        assert_eq!(p.events[0].state.as_ref().unwrap().typing, "armed");
        let paired = p.events[0]
            .paired
            .as_ref()
            .expect("PC reported with welcome");
        assert_eq!(paired.public_key, pc_key.public().to_vec());
        assert_eq!(paired.name, "PC");
        assert_eq!(paired.id, pc_key.device_id().to_hex());
    }

    #[test]
    fn wrong_code_never_reports_a_paired_pc() {
        // The phone finishes XXpsk3 first; only the PC can tell the code was wrong. It
        // closes without `welcome`, so no event ever carries the PC.
        let (link, pc, events, _) = pair("123456", "654321");
        assert!(pc.is_none(), "the PC refuses the wrong code");
        assert!(events.iter().all(|e| e.paired.is_none()));
        if let Ok(mut link) = link {
            // Whatever the phone sends next cannot be read by anyone without the code.
            let _ = link.hello(info(), 1, &[], 0);
        }
    }

    #[test]
    fn invalid_code_is_rejected_before_connecting() {
        let rng = SharedRng::deterministic_for_tests(1);
        let k = StaticKey::generate(&rng);
        let e = PhoneLink::pair("12345", k.secret(), info(), &rng)
            .err()
            .unwrap();
        assert_eq!(e.kind, LinkErrorKind::Invalid);
    }

    fn session(pc_key_for_phone: Option<&StaticKey>) -> (PhoneLink, PcSession, StaticKey) {
        let rng = SharedRng::deterministic_for_tests(9);
        let phone_key = StaticKey::generate(&rng);
        let pc_key = StaticKey::generate(&rng);
        let pinned = pc_key_for_phone.unwrap_or(&pc_key);
        let mut link = PhoneLink::session(phone_key.secret(), pinned.public(), &rng).unwrap();
        let init = frames(&link.take_initial());
        assert_eq!(Intro::decode(&init[0]).unwrap().mode, Mode::Session);
        let pcs = PcSession::read_hello(&pc_key, &init[1], &rng).unwrap();
        assert_eq!(pcs.phone_public(), phone_key.public());
        (link, pcs, pc_key)
    }

    #[test]
    fn hello_lists_only_the_oldest_unconfirmed() {
        let (mut link, pcs, _) = session(None);
        let (msg2, t) = pcs.accept().unwrap();
        let mut pc = Pc { t };
        link.push(&framed(&msg2).unwrap()).unwrap();

        let newest_first: Vec<i64> = (1..=2500).rev().collect();
        let hello = link.hello(info(), 2501, &newest_first, 1).unwrap();
        match pc.recv(&hello) {
            PhoneMsg::Hello(h) => assert_eq!(h.unconfirmed, (1..=500).collect::<Vec<u64>>()),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn session_round_trip_with_ack_and_sync() {
        let (mut link, pcs, _) = session(None);
        let (msg2, t) = pcs.accept().unwrap();
        let mut pc = Pc { t };
        let p = link.push(&framed(&msg2).unwrap()).unwrap();
        assert_eq!(p.events[0].kind, PcEventKind::Connected);

        let hello = link.hello(info(), 8, &[5, 6], 1).unwrap();
        match pc.recv(&hello) {
            PhoneMsg::Hello(h) => {
                assert_eq!(h.unconfirmed, vec![5, 6]);
                assert_eq!(h.next_seq, 8);
            }
            _ => panic!(),
        }
        let mut bytes = pc.send(&welcome());
        bytes.extend(pc.send(&PcMsg::Sync {
            items: vec![
                SyncItem {
                    seq: 5,
                    status: Status::Typed,
                    reason: None,
                    at: None,
                },
                SyncItem {
                    seq: 6,
                    status: Status::Unknown,
                    reason: None,
                    at: None,
                },
            ],
        }));
        // Feed byte by byte: framing must reassemble.
        let mut events = vec![];
        for b in &bytes {
            events.extend(link.push(std::slice::from_ref(b)).unwrap().events);
        }
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].kind, PcEventKind::Sync);
        assert_eq!(events[1].statuses[0].status, "typed");
        assert!(events[1].statuses[0].is_final);
        assert_eq!(events[1].statuses[1].status, "unknown");

        let scan = link
            .scan(
                8,
                "8412345678905".into(),
                "ean13".into(),
                1_797_326_430_123,
                "default".into(),
                [].into(),
                None,
            )
            .unwrap();
        match pc.recv(&scan) {
            PhoneMsg::Scan(s) => {
                assert_eq!(s.seq, 8);
                assert_eq!(s.at, "2026-12-15T09:20:30.123Z");
            }
            _ => panic!(),
        }
        let p = link
            .push(&pc.send(&PcMsg::Ack(Ack {
                seq: 8,
                status: Status::Received,
                reason: None,
                at: None,
            })))
            .unwrap();
        assert_eq!(p.events[0].statuses[0].status, "received");
        assert!(!p.events[0].statuses[0].is_final);
    }

    #[test]
    fn a_different_pc_key_is_refused() {
        let rng = SharedRng::deterministic_for_tests(3);
        let other = StaticKey::generate(&rng);
        // The phone pins `other`; the real PC cannot even read message 1.
        let rng2 = SharedRng::deterministic_for_tests(9);
        let phone_key = StaticKey::generate(&rng2);
        let pc_key = StaticKey::generate(&rng2);
        let mut link = PhoneLink::session(phone_key.secret(), other.public(), &rng).unwrap();
        let init = frames(&link.take_initial());
        assert!(PcSession::read_hello(&pc_key, &init[1], &rng).is_err());
        // A forged reply fails too, and the link stays failed.
        let e = link.push(&framed(&[0u8; 48]).unwrap()).err().unwrap();
        assert_eq!(e.kind, LinkErrorKind::NotThePc);
        assert_eq!(link.push(&[]).err().unwrap().kind, LinkErrorKind::Closed);
    }

    #[test]
    fn a_release_scan_carries_its_id_and_cancel_by_release_needs_a_1_1_pc() {
        let (mut link, pcs, _) = session(None);
        let (msg2, t) = pcs.accept().unwrap();
        let mut pc = Pc { t };
        link.push(&framed(&msg2).unwrap()).unwrap();
        // Before the PC's welcome nothing is known about it.
        assert!(!link.can_cancel_release());
        assert_eq!(
            link.cancel_release("r-1".into()).err().unwrap().kind,
            LinkErrorKind::Invalid
        );

        let p = link.push(&pc.send(&welcome())).unwrap();
        assert_eq!(p.events[0].kind, PcEventKind::Welcome);
        assert!(link.can_cancel_release(), "this build's PC speaks 1.1");

        let bytes = link
            .scan(
                5,
                "A".into(),
                "qr".into(),
                0,
                "default".into(),
                [("lot".to_owned(), "A7".to_owned())].into(),
                Some("r-1".into()),
            )
            .unwrap();
        match pc.recv(&bytes) {
            PhoneMsg::Scan(s) => {
                assert_eq!(s.release.as_deref(), Some("r-1"));
                assert_eq!(s.fields.get("lot").map(String::as_str), Some("A7"));
            }
            _ => panic!(),
        }
        let bytes = link.cancel_release("r-1".into()).unwrap();
        match pc.recv(&bytes) {
            PhoneMsg::Cancel { seq, release } => {
                assert_eq!((seq, release.as_deref()), (None, Some("r-1")));
            }
            _ => panic!(),
        }
        let p = link
            .push(&pc.send(&PcMsg::Countdown {
                release: "r-1".into(),
                seconds: 4,
                target: Some("Notepad".into()),
            }))
            .unwrap();
        let ev = &p.events[0];
        assert_eq!(ev.kind, PcEventKind::Countdown);
        assert_eq!(ev.countdown_seconds, Some(4));
        assert_eq!(ev.countdown_release.as_deref(), Some("r-1"));
        assert_eq!(ev.countdown_target.as_deref(), Some("Notepad"));
    }

    #[test]
    fn invalid_scans_are_refused_locally() {
        let (mut link, pcs, _) = session(None);
        let (msg2, _) = pcs.accept().unwrap();
        link.push(&framed(&msg2).unwrap()).unwrap();
        let e = link
            .scan(
                0,
                "x".into(),
                "qr".into(),
                0,
                "default".into(),
                [].into(),
                None,
            )
            .err()
            .unwrap();
        assert_eq!(e.kind, LinkErrorKind::Invalid);
        let e = link
            .scan(
                -1,
                "x".into(),
                "qr".into(),
                0,
                "default".into(),
                [].into(),
                None,
            )
            .err()
            .unwrap();
        assert_eq!(e.kind, LinkErrorKind::Invalid);
    }

    #[test]
    fn sending_before_the_handshake_fails() {
        let (mut link, _, _) = session(None);
        assert_eq!(link.ping().err().unwrap().kind, LinkErrorKind::Closed);
    }

    #[test]
    fn garbage_after_the_handshake_fails_the_link() {
        let (mut link, pcs, _) = session(None);
        let (msg2, _) = pcs.accept().unwrap();
        link.push(&framed(&msg2).unwrap()).unwrap();
        let e = link.push(&framed(b"not encrypted").unwrap()).err().unwrap();
        assert_eq!(e.kind, LinkErrorKind::Protocol);
    }
}

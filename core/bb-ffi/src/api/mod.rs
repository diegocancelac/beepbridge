//! Surface exposed to Dart. Everything is synchronous and fast (no I/O): Dart owns sockets,
//! timers and storage.

use std::collections::HashMap;

use bb_core::ident::{StaticKey, to_hex};
use bb_core::pair_uri::PairUri;
use bb_core::rng::SharedRng;
use flutter_rust_bridge::frb;

pub use crate::link::{
    DeviceInfo, LinkError, LinkErrorKind, PairedPc, PcEvent, PcEventKind, PcStateInfo, Pushed,
    ScanStatus,
};

#[frb(mirror(LinkErrorKind))]
pub enum _LinkErrorKind {
    WrongCode,
    NotThePc,
    Protocol,
    Invalid,
    Closed,
}

#[frb(mirror(LinkError))]
pub struct _LinkError {
    pub kind: LinkErrorKind,
    pub detail: String,
}

#[frb(mirror(DeviceInfo))]
pub struct _DeviceInfo {
    pub name: String,
    pub platform: String,
    pub app: String,
}

#[frb(mirror(PairedPc))]
pub struct _PairedPc {
    pub public_key: Vec<u8>,
    pub id: String,
    pub fingerprint: String,
    pub name: String,
    pub platform: String,
    pub app: String,
}

#[frb(mirror(PcStateInfo))]
pub struct _PcStateInfo {
    pub typing: String,
    pub reason: Option<String>,
    pub queue: u32,
    pub warnings: Vec<String>,
}

#[frb(mirror(ScanStatus))]
pub struct _ScanStatus {
    pub seq: i64,
    pub status: String,
    pub reason: Option<String>,
    pub is_final: bool,
}

#[frb(mirror(PcEventKind))]
pub enum _PcEventKind {
    Connected,
    Welcome,
    Sync,
    Profiles,
    Ack,
    State,
    Countdown,
    Pong,
    Error,
    Ignored,
}

#[frb(mirror(PcEvent))]
pub struct _PcEvent {
    pub kind: PcEventKind,
    pub paired: Option<PairedPc>,
    pub pc_name: Option<String>,
    pub pc_id: Option<String>,
    pub pc_app: Option<String>,
    pub state: Option<PcStateInfo>,
    pub statuses: Vec<ScanStatus>,
    pub profiles_rev: Option<i64>,
    pub profiles_json: Option<String>,
    pub countdown_seconds: Option<u32>,
    pub countdown_release: Option<String>,
    pub countdown_target: Option<String>,
    pub error_code: Option<String>,
    pub error_msg: Option<String>,
}

#[frb(mirror(Pushed))]
pub struct _Pushed {
    pub send: Vec<u8>,
    pub events: Vec<PcEvent>,
}

/// Identity of this phone: the static X25519 key (SPEC §5.1).
pub struct Identity {
    pub secret: Vec<u8>,
    pub public_key: Vec<u8>,
    pub id: String,
}

/// Creates a new identity from the OS random generator.
#[frb(sync)]
pub fn generate_identity() -> Identity {
    identity_of(StaticKey::generate(&SharedRng::os()))
}

/// Recomputes the public parts of a stored secret.
#[frb(sync)]
pub fn load_identity(secret: Vec<u8>) -> Result<Identity, LinkError> {
    StaticKey::from_secret_slice(&secret)
        .map(identity_of)
        .map_err(|e| LinkError {
            kind: LinkErrorKind::Invalid,
            detail: e.to_string(),
        })
}

fn identity_of(k: StaticKey) -> Identity {
    Identity {
        secret: k.secret().to_vec(),
        public_key: k.public().to_vec(),
        id: k.device_id().to_hex(),
    }
}

/// Device ID (hex) and fingerprint of a public key.
#[frb(sync)]
pub fn key_id(public_key: Vec<u8>) -> Result<String, LinkError> {
    crate::link::device_id(&public_key).map(|d| d.to_hex())
}

#[frb(sync)]
pub fn key_fingerprint(public_key: Vec<u8>) -> Result<String, LinkError> {
    crate::link::device_id(&public_key).map(|d| d.fingerprint())
}

#[frb(sync)]
pub fn hex(bytes: Vec<u8>) -> String {
    to_hex(&bytes)
}

/// A parsed `beepbridge://pair` link.
pub struct PairLink {
    pub addresses: Vec<String>,
    pub port: u16,
    pub code: String,
    pub name: String,
}

#[frb(sync)]
pub fn parse_pair_link(uri: String) -> Option<PairLink> {
    PairUri::parse(&uri).ok().map(|u| PairLink {
        addresses: u.addrs.iter().map(|a| a.to_string()).collect(),
        port: u.port,
        code: u.code,
        name: u.name,
    })
}

/// Digits of a typed pairing code, or `None` when it is not 6 digits.
#[frb(sync)]
pub fn normalize_pair_code(input: String) -> Option<String> {
    bb_core::pair_uri::normalize_code(&input)
}

#[frb(sync)]
pub fn default_port() -> u16 {
    bb_core::pair_uri::DEFAULT_PORT
}

/// Largest valid `seq` (2^53 − 1).
#[frb(sync)]
pub fn max_seq() -> i64 {
    bb_core::msg::MAX_SEQ as i64
}

/// One connection to a PC. See `link::PhoneLink`.
#[frb(opaque)]
pub struct Link(crate::link::PhoneLink);

impl Link {
    #[frb(sync)]
    pub fn pair(code: String, secret: Vec<u8>, info: DeviceInfo) -> Result<Link, LinkError> {
        crate::link::PhoneLink::pair(&code, &secret, info, &SharedRng::os()).map(Link)
    }

    #[frb(sync)]
    pub fn session(secret: Vec<u8>, pc_public_key: Vec<u8>) -> Result<Link, LinkError> {
        crate::link::PhoneLink::session(&secret, &pc_public_key, &SharedRng::os()).map(Link)
    }

    #[frb(sync)]
    pub fn take_initial(&mut self) -> Vec<u8> {
        self.0.take_initial()
    }

    #[frb(sync)]
    pub fn push(&mut self, bytes: Vec<u8>) -> Result<Pushed, LinkError> {
        self.0.push(&bytes)
    }

    #[frb(sync)]
    pub fn hello(
        &mut self,
        info: DeviceInfo,
        next_seq: i64,
        unconfirmed: Vec<i64>,
        profiles_rev: i64,
    ) -> Result<Vec<u8>, LinkError> {
        self.0.hello(info, next_seq, &unconfirmed, profiles_rev)
    }

    #[allow(clippy::too_many_arguments)] // one per field of the message
    #[frb(sync)]
    pub fn scan(
        &mut self,
        seq: i64,
        code: String,
        format: String,
        at_ms: i64,
        profile: String,
        fields: HashMap<String, String>,
        release: Option<String>,
    ) -> Result<Vec<u8>, LinkError> {
        self.0
            .scan(seq, code, format, at_ms, profile, fields, release)
    }

    #[frb(sync)]
    pub fn ping(&mut self) -> Result<Vec<u8>, LinkError> {
        self.0.ping()
    }

    #[frb(sync)]
    pub fn cancel(&mut self, seq: i64) -> Result<Vec<u8>, LinkError> {
        self.0.cancel(seq)
    }

    /// Whether the PC understands `cancel` by release (protocol 1.1 or later).
    #[frb(sync)]
    pub fn can_cancel_release(&self) -> bool {
        self.0.can_cancel_release()
    }

    #[frb(sync)]
    pub fn cancel_release(&mut self, release: String) -> Result<Vec<u8>, LinkError> {
        self.0.cancel_release(release)
    }

    #[frb(sync)]
    pub fn rename(&mut self, name: String) -> Result<Vec<u8>, LinkError> {
        self.0.rename(name)
    }
}

#[frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
}

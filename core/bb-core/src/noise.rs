//! Shared Noise plumbing: protocol names, peer info and the transport wrapper.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::frame::MAX_FRAME;
use crate::ident::{DeviceId, KEY_LEN};

/// Pairing pattern (SPEC §5.2 step 5).
pub const PAIR_PATTERN: &str = "Noise_XXpsk3_25519_ChaChaPoly_BLAKE2s";
/// Session pattern (SPEC §5.3).
pub const SESSION_PATTERN: &str = "Noise_IK_25519_ChaChaPoly_BLAKE2s";
/// Prologue binding the protocol name and major version.
pub const PROLOGUE: &[u8] = b"beepbridge/1";
/// Prologue for the pairing handshake, so a pairing transcript can never pass as a session.
pub const PAIR_PROLOGUE: &[u8] = b"beepbridge/1 pair";

const TAG_LEN: usize = 16;
/// Largest plaintext that fits in one frame.
pub const MAX_PLAINTEXT: usize = MAX_FRAME - TAG_LEN;
/// Largest handshake message buffer.
const HS_BUF: usize = MAX_FRAME;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum HandshakeError {
    #[error("unexpected handshake message: {0}")]
    Protocol(&'static str),
    /// The pairing code did not match on both sides (or the exchange was tampered with).
    #[error("pairing failed: wrong code or tampered exchange")]
    WrongCode,
    #[error("handshake failed")]
    Crypto,
    /// Says what kind of mistake it is, never what the peer sent.
    #[error("invalid peer info: {0}")]
    PeerInfo(&'static str),
}

impl From<snow::Error> for HandshakeError {
    fn from(_: snow::Error) -> Self {
        HandshakeError::Crypto
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum TransportError {
    #[error("message too large")]
    TooLarge,
    #[error("decryption failed")]
    Decrypt,
}

/// Device information exchanged inside the pairing handshake (SPEC §5.2 step 6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerInfo {
    pub name: String,
    pub platform: String,
    pub app: String,
}

impl PeerInfo {
    pub(crate) fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("peer info serializes")
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, HandshakeError> {
        let info: PeerInfo = serde_json::from_slice(bytes)
            .map_err(|e| HandshakeError::PeerInfo(crate::msg::error_class(&e)))?;
        let ok = |s: &str, max: usize| {
            !s.trim().is_empty() && s.chars().count() <= max && !s.chars().any(char::is_control)
        };
        if !ok(&info.name, crate::msg::MAX_NAME_CHARS)
            || !ok(&info.platform, crate::msg::MAX_ID_CHARS)
            || !ok(&info.app, crate::msg::MAX_ID_CHARS)
        {
            return Err(HandshakeError::PeerInfo("field empty or too long"));
        }
        Ok(info)
    }
}

/// An established, encrypted channel. Messages must be decrypted in the order they were
/// sent; any reordering, replay or tampering fails decryption and ends the session.
pub struct Transport {
    inner: snow::TransportState,
}

impl std::fmt::Debug for Transport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Transport")
    }
}

impl Transport {
    pub(crate) fn new(inner: snow::TransportState) -> Self {
        Self { inner }
    }

    pub fn encrypt(&mut self, plaintext: &[u8]) -> Result<Vec<u8>, TransportError> {
        if plaintext.len() > MAX_PLAINTEXT {
            return Err(TransportError::TooLarge);
        }
        let mut out = vec![0u8; plaintext.len() + TAG_LEN];
        let n = self
            .inner
            .write_message(plaintext, &mut out)
            .map_err(|_| TransportError::TooLarge)?;
        out.truncate(n);
        Ok(out)
    }

    pub fn decrypt(&mut self, ciphertext: &[u8]) -> Result<Vec<u8>, TransportError> {
        if ciphertext.len() > MAX_FRAME {
            return Err(TransportError::TooLarge);
        }
        let mut out = vec![0u8; ciphertext.len()];
        let n = self
            .inner
            .read_message(ciphertext, &mut out)
            .map_err(|_| TransportError::Decrypt)?;
        out.truncate(n);
        Ok(out)
    }

    /// The peer's static public key.
    pub fn remote_static(&self) -> Option<[u8; KEY_LEN]> {
        self.inner
            .get_remote_static()
            .and_then(|k| k.try_into().ok())
    }

    pub fn remote_id(&self) -> Option<DeviceId> {
        self.remote_static().map(|k| DeviceId::of(&k))
    }
}

pub(crate) fn write(
    hs: &mut snow::HandshakeState,
    payload: &[u8],
) -> Result<Vec<u8>, HandshakeError> {
    let mut buf = vec![0u8; HS_BUF];
    let n = hs.write_message(payload, &mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

pub(crate) fn read(hs: &mut snow::HandshakeState, message: &[u8]) -> Result<Vec<u8>, snow::Error> {
    let mut buf = vec![0u8; HS_BUF];
    let n = hs.read_message(message, &mut buf)?;
    buf.truncate(n);
    Ok(buf)
}

pub(crate) fn remote_static(hs: &snow::HandshakeState) -> Result<[u8; KEY_LEN], HandshakeError> {
    hs.get_remote_static()
        .and_then(|k| k.try_into().ok())
        .ok_or(HandshakeError::Crypto)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_peer_info_error_never_repeats_what_was_received() {
        for json in [
            r#"{"name":8412345678905,"platform":"a","app":"1"}"#,
            r#""SECRET-NAME""#,
            r#"{"name":"SECRET-NAME""#,
        ] {
            let e = PeerInfo::decode(json.as_bytes()).unwrap_err();
            let said = format!("{e} {e:?}");
            assert!(
                !said.contains("SECRET") && !said.contains("8412345678905"),
                "{said}"
            );
        }
    }
}

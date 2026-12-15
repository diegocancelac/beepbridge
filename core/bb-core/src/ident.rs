//! Static keys and device IDs (SPEC §5.2 step 7, §5.4).

use std::fmt;

use blake2::Digest;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::rng::SharedRng;

pub const KEY_LEN: usize = 32;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum KeyError {
    #[error("a key must be {KEY_LEN} bytes")]
    Length,
    #[error("invalid hex")]
    Hex,
}

/// Long-term X25519 key pair.
#[derive(Clone, PartialEq, Eq)]
pub struct StaticKey {
    secret: [u8; KEY_LEN],
    public: [u8; KEY_LEN],
}

impl fmt::Debug for StaticKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StaticKey")
            .field("public", &to_hex(&self.public))
            .finish_non_exhaustive()
    }
}

impl StaticKey {
    pub fn generate(rng: &SharedRng) -> Self {
        let mut secret = [0u8; KEY_LEN];
        rng.fill(&mut secret);
        Self::from_secret(secret)
    }

    pub fn from_secret(secret: [u8; KEY_LEN]) -> Self {
        let mut dh = snow::resolvers::CryptoResolver::resolve_dh(
            &snow::resolvers::DefaultResolver,
            &snow::params::DHChoice::Curve25519,
        )
        .expect("curve25519 is compiled in");
        dh.set(&secret);
        let mut public = [0u8; KEY_LEN];
        public.copy_from_slice(dh.pubkey());
        // Keep the clamped form snow uses so round trips are exact.
        let mut clamped = [0u8; KEY_LEN];
        clamped.copy_from_slice(dh.privkey());
        Self {
            secret: clamped,
            public,
        }
    }

    pub fn from_secret_slice(secret: &[u8]) -> Result<Self, KeyError> {
        let s: [u8; KEY_LEN] = secret.try_into().map_err(|_| KeyError::Length)?;
        Ok(Self::from_secret(s))
    }

    pub fn secret(&self) -> &[u8; KEY_LEN] {
        &self.secret
    }

    pub fn public(&self) -> &[u8; KEY_LEN] {
        &self.public
    }

    pub fn device_id(&self) -> DeviceId {
        DeviceId::of(&self.public)
    }
}

/// First 16 bytes of BLAKE2s-256 of a static public key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(pub [u8; 16]);

impl DeviceId {
    pub fn of(public: &[u8; KEY_LEN]) -> Self {
        let digest = blake2::Blake2s256::digest(public);
        let mut id = [0u8; 16];
        id.copy_from_slice(&digest[..16]);
        Self(id)
    }

    /// Lowercase hex, 32 characters.
    pub fn to_hex(&self) -> String {
        to_hex(&self.0)
    }

    pub fn from_hex(s: &str) -> Result<Self, KeyError> {
        let v = from_hex(s)?;
        Ok(Self(v.try_into().map_err(|_| KeyError::Length)?))
    }

    /// Short ID used in mDNS TXT records: first 8 bytes, hex.
    pub fn short(&self) -> String {
        to_hex(&self.0[..8])
    }

    /// Fingerprint for visual comparison, e.g. `3F2A 9C01 7B44 E0D2`.
    pub fn fingerprint(&self) -> String {
        self.0[..8]
            .chunks(2)
            .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({})", self.to_hex())
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl Serialize for DeviceId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for DeviceId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        DeviceId::from_hex(&s).map_err(serde::de::Error::custom)
    }
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Result<Vec<u8>, KeyError> {
    if !s.len().is_multiple_of(2) || !s.is_ascii() {
        return Err(KeyError::Hex);
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| KeyError::Hex))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc7748_public_key() {
        // RFC 7748 §6.1, Alice.
        let secret: [u8; 32] =
            from_hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a")
                .unwrap()
                .try_into()
                .unwrap();
        let k = StaticKey::from_secret(secret);
        assert_eq!(
            to_hex(k.public()),
            "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a"
        );
        assert_eq!(StaticKey::from_secret(*k.secret()), k);
    }

    #[test]
    fn device_id_formats() {
        let k = StaticKey::generate(&SharedRng::deterministic_for_tests(9));
        let id = k.device_id();
        assert_eq!(id.to_hex().len(), 32);
        assert_eq!(DeviceId::from_hex(&id.to_hex()).unwrap(), id);
        assert_eq!(id.short().len(), 16);
        let fp = id.fingerprint();
        assert_eq!(fp.len(), 19);
        assert_eq!(fp.split(' ').count(), 4);
        let json = serde_json::to_string(&id).unwrap();
        assert_eq!(serde_json::from_str::<DeviceId>(&json).unwrap(), id);
    }

    #[test]
    fn hex_rejects_garbage() {
        assert!(from_hex("abc").is_err());
        assert!(from_hex("zz").is_err());
        assert!(from_hex("ña").is_err());
        assert!(DeviceId::from_hex("00").is_err());
    }
}

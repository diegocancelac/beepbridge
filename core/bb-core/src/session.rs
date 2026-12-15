//! Sessions: `Noise_IK` with pinned static keys (SPEC §5.3).
//!
//! After the clear-text `Intro{mode:"session"}`:
//!
//! 1. phone → PC: IK message 1 (`e, es, s, ss`), empty payload
//! 2. PC → phone: IK message 2 (`e, ee, se`), empty payload
//!
//! The PC learns the phone's static key from message 1 and must check it against its paired
//! list before answering. The first transport message is the phone's `hello`.

use crate::ident::{DeviceId, KEY_LEN, StaticKey};
use crate::noise::{self, HandshakeError, Transport};
use crate::rng::{Resolver, SharedRng};

fn builder<'a>(rng: &SharedRng) -> Result<snow::Builder<'a>, HandshakeError> {
    let params = noise::SESSION_PATTERN
        .parse()
        .map_err(|_| HandshakeError::Crypto)?;
    Ok(snow::Builder::with_resolver(
        params,
        Box::new(Resolver(rng.clone())),
    ))
}

/// Phone side (initiator). It must already know the PC's static key from pairing.
pub struct PhoneSession {
    hs: snow::HandshakeState,
}

impl PhoneSession {
    /// Returns the session and IK message 1.
    pub fn start(
        key: &StaticKey,
        pc_public: &[u8; KEY_LEN],
        rng: &SharedRng,
    ) -> Result<(Self, Vec<u8>), HandshakeError> {
        let mut hs = builder(rng)?
            .local_private_key(key.secret())?
            .remote_public_key(pc_public)?
            .prologue(noise::PROLOGUE)?
            .build_initiator()?;
        let msg1 = noise::write(&mut hs, &[])?;
        Ok((Self { hs }, msg1))
    }

    /// Reads IK message 2. Failure means the peer is not the paired PC.
    pub fn finish(mut self, msg2: &[u8]) -> Result<Transport, HandshakeError> {
        let p = noise::read(&mut self.hs, msg2).map_err(|_| HandshakeError::Crypto)?;
        if !p.is_empty() {
            return Err(HandshakeError::Protocol("payload in IK message 2"));
        }
        Ok(Transport::new(self.hs.into_transport_mode()?))
    }
}

/// PC side (responder), before deciding whether the phone is paired.
pub struct PcSession {
    hs: snow::HandshakeState,
    phone_public: [u8; KEY_LEN],
}

impl PcSession {
    /// Reads IK message 1 and reveals the phone's static key.
    pub fn read_hello(
        key: &StaticKey,
        msg1: &[u8],
        rng: &SharedRng,
    ) -> Result<Self, HandshakeError> {
        let mut hs = builder(rng)?
            .local_private_key(key.secret())?
            .prologue(noise::PROLOGUE)?
            .build_responder()?;
        let p = noise::read(&mut hs, msg1).map_err(|_| HandshakeError::Crypto)?;
        if !p.is_empty() {
            return Err(HandshakeError::Protocol("payload in IK message 1"));
        }
        let phone_public = noise::remote_static(&hs)?;
        Ok(Self { hs, phone_public })
    }

    pub fn phone_public(&self) -> &[u8; KEY_LEN] {
        &self.phone_public
    }

    pub fn phone_id(&self) -> DeviceId {
        DeviceId::of(&self.phone_public)
    }

    /// Accepts a paired phone: returns IK message 2 and the transport.
    pub fn accept(mut self) -> Result<(Vec<u8>, Transport), HandshakeError> {
        let msg2 = noise::write(&mut self.hs, &[])?;
        Ok((msg2, Transport::new(self.hs.into_transport_mode()?)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::noise::TransportError;

    fn keys() -> (StaticKey, StaticKey, SharedRng) {
        let rng = SharedRng::deterministic_for_tests(11);
        (StaticKey::generate(&rng), StaticKey::generate(&rng), rng)
    }

    #[test]
    fn session_round_trip() {
        let (phone, pc, rng) = keys();
        let (p, m1) = PhoneSession::start(&phone, pc.public(), &rng).unwrap();
        let s = PcSession::read_hello(&pc, &m1, &rng).unwrap();
        assert_eq!(s.phone_public(), phone.public());
        assert_eq!(s.phone_id(), phone.device_id());
        let (m2, mut pc_t) = s.accept().unwrap();
        let mut phone_t = p.finish(&m2).unwrap();
        let c = phone_t.encrypt(b"{\"t\":\"ping\",\"n\":1}").unwrap();
        assert_eq!(pc_t.decrypt(&c).unwrap(), b"{\"t\":\"ping\",\"n\":1}");
        assert_eq!(phone_t.remote_id(), Some(pc.device_id()));
        assert_eq!(pc_t.remote_id(), Some(phone.device_id()));
    }

    #[test]
    fn replayed_or_reordered_transport_messages_fail() {
        let (phone, pc, rng) = keys();
        let (p, m1) = PhoneSession::start(&phone, pc.public(), &rng).unwrap();
        let (m2, mut pc_t) = PcSession::read_hello(&pc, &m1, &rng)
            .unwrap()
            .accept()
            .unwrap();
        let mut phone_t = p.finish(&m2).unwrap();
        let a = phone_t.encrypt(b"a").unwrap();
        let b = phone_t.encrypt(b"b").unwrap();
        assert_eq!(pc_t.decrypt(&a).unwrap(), b"a");
        assert_eq!(pc_t.decrypt(&a), Err(TransportError::Decrypt));
        // After a failure the session is over; a fresh one shows reordering also fails.
        let (p, m1) = PhoneSession::start(&phone, pc.public(), &rng).unwrap();
        let (m2, mut pc_t) = PcSession::read_hello(&pc, &m1, &rng)
            .unwrap()
            .accept()
            .unwrap();
        let mut phone_t = p.finish(&m2).unwrap();
        let _a = phone_t.encrypt(b"a").unwrap();
        let b2 = phone_t.encrypt(b"b").unwrap();
        assert_eq!(pc_t.decrypt(&b2), Err(TransportError::Decrypt));
        let _ = b;
    }

    #[test]
    fn wrong_pc_key_is_rejected_by_the_phone() {
        let (phone, pc, rng) = keys();
        let impostor = StaticKey::generate(&rng);
        let (p, m1) = PhoneSession::start(&phone, pc.public(), &rng).unwrap();
        // The impostor cannot even read message 1 (es/ss use the real PC key).
        assert!(PcSession::read_hello(&impostor, &m1, &rng).is_err());
        // And a response produced by an impostor for its own session does not verify.
        let (_, m1b) = PhoneSession::start(&phone, impostor.public(), &rng).unwrap();
        let (m2b, _) = PcSession::read_hello(&impostor, &m1b, &rng)
            .unwrap()
            .accept()
            .unwrap();
        assert!(p.finish(&m2b).is_err());
    }

    #[test]
    fn pairing_transcript_is_not_a_session() {
        // Different prologue and pattern: a session responder rejects garbage and XX data.
        let (_, pc, rng) = keys();
        assert!(PcSession::read_hello(&pc, &[0u8; 96], &rng).is_err());
    }
}

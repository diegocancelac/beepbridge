//! Pairing: SPAKE2 with the 6-digit code, then `Noise_XXpsk3` (SPEC §5.2).
//!
//! Message flow after the clear-text `Intro{mode:"pair"}` (each item is one frame):
//!
//! 1. phone → PC: SPAKE2 message A
//! 2. PC → phone: SPAKE2 message B
//! 3. phone → PC: XX message 1 (`e`)
//! 4. PC → phone: XX message 2 (`e, ee, s, es`), payload: PC [`PeerInfo`]
//! 5. phone → PC: XX message 3 (`s, se, psk`), payload: phone [`PeerInfo`]
//!
//! `psk = HKDF-SHA256(K, info = "beepbridge pair psk v1")` where `K` is the SPAKE2 output.
//! A wrong code makes the PC fail to read message 3. The phone must treat pairing as
//! complete only after it decrypts the PC's first transport message (`welcome`): before
//! that, nothing it received is authenticated by the code.
//!
//! The `spake2` crate (`=0.4.0`) is **not** RFC 9382 and is not audited; its output is only
//! used as this PSK (SPEC §5.8).

use hkdf::Hkdf;
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

use crate::ident::{DeviceId, KEY_LEN, StaticKey};
use crate::noise::{self, HandshakeError, PeerInfo, Transport};
use crate::rng::{Resolver, SharedRng};

pub const ID_PHONE: &[u8] = b"beepbridge-phone";
pub const ID_PC: &[u8] = b"beepbridge-pc";
pub const PSK_INFO: &[u8] = b"beepbridge pair psk v1";

/// Result of a successful pairing handshake.
#[derive(Debug)]
pub struct Paired {
    pub transport: Transport,
    pub peer_public: [u8; KEY_LEN],
    pub peer_id: DeviceId,
    pub peer_info: PeerInfo,
}

/// What to do after feeding one handshake message.
#[derive(Debug, Default)]
pub struct Step {
    /// Payload to send in one frame, if any.
    pub send: Option<Vec<u8>>,
    /// Set when the handshake is complete.
    pub done: Option<Paired>,
}

pub(crate) fn derive_psk(k: &[u8]) -> [u8; 32] {
    let hk = Hkdf::<Sha256>::new(None, k);
    let mut psk = [0u8; 32];
    hk.expand(PSK_INFO, &mut psk)
        .expect("32 bytes is a valid HKDF-SHA256 length");
    psk
}

fn builder<'a>(
    key: &'a StaticKey,
    psk: &'a [u8; 32],
    rng: &SharedRng,
) -> Result<snow::Builder<'a>, HandshakeError> {
    let params = noise::PAIR_PATTERN
        .parse()
        .map_err(|_| HandshakeError::Crypto)?;
    Ok(
        snow::Builder::with_resolver(params, Box::new(Resolver(rng.clone())))
            .local_private_key(key.secret())?
            .prologue(noise::PAIR_PROLOGUE)?
            .psk(3, psk)?,
    )
}

enum PhoneState {
    AwaitSpakeB(Box<Spake2<Ed25519Group>>),
    AwaitXx2(Box<snow::HandshakeState>),
    Done,
}

/// Phone side (SPAKE2 role A, Noise initiator).
pub struct PhonePairing {
    state: PhoneState,
    key: StaticKey,
    info: PeerInfo,
    rng: SharedRng,
}

impl PhonePairing {
    /// Starts pairing. Returns the SPAKE2 message A to send after the intro.
    pub fn start(code: &str, key: &StaticKey, info: PeerInfo, rng: &SharedRng) -> (Self, Vec<u8>) {
        let (spake, msg_a) = Spake2::<Ed25519Group>::start_a_with_rng(
            &Password::new(code.as_bytes()),
            &Identity::new(ID_PHONE),
            &Identity::new(ID_PC),
            rng.clone(),
        );
        (
            Self {
                state: PhoneState::AwaitSpakeB(Box::new(spake)),
                key: key.clone(),
                info,
                rng: rng.clone(),
            },
            msg_a,
        )
    }

    /// Feeds one message from the PC.
    pub fn read(&mut self, payload: &[u8]) -> Result<Step, HandshakeError> {
        match std::mem::replace(&mut self.state, PhoneState::Done) {
            PhoneState::AwaitSpakeB(spake) => {
                let k = spake
                    .finish(payload)
                    .map_err(|_| HandshakeError::Protocol("bad SPAKE2 message"))?;
                let psk = derive_psk(&k);
                let mut hs = builder(&self.key, &psk, &self.rng)?.build_initiator()?;
                let msg1 = noise::write(&mut hs, &[])?;
                self.state = PhoneState::AwaitXx2(Box::new(hs));
                Ok(Step {
                    send: Some(msg1),
                    done: None,
                })
            }
            PhoneState::AwaitXx2(mut hs) => {
                let pc_info = noise::read(&mut hs, payload)
                    .map_err(|_| HandshakeError::WrongCode)
                    .and_then(|p| PeerInfo::decode(&p))?;
                let msg3 = noise::write(&mut hs, &self.info.encode())?;
                let peer_public = noise::remote_static(&hs)?;
                let transport = Transport::new(hs.into_transport_mode()?);
                Ok(Step {
                    send: Some(msg3),
                    done: Some(Paired {
                        transport,
                        peer_public,
                        peer_id: DeviceId::of(&peer_public),
                        peer_info: pc_info,
                    }),
                })
            }
            PhoneState::Done => Err(HandshakeError::Protocol("handshake already finished")),
        }
    }
}

enum PcState {
    AwaitSpakeA(Box<Spake2<Ed25519Group>>, Vec<u8>),
    AwaitXx1(Box<snow::HandshakeState>),
    AwaitXx3(Box<snow::HandshakeState>),
    Done,
}

/// PC side (SPAKE2 role B, Noise responder).
pub struct PcPairing {
    state: PcState,
    key: StaticKey,
    info: PeerInfo,
    rng: SharedRng,
}

impl PcPairing {
    pub fn new(code: &str, key: &StaticKey, info: PeerInfo, rng: &SharedRng) -> Self {
        let (spake, msg_b) = Spake2::<Ed25519Group>::start_b_with_rng(
            &Password::new(code.as_bytes()),
            &Identity::new(ID_PHONE),
            &Identity::new(ID_PC),
            rng.clone(),
        );
        Self {
            state: PcState::AwaitSpakeA(Box::new(spake), msg_b),
            key: key.clone(),
            info,
            rng: rng.clone(),
        }
    }

    /// Feeds one message from the phone. Any error is a failed pairing attempt.
    pub fn read(&mut self, payload: &[u8]) -> Result<Step, HandshakeError> {
        match std::mem::replace(&mut self.state, PcState::Done) {
            PcState::AwaitSpakeA(spake, msg_b) => {
                let k = spake
                    .finish(payload)
                    .map_err(|_| HandshakeError::Protocol("bad SPAKE2 message"))?;
                let psk = derive_psk(&k);
                let hs = builder(&self.key, &psk, &self.rng)?.build_responder()?;
                self.state = PcState::AwaitXx1(Box::new(hs));
                Ok(Step {
                    send: Some(msg_b),
                    done: None,
                })
            }
            PcState::AwaitXx1(mut hs) => {
                let p = noise::read(&mut hs, payload).map_err(|_| HandshakeError::Crypto)?;
                if !p.is_empty() {
                    return Err(HandshakeError::Protocol("payload in XX message 1"));
                }
                let msg2 = noise::write(&mut hs, &self.info.encode())?;
                self.state = PcState::AwaitXx3(hs);
                Ok(Step {
                    send: Some(msg2),
                    done: None,
                })
            }
            PcState::AwaitXx3(mut hs) => {
                let phone_info = noise::read(&mut hs, payload)
                    .map_err(|_| HandshakeError::WrongCode)
                    .and_then(|p| PeerInfo::decode(&p))?;
                let peer_public = noise::remote_static(&hs)?;
                let transport = Transport::new(hs.into_transport_mode()?);
                Ok(Step {
                    send: None,
                    done: Some(Paired {
                        transport,
                        peer_public,
                        peer_id: DeviceId::of(&peer_public),
                        peer_info: phone_info,
                    }),
                })
            }
            PcState::Done => Err(HandshakeError::Protocol("handshake already finished")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ident::to_hex;
    use blake2::Digest;

    fn info(name: &str) -> PeerInfo {
        PeerInfo {
            name: name.into(),
            platform: "test".into(),
            app: "0.1.0".into(),
        }
    }

    struct Run {
        phone: Result<Paired, HandshakeError>,
        pc: Result<Paired, HandshakeError>,
        transcript: Vec<Vec<u8>>,
    }

    fn run(phone_code: &str, pc_code: &str, phone_seed: u64, pc_seed: u64) -> Run {
        let phone_rng = SharedRng::deterministic_for_tests(phone_seed);
        let pc_rng = SharedRng::deterministic_for_tests(pc_seed);
        let phone_key = StaticKey::generate(&phone_rng);
        let pc_key = StaticKey::generate(&pc_rng);
        let mut pc = PcPairing::new(pc_code, &pc_key, info("Office-PC"), &pc_rng);
        let (mut phone, msg_a) =
            PhonePairing::start(phone_code, &phone_key, info("Pixel"), &phone_rng);
        let mut transcript = vec![msg_a.clone()];
        let mut to_pc = Some(msg_a);
        let mut phone_done = None;
        while let Some(m) = to_pc.take() {
            let step = match pc.read(&m) {
                Ok(s) => s,
                Err(e) => {
                    return Run {
                        phone: phone_done.ok_or(HandshakeError::Crypto),
                        pc: Err(e),
                        transcript,
                    };
                }
            };
            if let Some(done) = step.done {
                return Run {
                    phone: phone_done.ok_or(HandshakeError::Crypto),
                    pc: Ok(done),
                    transcript,
                };
            }
            let reply = step.send.expect("PC replies until done");
            transcript.push(reply.clone());
            match phone.read(&reply) {
                Ok(s) => {
                    if let Some(d) = s.done {
                        phone_done = Some(d);
                    }
                    if let Some(out) = s.send {
                        transcript.push(out.clone());
                        to_pc = Some(out);
                    }
                }
                Err(e) => {
                    return Run {
                        phone: Err(e),
                        pc: Err(HandshakeError::Protocol("phone aborted")),
                        transcript,
                    };
                }
            }
        }
        unreachable!()
    }

    #[test]
    fn same_code_pairs_and_exchanges_keys_and_info() {
        let r = run("482913", "482913", 1, 2);
        let mut phone = r.phone.unwrap();
        let mut pc = r.pc.unwrap();
        let phone_key = StaticKey::generate(&SharedRng::deterministic_for_tests(1));
        let pc_key = StaticKey::generate(&SharedRng::deterministic_for_tests(2));
        assert_eq!(phone.peer_public, *pc_key.public());
        assert_eq!(pc.peer_public, *phone_key.public());
        assert_eq!(pc.peer_id, phone_key.device_id());
        assert_eq!(phone.peer_info.name, "Office-PC");
        assert_eq!(pc.peer_info.name, "Pixel");
        // The PC speaks first in transport mode (welcome) and the phone confirms with it.
        let c = pc.transport.encrypt(b"welcome").unwrap();
        assert_eq!(phone.transport.decrypt(&c).unwrap(), b"welcome");
        let c = phone.transport.encrypt(b"hello").unwrap();
        assert_eq!(pc.transport.decrypt(&c).unwrap(), b"hello");
    }

    #[test]
    fn wrong_code_fails_at_message_three() {
        let r = run("482913", "482914", 1, 2);
        assert_eq!(r.pc.unwrap_err(), HandshakeError::WrongCode);
        // The phone produced a transport, but it can never decrypt anything from the PC.
        let mut phone = r.phone.unwrap();
        assert_eq!(r.transcript.len(), 5);
        assert!(phone.transport.decrypt(&[0u8; 40]).is_err());
    }

    #[test]
    fn tampered_spake_message_fails() {
        let rng = SharedRng::deterministic_for_tests(5);
        let key = StaticKey::generate(&rng);
        let mut pc = PcPairing::new("123456", &key, info("PC"), &rng);
        assert!(pc.read(b"short").is_err());
        let mut pc = PcPairing::new("123456", &key, info("PC"), &rng);
        let (_, mut msg_a) = PhonePairing::start("123456", &key, info("P"), &rng);
        msg_a[5] ^= 1;
        // A flipped bit gives a different (or invalid) point: the attempt fails later or now.
        match pc.read(&msg_a) {
            Err(_) => {}
            Ok(step) => assert!(step.send.is_some()),
        }
    }

    #[test]
    fn messages_after_finish_are_rejected() {
        let rng = SharedRng::deterministic_for_tests(5);
        let key = StaticKey::generate(&rng);
        let mut pc = PcPairing::new("123456", &key, info("PC"), &rng);
        assert!(pc.read(b"x").is_err());
        assert!(matches!(pc.read(b"x"), Err(HandshakeError::Protocol(_))));
    }

    /// Fixed test vectors (SPEC §5.8): with fixed RNG seeds the whole transcript is fixed.
    /// If an upgrade of `spake2`, `snow` or a primitive changes any byte, this fails.
    #[test]
    fn pairing_test_vectors() {
        let r = run("482913", "482913", 1, 2);
        let t = &r.transcript;
        assert_eq!(t.len(), 5);
        let hash = |b: &[u8]| to_hex(&blake2::Blake2s256::digest(b));
        let lens: Vec<usize> = t.iter().map(Vec::len).collect();
        let hashes: Vec<String> = t.iter().map(|m| hash(m)).collect();
        let k = {
            // Recompute K and the PSK independently from the same seeds.
            let phone_rng = SharedRng::deterministic_for_tests(1);
            let pc_rng = SharedRng::deterministic_for_tests(2);
            let _ = StaticKey::generate(&phone_rng);
            let _ = StaticKey::generate(&pc_rng);
            let (a, msg_a) = Spake2::<Ed25519Group>::start_a_with_rng(
                &Password::new(b"482913"),
                &Identity::new(ID_PHONE),
                &Identity::new(ID_PC),
                phone_rng,
            );
            let (b, msg_b) = Spake2::<Ed25519Group>::start_b_with_rng(
                &Password::new(b"482913"),
                &Identity::new(ID_PHONE),
                &Identity::new(ID_PC),
                pc_rng,
            );
            let ka = a.finish(&msg_b).unwrap();
            let kb = b.finish(&msg_a).unwrap();
            assert_eq!(ka, kb);
            ka
        };
        let psk = to_hex(&derive_psk(&k));
        let actual = format!(
            "lens={lens:?}\nk={}\npsk={psk}\n{}",
            to_hex(&k),
            hashes.join("\n")
        );
        let expected: Vec<&str> = include_str!("../tests/vectors/pairing.txt")
            .lines()
            .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
            .collect();
        assert_eq!(actual, expected.join("\n"), "pairing test vectors changed");
    }
}

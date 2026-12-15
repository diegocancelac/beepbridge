//! The clear-text `Intro` frame that opens every connection (SPEC §5.2, §5.3).

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Magic string identifying protocol 1.
pub const MAGIC: &str = "BBR1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// SPAKE2 + `Noise_XXpsk3` pairing.
    Pair,
    /// `Noise_IK` session with pinned keys.
    Session,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intro {
    pub magic: String,
    pub mode: Mode,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum IntroError {
    #[error("not a BeepBridge intro")]
    NotIntro,
    #[error("unsupported protocol magic {0:?}")]
    Magic(String),
}

impl Intro {
    pub fn new(mode: Mode) -> Self {
        Self {
            magic: MAGIC.into(),
            mode,
        }
    }

    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("intro always serializes")
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, IntroError> {
        let intro: Intro = serde_json::from_slice(bytes).map_err(|_| IntroError::NotIntro)?;
        if intro.magic != MAGIC {
            return Err(IntroError::Magic(intro.magic));
        }
        Ok(intro)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let bytes = Intro::new(Mode::Pair).encode();
        assert_eq!(bytes, br#"{"magic":"BBR1","mode":"pair"}"#);
        assert_eq!(Intro::decode(&bytes).unwrap().mode, Mode::Pair);
    }

    #[test]
    fn rejects_other_magic_and_garbage() {
        assert_eq!(
            Intro::decode(br#"{"magic":"BBR2","mode":"pair"}"#),
            Err(IntroError::Magic("BBR2".into()))
        );
        assert_eq!(Intro::decode(b"GET / HTTP/1.1"), Err(IntroError::NotIntro));
        assert_eq!(
            Intro::decode(br#"{"magic":"BBR1","mode":"admin"}"#),
            Err(IntroError::NotIntro)
        );
    }
}

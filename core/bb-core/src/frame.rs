//! Length-prefixed framing (SPEC §6.1).
//!
//! Every frame on the wire is a 2-byte big-endian length followed by that many bytes of
//! payload. Payloads are never empty and never longer than [`MAX_FRAME`] bytes, which is
//! also the largest Noise message.

use thiserror::Error;

/// Largest payload a frame can carry.
pub const MAX_FRAME: usize = 65535;

/// Framing errors. Any of them is fatal for the connection.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum FrameError {
    #[error("frame payload is empty")]
    Empty,
    #[error("frame payload of {0} bytes exceeds {MAX_FRAME}")]
    TooLarge(usize),
}

/// Encodes one payload as a frame.
pub fn encode(payload: &[u8]) -> Result<Vec<u8>, FrameError> {
    if payload.is_empty() {
        return Err(FrameError::Empty);
    }
    if payload.len() > MAX_FRAME {
        return Err(FrameError::TooLarge(payload.len()));
    }
    let mut out = Vec::with_capacity(payload.len() + 2);
    out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    out.extend_from_slice(payload);
    Ok(out)
}

/// Incremental frame decoder: push received bytes, pop complete payloads.
#[derive(Debug, Default)]
pub struct FrameDecoder {
    buf: Vec<u8>,
    start: usize,
}

impl FrameDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends bytes received from the socket.
    pub fn push(&mut self, bytes: &[u8]) {
        if self.start > 0 && self.start == self.buf.len() {
            self.buf.clear();
            self.start = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// Returns the next complete payload, `Ok(None)` if more bytes are needed.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        let pending = &self.buf[self.start..];
        if pending.len() < 2 {
            return Ok(None);
        }
        let len = u16::from_be_bytes([pending[0], pending[1]]) as usize;
        if len == 0 {
            return Err(FrameError::Empty);
        }
        if pending.len() < 2 + len {
            return Ok(None);
        }
        let payload = pending[2..2 + len].to_vec();
        self.start += 2 + len;
        if self.start == self.buf.len() {
            self.buf.clear();
            self.start = 0;
        } else if self.start > 2 * (MAX_FRAME + 2) {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        Ok(Some(payload))
    }

    /// Bytes received but not yet returned as frames.
    pub fn buffered(&self) -> usize {
        self.buf.len() - self.start
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn round_trip_single() {
        let f = encode(b"hello").unwrap();
        assert_eq!(f, [0, 5, b'h', b'e', b'l', b'l', b'o']);
        let mut d = FrameDecoder::new();
        d.push(&f);
        assert_eq!(d.next_frame().unwrap().unwrap(), b"hello");
        assert_eq!(d.next_frame().unwrap(), None);
        assert_eq!(d.buffered(), 0);
    }

    #[test]
    fn rejects_empty_and_oversized() {
        assert_eq!(encode(b""), Err(FrameError::Empty));
        assert_eq!(
            encode(&vec![0; MAX_FRAME + 1]),
            Err(FrameError::TooLarge(MAX_FRAME + 1))
        );
        assert!(encode(&vec![0; MAX_FRAME]).is_ok());
        let mut d = FrameDecoder::new();
        d.push(&[0, 0]);
        assert_eq!(d.next_frame(), Err(FrameError::Empty));
    }

    #[test]
    fn partial_header_waits() {
        let mut d = FrameDecoder::new();
        d.push(&[0]);
        assert_eq!(d.next_frame().unwrap(), None);
        d.push(&[2, 1]);
        assert_eq!(d.next_frame().unwrap(), None);
        d.push(&[2]);
        assert_eq!(d.next_frame().unwrap().unwrap(), [1, 2]);
    }

    proptest! {
        #[test]
        fn any_split_yields_same_frames(
            payloads in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..300), 1..20),
            cuts in prop::collection::vec(1usize..64, 1..50),
        ) {
            let wire: Vec<u8> = payloads.iter().flat_map(|p| encode(p).unwrap()).collect();
            let mut d = FrameDecoder::new();
            let mut out = Vec::new();
            let mut pos = 0;
            let mut i = 0;
            while pos < wire.len() {
                let n = cuts[i % cuts.len()].min(wire.len() - pos);
                d.push(&wire[pos..pos + n]);
                pos += n;
                i += 1;
                while let Some(f) = d.next_frame().unwrap() {
                    out.push(f);
                }
            }
            prop_assert_eq!(out, payloads);
            prop_assert_eq!(d.buffered(), 0);
        }

        #[test]
        fn decoder_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..2000)) {
            let mut d = FrameDecoder::new();
            d.push(&bytes);
            while let Ok(Some(_)) = d.next_frame() {}
        }
    }
}

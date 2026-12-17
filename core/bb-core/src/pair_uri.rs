//! Pairing code and pairing URI (SPEC §5.2 steps 1–2).
//!
//! The QR contains exactly the data that manual entry asks for: addresses, port, code and
//! the PC's display name. Both paths run the same handshake.

use std::net::IpAddr;

use rand_core::RngCore;
use thiserror::Error;

use crate::rng::SharedRng;

pub const SCHEME_PREFIX: &str = "beepbridge://pair?";
pub const DEFAULT_PORT: u16 = 47120;
pub const CODE_DIGITS: usize = 6;
const MAX_ADDRS: usize = 8;

/// Generates a uniformly random 6-digit code.
pub fn generate_code(rng: &SharedRng) -> String {
    let mut rng = rng.clone();
    loop {
        // Rejection sampling keeps the distribution uniform.
        let v = rng.next_u32();
        if v < u32::MAX - (u32::MAX % 1_000_000) {
            return format!("{:06}", v % 1_000_000);
        }
    }
}

/// `482913` → `482 913`.
pub fn format_code(code: &str) -> String {
    if code.len() == CODE_DIGITS {
        format!("{} {}", &code[..3], &code[3..])
    } else {
        code.to_owned()
    }
}

/// Removes spaces and dashes; returns `None` unless exactly six ASCII digits remain.
pub fn normalize_code(input: &str) -> Option<String> {
    let digits: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    (digits.len() == CODE_DIGITS && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairUri {
    pub addrs: Vec<IpAddr>,
    pub port: u16,
    pub code: String,
    pub name: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum UriError {
    #[error("not a BeepBridge pairing link")]
    Scheme,
    #[error("unsupported pairing link version")]
    Version,
    #[error("missing or invalid {0}")]
    Field(&'static str),
}

impl PairUri {
    pub fn to_uri(&self) -> String {
        let addrs: Vec<String> = self.addrs.iter().map(|a| a.to_string()).collect();
        format!(
            "{SCHEME_PREFIX}v=1&a={}&p={}&c={}&n={}",
            addrs.join(","),
            self.port,
            self.code,
            percent_encode(&self.name)
        )
    }

    pub fn parse(uri: &str) -> Result<Self, UriError> {
        let query = uri
            .trim()
            .strip_prefix(SCHEME_PREFIX)
            .ok_or(UriError::Scheme)?;
        let (mut v, mut a, mut p, mut c, mut n) = (None, None, None, None, None);
        for pair in query.split('&') {
            let (k, val) = pair.split_once('=').unwrap_or((pair, ""));
            match k {
                "v" => v = Some(val),
                "a" => a = Some(val),
                "p" => p = Some(val),
                "c" => c = Some(val),
                "n" => n = Some(val),
                _ => {} // Unknown keys from newer versions are ignored.
            }
        }
        if v != Some("1") {
            return Err(UriError::Version);
        }
        let addrs: Vec<IpAddr> = a
            .ok_or(UriError::Field("addresses"))?
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().map_err(|_| UriError::Field("addresses")))
            .collect::<Result<_, _>>()?;
        if addrs.is_empty() || addrs.len() > MAX_ADDRS {
            return Err(UriError::Field("addresses"));
        }
        let port: u16 = p
            .and_then(|p| p.parse().ok())
            .filter(|p| *p != 0)
            .ok_or(UriError::Field("port"))?;
        let code = c.and_then(normalize_code).ok_or(UriError::Field("code"))?;
        let name = n
            .and_then(percent_decode)
            .filter(|n| !n.trim().is_empty() && n.chars().count() <= crate::msg::MAX_NAME_CHARS)
            .ok_or(UriError::Field("name"))?;
        Ok(Self {
            addrs,
            port,
            code,
            name,
        })
    }
}

fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => {
                let hex = s.get(i + 1..i + 3)?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    let s = String::from_utf8(out).ok()?;
    (!s.chars().any(char::is_control)).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn spec_example() {
        let u = PairUri::parse(
            "beepbridge://pair?v=1&a=192.168.1.20,10.0.0.5&p=47120&c=482913&n=Office-PC",
        )
        .unwrap();
        assert_eq!(u.addrs.len(), 2);
        assert_eq!(u.port, 47120);
        assert_eq!(u.code, "482913");
        assert_eq!(u.name, "Office-PC");
        assert_eq!(
            u.to_uri(),
            "beepbridge://pair?v=1&a=192.168.1.20,10.0.0.5&p=47120&c=482913&n=Office-PC"
        );
    }

    #[test]
    fn names_and_ipv6_round_trip() {
        let u = PairUri {
            addrs: vec!["fe80::1".parse().unwrap(), "192.168.0.2".parse().unwrap()],
            port: 47121,
            code: "000123".into(),
            name: "Office PC".into(),
        };
        assert_eq!(PairUri::parse(&u.to_uri()).unwrap(), u);
    }

    #[test]
    fn rejects_bad_links() {
        assert_eq!(PairUri::parse("https://example.com"), Err(UriError::Scheme));
        assert_eq!(
            PairUri::parse("beepbridge://pair?v=2&a=10.0.0.1&p=1&c=123456&n=x"),
            Err(UriError::Version)
        );
        assert_eq!(
            PairUri::parse("beepbridge://pair?v=1&a=nope&p=1&c=123456&n=x"),
            Err(UriError::Field("addresses"))
        );
        assert_eq!(
            PairUri::parse("beepbridge://pair?v=1&a=10.0.0.1&p=0&c=123456&n=x"),
            Err(UriError::Field("port"))
        );
        assert_eq!(
            PairUri::parse("beepbridge://pair?v=1&a=10.0.0.1&p=1&c=12345&n=x"),
            Err(UriError::Field("code"))
        );
        assert_eq!(
            PairUri::parse("beepbridge://pair?v=1&a=10.0.0.1&p=1&c=123456&n=%0A"),
            Err(UriError::Field("name"))
        );
    }

    #[test]
    fn code_helpers() {
        assert_eq!(format_code("482913"), "482 913");
        assert_eq!(normalize_code(" 482 913 ").as_deref(), Some("482913"));
        assert_eq!(normalize_code("482-913").as_deref(), Some("482913"));
        assert_eq!(normalize_code("48291"), None);
        assert_eq!(normalize_code("４８２９１３"), None);
        let rng = SharedRng::deterministic_for_tests(3);
        for _ in 0..100 {
            let c = generate_code(&rng);
            assert!(normalize_code(&c).is_some());
        }
    }

    proptest! {
        #[test]
        fn parse_never_panics(s in ".{0,120}") {
            let _ = PairUri::parse(&format!("{SCHEME_PREFIX}{s}"));
        }

        #[test]
        fn any_name_round_trips(name in "[^\u{0}-\u{1f}\u{7f}-\u{9f}]{1,64}") {
            prop_assume!(!name.trim().is_empty());
            let u = PairUri {
                addrs: vec!["10.1.2.3".parse().unwrap()],
                port: DEFAULT_PORT,
                code: "999999".into(),
                name,
            };
            prop_assert_eq!(PairUri::parse(&u.to_uri()).unwrap(), u);
        }
    }
}

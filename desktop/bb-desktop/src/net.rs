//! Network helpers: source address policy (SPEC P11), local addresses for the pairing QR,
//! and framed I/O over a TCP stream.

use std::io;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

use bb_core::frame::{self, FrameDecoder};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

/// Private (RFC 1918 / unique local), link-local or loopback.
pub fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_private_v4(v4);
            }
            v6.is_loopback()
                || (v6.segments()[0] & 0xffc0) == 0xfe80
                || (v6.segments()[0] & 0xfe00) == 0xfc00
        }
    }
}

fn is_private_v4(v4: Ipv4Addr) -> bool {
    v4.is_private() || v4.is_link_local() || v4.is_loopback()
}

/// Interface names that are almost never the LAN a phone is on.
fn is_virtual(name: &str) -> bool {
    [
        "docker", "br-", "veth", "virbr", "vmnet", "vboxnet", "lo", "tun", "tap", "wg", "zt",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// Candidate LAN addresses for the pairing link: private IPv4 first (192.168, then 10, then
/// 172.16/12), then link-local; virtual and loopback interfaces last or not at all.
pub fn local_addresses() -> Vec<IpAddr> {
    let Ok(ifaces) = if_addrs::get_if_addrs() else {
        return vec![];
    };
    let mut v: Vec<(u8, IpAddr)> = ifaces
        .into_iter()
        .filter(|i| !i.is_loopback())
        .filter_map(|i| {
            let ip = i.ip();
            let IpAddr::V4(v4) = ip else {
                return None;
            };
            if !is_private_v4(v4) {
                return None;
            }
            let o = v4.octets();
            let mut rank = match o[0] {
                192 => 0,
                10 => 1,
                172 => 2,
                _ => 3,
            };
            if is_virtual(&i.name) {
                rank += 10;
            }
            Some((rank, ip))
        })
        .collect();
    v.sort();
    v.dedup_by(|a, b| a.1 == b.1);
    v.into_iter().map(|(_, ip)| ip).take(4).collect()
}

/// Reads and writes frames on a TCP stream.
pub struct FramedStream {
    stream: TcpStream,
    decoder: FrameDecoder,
    buf: Vec<u8>,
}

impl FramedStream {
    pub fn new(stream: TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        Self {
            stream,
            decoder: FrameDecoder::new(),
            buf: vec![0; 16 * 1024],
        }
    }

    /// Next frame, or `Ok(None)` on a clean close.
    pub async fn read(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            match self.decoder.next_frame() {
                Ok(Some(f)) => return Ok(Some(f)),
                Ok(None) => {}
                Err(e) => return Err(io::Error::new(io::ErrorKind::InvalidData, e)),
            }
            let n = self.stream.read(&mut self.buf).await?;
            if n == 0 {
                return Ok(None);
            }
            self.decoder.push(&self.buf[..n]);
        }
    }

    /// Next frame within `timeout`; a timeout or close is an error.
    pub async fn read_within(&mut self, timeout: Duration) -> io::Result<Vec<u8>> {
        match tokio::time::timeout(timeout, self.read()).await {
            Ok(Ok(Some(f))) => Ok(f),
            Ok(Ok(None)) => Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(io::ErrorKind::TimedOut.into()),
        }
    }

    pub async fn write(&mut self, payload: &[u8]) -> io::Result<()> {
        let f =
            frame::encode(payload).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        self.stream.write_all(&f).await
    }

    pub async fn shutdown(&mut self) {
        let _ = self.stream.shutdown().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_address_policy() {
        for ok in [
            "192.168.1.20",
            "10.0.0.5",
            "172.16.3.4",
            "172.31.255.1",
            "169.254.10.1",
            "127.0.0.1",
            "::1",
            "fe80::1",
            "fd12:3456::1",
            "::ffff:192.168.0.9",
        ] {
            assert!(is_private(ok.parse().unwrap()), "{ok}");
        }
        for bad in [
            "8.8.8.8",
            "172.32.0.1",
            "100.64.0.1",
            "2001:db8::1",
            "::ffff:1.2.3.4",
        ] {
            assert!(!is_private(bad.parse().unwrap()), "{bad}");
        }
    }

    #[test]
    fn local_addresses_are_private() {
        for ip in local_addresses() {
            assert!(is_private(ip));
            assert!(!ip.is_loopback());
        }
    }
}

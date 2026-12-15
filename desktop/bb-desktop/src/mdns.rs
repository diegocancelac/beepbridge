//! mDNS advertisement of `_beepbridge._tcp` (SPEC P7, §5.5). Only a hint for finding a paired
//! PC after its address changes: identity is always the pinned key.

use mdns_sd::{ServiceDaemon, ServiceInfo};

pub const SERVICE_TYPE: &str = "_beepbridge._tcp.local.";

pub struct Advertiser {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Advertiser {
    /// Registers the service. Failures are logged; the app works without mDNS.
    pub fn start(name: &str, port: u16, short_id: &str) -> Option<Self> {
        let addrs = crate::net::local_addresses();
        if addrs.is_empty() {
            tracing::info!("mDNS not started: no LAN address");
            return None;
        }
        let daemon = match ServiceDaemon::new() {
            Ok(d) => d,
            Err(e) => {
                tracing::warn!("mDNS unavailable: {e}");
                return None;
            }
        };
        let host = format!("beepbridge-{short_id}.local.");
        let instance: String = name.chars().take(60).collect();
        let info = match ServiceInfo::new(
            SERVICE_TYPE,
            &instance,
            &host,
            &addrs[..],
            port,
            &[("v", "1"), ("id", short_id)][..],
        ) {
            Ok(i) => i,
            Err(e) => {
                tracing::warn!("mDNS service info rejected: {e}");
                return None;
            }
        };
        let fullname = info.get_fullname().to_owned();
        if let Err(e) = daemon.register(info) {
            tracing::warn!("mDNS register failed: {e}");
            return None;
        }
        Some(Self { daemon, fullname })
    }
}

impl Drop for Advertiser {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

//! DNS-SD supplies untrusted endpoint candidates only. mTLS authenticates the peer.
use super::Result;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::{
    collections::BTreeSet,
    net::{Ipv4Addr, SocketAddr},
    time::{Duration, Instant},
};
const KIND: &str = "_sendnear._tcp.local.";
const MAX_RESULTS: usize = 8;
fn private(ip: Ipv4Addr) -> bool {
    ip.is_private() && !ip.is_loopback()
}
/// A private address is not necessarily on this LAN (VPNs and routed private
/// networks exist). Require a matching directly attached IPv4 subnet.
pub(super) fn on_local_subnet(ip: Ipv4Addr) -> bool {
    if !private(ip) {
        return false;
    }
    if_addrs::get_if_addrs().is_ok_and(|interfaces| {
        interfaces.into_iter().any(|intf| {
            if let if_addrs::IfAddr::V4(a) = intf.addr {
                private(a.ip)
                    && a.prefixlen > 0
                    && a.prefixlen <= 32
                    && subnet_match(a.ip, ip, a.netmask)
            } else {
                false
            }
        })
    })
}
fn subnet_match(local: Ipv4Addr, remote: Ipv4Addr, mask: Ipv4Addr) -> bool {
    let mask = u32::from(mask);
    mask != 0 && (u32::from(local) & mask) == (u32::from(remote) & mask)
}
pub(super) fn local_addresses() -> Result<Vec<String>> {
    let mut found = BTreeSet::new();
    for intf in if_addrs::get_if_addrs()? {
        if let std::net::IpAddr::V4(ip) = intf.ip()
            && private(ip)
        {
            found.insert(ip.to_string());
        }
    }
    Ok(found.into_iter().take(MAX_RESULTS).collect())
}
struct Daemon(ServiceDaemon);
impl Drop for Daemon {
    fn drop(&mut self) {
        if let Ok(rx) = self.0.shutdown() {
            let _ = rx.recv_timeout(Duration::from_millis(500));
        }
    }
}
pub(super) struct Advert(Daemon);
impl Advert {
    pub(super) fn start(addr: SocketAddr, id: &str, role: &str) -> Result<Self> {
        let std::net::IpAddr::V4(ip) = addr.ip() else {
            return Err("IPv4 required".into());
        };
        if !private(ip) || !valid_id(id) || !matches!(role, "send" | "receive") {
            return Err("invalid advertisement".into());
        }
        let d = Daemon(ServiceDaemon::new()?);
        let instance = format!("SendNear-{}", &id[..16]);
        let host = format!("sendnear-{}.local.", &id[..24]);
        let props = [("v", "1"), ("id", id), ("role", role)];
        let info = ServiceInfo::new(
            KIND,
            &instance,
            &host,
            std::net::IpAddr::V4(ip),
            addr.port(),
            &props[..],
        )?;
        d.0.register(info)?;
        Ok(Self(d))
    }
}
impl Drop for Advert {
    fn drop(&mut self) {
        let _ = &self.0;
    }
}
fn valid_id(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn candidate(id: &str, role: &str, service: &mdns_sd::ResolvedService) -> Vec<String> {
    if !valid_id(id)
        || !matches!(role, "send" | "receive")
        || service.get_property_val_str("v") != Some("1")
        || service.get_property_val_str("id") != Some(id)
        || service.get_property_val_str("role") != Some(role)
        || service.get_port() < 1024
    {
        return Vec::new();
    }
    service
        .get_addresses_v4()
        .into_iter()
        .filter(|ip| private(*ip))
        .map(|ip| SocketAddr::from((ip, service.get_port())).to_string())
        .take(MAX_RESULTS)
        .collect()
}
pub(super) fn browse(id: &str, role: &str) -> Result<Vec<String>> {
    if !valid_id(id) || !matches!(role, "send" | "receive") {
        return Err("invalid discovery request".into());
    }
    let d = Daemon(ServiceDaemon::new()?);
    let events = d.0.browse(KIND)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    let mut found = BTreeSet::new();
    while Instant::now() < deadline && found.len() < MAX_RESULTS {
        let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        else {
            break;
        };
        match event {
            ServiceEvent::ServiceResolved(s) => {
                for item in candidate(id, role, &s) {
                    found.insert(item);
                }
            }
            ServiceEvent::ServiceRemoved(_, _) => { /* Short-lived hints; TLS still verifies. */ }
            _ => {}
        }
    }
    let _ = d.0.stop_browse(KIND);
    Ok(found.into_iter().take(MAX_RESULTS).collect())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn subnet_checks() {
        let local = Ipv4Addr::new(192, 168, 22, 11);
        let mask = Ipv4Addr::new(255, 255, 255, 0);
        assert!(subnet_match(local, Ipv4Addr::new(192, 168, 22, 4), mask));
        assert!(!subnet_match(local, Ipv4Addr::new(192, 168, 23, 4), mask));
        assert!(!subnet_match(
            local,
            Ipv4Addr::new(192, 168, 22, 4),
            Ipv4Addr::UNSPECIFIED
        ));
    }
    #[test]
    fn discovery_filters() {
        let id = "a".repeat(64);
        let props = [("v", "1"), ("id", id.as_str()), ("role", "receive")];
        let s = ServiceInfo::new(
            KIND,
            "test",
            "test.local.",
            "192.168.0.8,8.8.8.8,127.0.0.1",
            45842,
            &props[..],
        )
        .unwrap()
        .as_resolved_service();
        assert_eq!(candidate(&id, "receive", &s), vec!["192.168.0.8:45842"]);
        assert!(candidate(&id, "send", &s).is_empty());
        assert!(candidate(&"b".repeat(64), "receive", &s).is_empty());
    }
}

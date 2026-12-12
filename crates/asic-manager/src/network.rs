//! Where ASICs may be reached, and the opt-in local network scan.
//!
//! The miner API is unauthenticated, so the app only talks to it on the
//! local network: private IPv4 ranges or local host names that resolve to
//! them. A scan covers one private /24 the user names, on one port, and
//! only after the user asks for it.

use crate::api::{self, Query};
use crate::status::{apply_version, AsicStatus};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn is_private_v4(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

/// Resolve `host:port` to a private IPv4 address. Loopback is accepted
/// only when `allow_loopback` is set (tests, or a local proxy).
pub fn resolve_local(host: &str, port: u16, allow_loopback: bool) -> Result<SocketAddr, String> {
    let host = host.trim();
    if host.is_empty() || host.len() > 253 || host.contains(['/', '@', ' ', ':']) {
        return Err("enter the miner's IP address or local host name, without a port or path".into());
    }
    let candidates: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve {host}: {e}"))?
        .collect();
    candidates
        .into_iter()
        .find(|a| match a.ip() {
            IpAddr::V4(v4) => is_private_v4(v4) || (allow_loopback && v4.is_loopback()),
            IpAddr::V6(_) => false,
        })
        .ok_or_else(|| {
            "only miners on your local network can be added (addresses such as 192.168.x.x or 10.x.x.x)".into()
        })
}

/// Parse "192.168.1.0/24", "192.168.1.x" or "192.168.1" into the network
/// address of a private /24.
pub fn parse_subnet(input: &str, allow_loopback: bool) -> Result<Ipv4Addr, String> {
    let s = input.trim();
    let s = s.strip_suffix("/24").unwrap_or(s);
    let s = s.strip_suffix(".x").or_else(|| s.strip_suffix(".*")).unwrap_or(s);
    let parts: Vec<&str> = s.split('.').collect();
    // Three octets, or four where the last is any host on that /24
    // (so typing this computer's own address works too).
    if !(3..=4).contains(&parts.len()) || s.contains('/') {
        return Err(bad_subnet());
    }
    let octets: Vec<u8> = parts.iter().map(|p| p.parse::<u8>()).collect::<Result<_, _>>().map_err(|_| bad_subnet())?;
    let base = Ipv4Addr::new(octets[0], octets[1], octets[2], 0);
    if !(is_private_v4(base) || (allow_loopback && base.is_loopback())) {
        return Err("only a private network can be scanned (such as 192.168.1.x)".into());
    }
    Ok(base)
}

fn bad_subnet() -> String {
    "enter the network as 192.168.1.x or 192.168.1.0/24".into()
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Found {
    pub ip: Ipv4Addr,
    pub port: u16,
    pub miner: Option<String>,
}

/// Probe .1–.254 of a /24 for a miner API answering `version`.
pub fn scan(base: Ipv4Addr, port: u16, timeout: Duration, parallelism: usize) -> Vec<Found> {
    let [a, b, c, _] = base.octets();
    let hosts: Vec<Ipv4Addr> = (1..=254).map(|d| Ipv4Addr::new(a, b, c, d)).collect();
    let queue = Arc::new(Mutex::new(hosts));
    let found = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..parallelism.clamp(1, 64))
        .map(|_| {
            let queue = Arc::clone(&queue);
            let found = Arc::clone(&found);
            std::thread::spawn(move || loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some(ip) = next else { break };
                let addr = SocketAddr::from((ip, port));
                if let Ok(reply) = api::query(addr, Query::Version, timeout) {
                    let mut s = AsicStatus::default();
                    apply_version(&mut s, &reply);
                    found
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(Found { ip, port, miner: s.miner });
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut out = std::mem::take(&mut *found.lock().unwrap_or_else(|e| e.into_inner()));
    out.sort_by_key(|f| f.ip);
    out
}

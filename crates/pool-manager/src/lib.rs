//! Pool endpoints, worker names, failover and cooldowns.
//!
//! Endpoint validation is deliberately strict: only Stratum schemes, a
//! real host and an explicit port. URLs with credentials, paths or query
//! strings are rejected, and private or loopback hosts are rejected unless
//! the user opts in (for a local proxy, say). Stratum V2 endpoints are
//! planned and not yet accepted.

use mining_core::UnixSeconds;
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum Transport {
    Tcp,
    Tls,
}

/// A validated Stratum V1 endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PoolEndpoint {
    pub transport: Transport,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ValidationOptions {
    /// Allow localhost and private-network hosts (e.g. a local proxy).
    pub allow_private_hosts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoolUrlError {
    Empty,
    TooLong,
    UnsupportedScheme(String),
    CredentialsNotAllowed,
    PathNotAllowed,
    MissingPort,
    InvalidPort,
    InvalidHost,
    PrivateHostNotAllowed,
}

impl fmt::Display for PoolUrlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PoolUrlError::Empty => f.write_str("pool address is empty"),
            PoolUrlError::TooLong => f.write_str("pool address is too long"),
            PoolUrlError::UnsupportedScheme(s) => write!(
                f,
                "unsupported scheme '{s}'; use stratum+tcp:// or stratum+ssl://"
            ),
            PoolUrlError::CredentialsNotAllowed => {
                f.write_str("do not put credentials in the pool address")
            }
            PoolUrlError::PathNotAllowed => f.write_str("pool address must not contain a path or query"),
            PoolUrlError::MissingPort => f.write_str("pool address needs a port, e.g. :3333"),
            PoolUrlError::InvalidPort => f.write_str("port must be between 1 and 65535"),
            PoolUrlError::InvalidHost => f.write_str("host name is not valid"),
            PoolUrlError::PrivateHostNotAllowed => f.write_str(
                "local and private-network hosts are blocked unless you allow them in Settings",
            ),
        }
    }
}

impl std::error::Error for PoolUrlError {}

const MAX_URL_LEN: usize = 300;

impl PoolEndpoint {
    /// Parse `stratum+tcp://host:port`, `stratum+ssl://host:port`,
    /// `stratum+tls://host:port`, or a bare `host:port` (plain TCP).
    pub fn parse(input: &str, opts: &ValidationOptions) -> Result<Self, PoolUrlError> {
        let s = input.trim();
        if s.is_empty() {
            return Err(PoolUrlError::Empty);
        }
        if s.len() > MAX_URL_LEN {
            return Err(PoolUrlError::TooLong);
        }

        let (transport, rest) = match s.split_once("://") {
            Some((scheme, rest)) => {
                let transport = match scheme.to_ascii_lowercase().as_str() {
                    "stratum+tcp" | "stratum" => Transport::Tcp,
                    "stratum+ssl" | "stratum+tls" => Transport::Tls,
                    other => return Err(PoolUrlError::UnsupportedScheme(other.to_string())),
                };
                (transport, rest)
            }
            None => (Transport::Tcp, s),
        };

        if rest.contains('@') {
            return Err(PoolUrlError::CredentialsNotAllowed);
        }
        let authority = rest.strip_suffix('/').unwrap_or(rest);
        if authority.contains(['/', '?', '#', '\\']) || authority.chars().any(char::is_whitespace) {
            return Err(PoolUrlError::PathNotAllowed);
        }

        let (host, port) = split_host_port(authority)?;
        let port: u16 = match port.parse() {
            Ok(0) | Err(_) => return Err(PoolUrlError::InvalidPort),
            Ok(p) => p,
        };

        let host = host.to_ascii_lowercase();
        let ip = parse_ip(&host);
        if ip.is_none() && !is_valid_hostname(&host) {
            return Err(PoolUrlError::InvalidHost);
        }
        if !opts.allow_private_hosts && is_private_host(&host, ip) {
            return Err(PoolUrlError::PrivateHostNotAllowed);
        }

        Ok(PoolEndpoint { transport, host, port })
    }

    /// `host:port` as most miners expect it (IPv6 in brackets).
    pub fn host_port(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    pub fn to_url(&self) -> String {
        let scheme = match self.transport {
            Transport::Tcp => "stratum+tcp",
            Transport::Tls => "stratum+ssl",
        };
        format!("{scheme}://{}", self.host_port())
    }
}

fn split_host_port(authority: &str) -> Result<(&str, &str), PoolUrlError> {
    if let Some(inner) = authority.strip_prefix('[') {
        let (host, after) = inner.split_once(']').ok_or(PoolUrlError::InvalidHost)?;
        let port = after.strip_prefix(':').ok_or(PoolUrlError::MissingPort)?;
        return Ok((host, port));
    }
    let (host, port) = authority.rsplit_once(':').ok_or(PoolUrlError::MissingPort)?;
    if host.contains(':') {
        // Unbracketed IPv6.
        return Err(PoolUrlError::InvalidHost);
    }
    if host.is_empty() {
        return Err(PoolUrlError::InvalidHost);
    }
    Ok((host, port))
}

fn parse_ip(host: &str) -> Option<IpAddr> {
    host.parse::<IpAddr>().ok()
}

fn is_valid_hostname(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    // Reject all-numeric dotted names that failed to parse as an IP.
    if labels.iter().all(|l| l.chars().all(|c| c.is_ascii_digit())) {
        return false;
    }
    labels.iter().all(|label| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    })
}

fn is_private_v4(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || ip.is_broadcast()
        // 100.64.0.0/10 carrier-grade NAT
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64)
}

fn is_private_v6(ip: Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_private_v4(v4);
    }
    let first = ip.segments()[0];
    ip.is_loopback()
        || ip.is_unspecified()
        || (first & 0xfe00) == 0xfc00 // unique local fc00::/7
        || (first & 0xffc0) == 0xfe80 // link local fe80::/10
}

fn is_private_host(host: &str, ip: Option<IpAddr>) -> bool {
    match ip {
        Some(IpAddr::V4(v4)) => is_private_v4(v4),
        Some(IpAddr::V6(v6)) => is_private_v6(v6),
        None => {
            host == "localhost"
                || host.ends_with(".localhost")
                || host.ends_with(".local")
                || host.ends_with(".lan")
                || host.ends_with(".internal")
                || host.ends_with(".home.arpa")
        }
    }
}

/// Worker names: 1–32 characters of letters, digits, `-`, `_` or `.`.
pub fn validate_worker_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty()
        && name.len() <= 32
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(())
    } else {
        Err("worker name must be 1–32 letters, digits, '-', '_' or '.'".into())
    }
}

/// Health of one endpoint, for failover and cooldowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PoolHealth {
    pub consecutive_failures: u32,
    pub cooldown_until: Option<UnixSeconds>,
}

/// Exponential backoff for failed pool connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CooldownPolicy {
    pub base_secs: u64,
    pub max_secs: u64,
}

impl Default for CooldownPolicy {
    fn default() -> Self {
        CooldownPolicy {
            base_secs: 60,
            max_secs: 60 * 60,
        }
    }
}

impl CooldownPolicy {
    /// Cooldown after the n-th consecutive failure (n ≥ 1).
    pub fn cooldown_for(&self, failures: u32) -> u64 {
        let exp = failures.saturating_sub(1).min(20);
        self.base_secs.saturating_mul(1u64 << exp).min(self.max_secs)
    }
}

/// Endpoints in priority order, with health tracking.
#[derive(Debug, Clone, PartialEq)]
pub struct FailoverSet {
    endpoints: Vec<PoolEndpoint>,
    health: Vec<PoolHealth>,
    policy: CooldownPolicy,
}

impl FailoverSet {
    pub fn new(endpoints: Vec<PoolEndpoint>, policy: CooldownPolicy) -> Self {
        let health = vec![PoolHealth::default(); endpoints.len()];
        FailoverSet {
            endpoints,
            health,
            policy,
        }
    }

    pub fn endpoints(&self) -> &[PoolEndpoint] {
        &self.endpoints
    }

    pub fn health(&self, index: usize) -> Option<&PoolHealth> {
        self.health.get(index)
    }

    /// Highest-priority endpoint not cooling down.
    pub fn next_available(&self, now: UnixSeconds) -> Option<(usize, &PoolEndpoint)> {
        self.endpoints
            .iter()
            .enumerate()
            .find(|(i, _)| self.health[*i].cooldown_until.map_or(true, |until| until <= now))
    }

    pub fn record_failure(&mut self, index: usize, now: UnixSeconds) {
        if let Some(h) = self.health.get_mut(index) {
            h.consecutive_failures = h.consecutive_failures.saturating_add(1);
            h.cooldown_until = Some(now + self.policy.cooldown_for(h.consecutive_failures));
        }
    }

    pub fn record_success(&mut self, index: usize) {
        if let Some(h) = self.health.get_mut(index) {
            *h = PoolHealth::default();
        }
    }

    /// Earliest time any endpoint becomes available again.
    pub fn earliest_retry(&self) -> Option<UnixSeconds> {
        self.health.iter().filter_map(|h| h.cooldown_until).min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(s: &str) -> Result<PoolEndpoint, PoolUrlError> {
        PoolEndpoint::parse(s, &ValidationOptions::default())
    }

    #[test]
    fn accepts_common_forms() {
        let e = parse("stratum+tcp://pool.example.com:3333").unwrap();
        assert_eq!((e.transport, e.host.as_str(), e.port), (Transport::Tcp, "pool.example.com", 3333));
        assert_eq!(e.to_url(), "stratum+tcp://pool.example.com:3333");

        let e = parse("  STRATUM+SSL://Pool.Example.com:443/ ").unwrap();
        assert_eq!((e.transport, e.host.as_str()), (Transport::Tls, "pool.example.com"));

        let e = parse("xmr.example.org:10128").unwrap();
        assert_eq!(e.transport, Transport::Tcp);
        assert_eq!(e.host_port(), "xmr.example.org:10128");

        let e = parse("stratum+tcp://203.0.113.10:4444").unwrap();
        assert_eq!(e.host, "203.0.113.10");

        let e = parse("stratum+tcp://[2001:db8::1]:3333").unwrap();
        assert_eq!(e.host_port(), "[2001:db8::1]:3333");
    }

    #[test]
    fn rejects_bad_urls() {
        assert_eq!(parse(""), Err(PoolUrlError::Empty));
        assert_eq!(parse("http://pool.example.com:80"), Err(PoolUrlError::UnsupportedScheme("http".into())));
        assert_eq!(parse("stratum2+tcp://pool.example.com:3336"), Err(PoolUrlError::UnsupportedScheme("stratum2+tcp".into())));
        assert_eq!(parse("stratum+tcp://user:pw@pool.example.com:3333"), Err(PoolUrlError::CredentialsNotAllowed));
        assert_eq!(parse("stratum+tcp://pool.example.com:3333/path"), Err(PoolUrlError::PathNotAllowed));
        assert_eq!(parse("stratum+tcp://pool.example.com:3333?x=1"), Err(PoolUrlError::PathNotAllowed));
        assert_eq!(parse("stratum+tcp://pool.example.com"), Err(PoolUrlError::MissingPort));
        assert_eq!(parse("stratum+tcp://pool.example.com:0"), Err(PoolUrlError::InvalidPort));
        assert_eq!(parse("stratum+tcp://pool.example.com:70000"), Err(PoolUrlError::InvalidPort));
        assert_eq!(parse("stratum+tcp://-bad-.example.com:1"), Err(PoolUrlError::InvalidHost));
        assert_eq!(parse("stratum+tcp://pool_example.com:1"), Err(PoolUrlError::InvalidHost));
        assert_eq!(parse("stratum+tcp://999.1.1.1:1"), Err(PoolUrlError::InvalidHost));
        assert_eq!(parse("stratum+tcp://2001:db8::1:3333"), Err(PoolUrlError::InvalidHost));
        assert_eq!(parse(&format!("{}:1", "a".repeat(400))), Err(PoolUrlError::TooLong));
    }

    #[test]
    fn private_hosts_need_opt_in() {
        for url in [
            "stratum+tcp://localhost:3333",
            "stratum+tcp://127.0.0.1:3333",
            "stratum+tcp://192.168.1.20:3333",
            "stratum+tcp://10.0.0.5:3333",
            "stratum+tcp://100.64.1.1:3333",
            "stratum+tcp://[::1]:3333",
            "stratum+tcp://[fd00::5]:3333",
            "stratum+tcp://[::ffff:192.168.1.1]:3333",
            "stratum+tcp://miner.local:3333",
        ] {
            assert_eq!(parse(url), Err(PoolUrlError::PrivateHostNotAllowed), "{url}");
            let allowed = PoolEndpoint::parse(url, &ValidationOptions { allow_private_hosts: true });
            assert!(allowed.is_ok(), "{url}");
        }
    }

    #[test]
    fn worker_names() {
        assert!(validate_worker_name("rig-01.office_A").is_ok());
        assert!(validate_worker_name("").is_err());
        assert!(validate_worker_name("has space").is_err());
        assert!(validate_worker_name(&"x".repeat(33)).is_err());
        assert!(validate_worker_name("semi;colon").is_err());
    }

    #[test]
    fn exponential_cooldown() {
        let p = CooldownPolicy { base_secs: 60, max_secs: 600 };
        assert_eq!(p.cooldown_for(1), 60);
        assert_eq!(p.cooldown_for(2), 120);
        assert_eq!(p.cooldown_for(4), 480);
        assert_eq!(p.cooldown_for(5), 600);
        assert_eq!(p.cooldown_for(500), 600);
    }

    #[test]
    fn failover_skips_cooling_endpoints() {
        let a = parse("a.example.com:1").unwrap();
        let b = parse("b.example.com:1").unwrap();
        let mut set = FailoverSet::new(vec![a, b], CooldownPolicy { base_secs: 60, max_secs: 600 });
        assert_eq!(set.next_available(0).unwrap().0, 0);
        set.record_failure(0, 100);
        assert_eq!(set.next_available(100).unwrap().0, 1);
        set.record_failure(1, 100);
        assert!(set.next_available(100).is_none());
        assert_eq!(set.earliest_retry(), Some(160));
        assert_eq!(set.next_available(160).unwrap().0, 0);
        set.record_failure(0, 160);
        assert_eq!(set.health(0).unwrap().cooldown_until, Some(280));
        set.record_success(0);
        assert_eq!(set.health(0), Some(&PoolHealth::default()));
    }
}

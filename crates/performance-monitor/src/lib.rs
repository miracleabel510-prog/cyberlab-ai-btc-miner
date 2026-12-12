//! Performance monitoring.
//!
//! * [`local_http_get`]: a minimal HTTP/1.1 GET that only ever talks to
//!   127.0.0.1, used to read a backend's local statistics API.
//! * [`ResourceLimits`]: thermal and power safeguards evaluated against
//!   each sample. A breach makes the controller stop the session.
//! * [`guards`]: free memory, battery and idle-time rules for laptops.
//! * [`miner_stats`]: live statistics from the GPU backends.

pub mod guards;
pub mod miner_stats;

use mining_core::UnixSeconds;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

/// GET `path` from `127.0.0.1:port`, with a bearer token unless the token
/// is empty. Returns the body of a 200 response. Never connects anywhere
/// but loopback.
pub fn local_http_get(port: u16, path: &str, bearer_token: &str, timeout: Duration) -> Result<String, String> {
    if !path.starts_with('/') || path.contains(['\r', '\n', ' ']) {
        return Err("invalid path".into());
    }
    if bearer_token.contains(['\r', '\n']) {
        return Err("invalid token".into());
    }
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = TcpStream::connect_timeout(&addr, timeout).map_err(|e| e.to_string())?;
    stream.set_read_timeout(Some(timeout)).map_err(|e| e.to_string())?;
    stream.set_write_timeout(Some(timeout)).map_err(|e| e.to_string())?;

    let auth = if bearer_token.is_empty() {
        String::new()
    } else {
        format!("Authorization: Bearer {bearer_token}\r\n")
    };
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Accept: application/json\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).map_err(|e| e.to_string())?;

    let mut raw = Vec::new();
    stream
        .take(4 * 1024 * 1024)
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())?;
    parse_http_response(&raw)
}

/// Parse a raw HTTP/1.x response; supports Content-Length, chunked and
/// read-to-close bodies.
pub fn parse_http_response(raw: &[u8]) -> Result<String, String> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n").ok_or("malformed response")?;
    let mut lines = head.lines();
    let status_line = lines.next().ok_or("empty response")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("malformed status line")?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    if chunked {
        decode_chunked(body)
    } else {
        Ok(body.to_string())
    }
}

fn decode_chunked(mut body: &str) -> Result<String, String> {
    let mut out = String::new();
    loop {
        let (size_line, rest) = body.split_once("\r\n").ok_or("truncated chunk")?;
        let size_hex = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_hex, 16).map_err(|_| "bad chunk size")?;
        if size == 0 {
            return Ok(out);
        }
        if rest.len() < size {
            return Err("truncated chunk".into());
        }
        out.push_str(&rest[..size]);
        body = rest[size..].strip_prefix("\r\n").ok_or("missing chunk terminator")?;
    }
}

/// One telemetry sample.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Sample {
    pub at: UnixSeconds,
    pub hashrate: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_watts: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ResourceLimits {
    pub max_temperature_c: Option<f64>,
    pub max_power_watts: Option<f64>,
    /// Consecutive breaching samples before acting, to ignore spikes.
    pub breach_samples: u32,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        ResourceLimits {
            max_temperature_c: Some(85.0),
            max_power_watts: None,
            breach_samples: 3,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LimitVerdict {
    Ok,
    Warning(String),
    Breach(String),
}

/// Tracks consecutive limit breaches.
#[derive(Debug, Clone, Default)]
pub struct LimitTracker {
    consecutive: u32,
}

impl LimitTracker {
    pub fn observe(&mut self, sample: &Sample, limits: &ResourceLimits) -> LimitVerdict {
        let mut problem = None;
        if let (Some(t), Some(max)) = (sample.temperature_c, limits.max_temperature_c) {
            if t > max {
                problem = Some(format!("temperature {t:.0} °C is above the {max:.0} °C limit"));
            }
        }
        if let (Some(p), Some(max)) = (sample.power_watts, limits.max_power_watts) {
            if p > max {
                problem = Some(format!("power {p:.0} W is above the {max:.0} W limit"));
            }
        }
        match problem {
            None => {
                self.consecutive = 0;
                LimitVerdict::Ok
            }
            Some(msg) => {
                self.consecutive += 1;
                if self.consecutive >= limits.breach_samples.max(1) {
                    LimitVerdict::Breach(msg)
                } else {
                    LimitVerdict::Warning(msg)
                }
            }
        }
    }
}

/// Mean hashrate over the most recent samples.
#[derive(Debug, Clone)]
pub struct RollingAverage {
    window: usize,
    values: std::collections::VecDeque<f64>,
}

impl RollingAverage {
    pub fn new(window: usize) -> Self {
        RollingAverage {
            window: window.max(1),
            values: Default::default(),
        }
    }

    pub fn push(&mut self, v: f64) {
        if !v.is_finite() {
            return;
        }
        if self.values.len() == self.window {
            self.values.pop_front();
        }
        self.values.push_back(v);
    }

    pub fn mean(&self) -> Option<f64> {
        (!self.values.is_empty()).then(|| self.values.iter().sum::<f64>() / self.values.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn parses_responses() {
        let ok = b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\n\r\n{\"a\":12345}";
        assert_eq!(parse_http_response(ok).unwrap(), "{\"a\":12345}");
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3\r\n:1}\r\n0\r\n\r\n";
        assert_eq!(parse_http_response(chunked).unwrap(), "{\"a\":1}");
        assert_eq!(parse_http_response(b"HTTP/1.1 401 Unauthorized\r\n\r\n"), Err("HTTP 401".into()));
        assert!(parse_http_response(b"garbage").is_err());
    }

    #[test]
    fn talks_to_a_local_server() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 1024];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").unwrap();
            req
        });
        let body = local_http_get(port, "/2/summary", "secret", Duration::from_secs(2)).unwrap();
        assert_eq!(body, "{}");
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /2/summary HTTP/1.1\r\n"));
        assert!(req.contains("Authorization: Bearer secret\r\n"));
    }

    #[test]
    fn rejects_header_injection() {
        assert!(local_http_get(1, "/x\r\nEvil: 1", "t", Duration::from_millis(10)).is_err());
        assert!(local_http_get(1, "/x", "t\r\nEvil: 1", Duration::from_millis(10)).is_err());
    }

    #[test]
    fn limits_need_consecutive_breaches() {
        let limits = ResourceLimits { max_temperature_c: Some(80.0), max_power_watts: Some(200.0), breach_samples: 2 };
        let mut t = LimitTracker::default();
        let hot = Sample { temperature_c: Some(90.0), ..Default::default() };
        let cool = Sample { temperature_c: Some(60.0), ..Default::default() };
        assert!(matches!(t.observe(&hot, &limits), LimitVerdict::Warning(_)));
        assert_eq!(t.observe(&cool, &limits), LimitVerdict::Ok);
        assert!(matches!(t.observe(&hot, &limits), LimitVerdict::Warning(_)));
        assert!(matches!(t.observe(&hot, &limits), LimitVerdict::Breach(_)));
        let watts = Sample { power_watts: Some(250.0), ..Default::default() };
        let mut t = LimitTracker::default();
        let one = ResourceLimits { breach_samples: 1, ..limits };
        assert!(matches!(t.observe(&watts, &one), LimitVerdict::Breach(m) if m.contains("250 W")));
    }

    #[test]
    fn rolling_average() {
        let mut r = RollingAverage::new(3);
        assert_eq!(r.mean(), None);
        for v in [1.0, 2.0, 3.0, 4.0, f64::NAN] {
            r.push(v);
        }
        assert_eq!(r.mean(), Some(3.0));
    }
}

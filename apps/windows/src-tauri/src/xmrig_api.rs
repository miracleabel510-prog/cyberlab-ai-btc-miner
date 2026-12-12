//! Reads XMRig's local HTTP API (`GET /2/summary`).

use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LiveStats {
    pub hashrate_10s: Option<f64>,
    pub hashrate_60s: Option<f64>,
    pub hashrate_15m: Option<f64>,
    pub shares_accepted: u64,
    pub shares_rejected: u64,
    pub pool: Option<String>,
    pub algo: Option<String>,
    pub backend_version: Option<String>,
    pub uptime_secs: Option<u64>,
}

pub fn fetch(port: u16, token: &str) -> Result<LiveStats, String> {
    let body = performance_monitor::local_http_get(port, "/2/summary", token, Duration::from_millis(800))?;
    parse_summary(&body)
}

pub fn parse_summary(body: &str) -> Result<LiveStats, String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("unreadable miner stats: {e}"))?;
    let rate = |i: usize| {
        v.pointer("/hashrate/total")
            .and_then(|t| t.get(i))
            .and_then(Value::as_f64)
            .filter(|h| h.is_finite() && *h >= 0.0)
    };
    let good = v.pointer("/results/shares_good").and_then(Value::as_u64).unwrap_or(0);
    let total = v.pointer("/results/shares_total").and_then(Value::as_u64).unwrap_or(good);
    Ok(LiveStats {
        hashrate_10s: rate(0),
        hashrate_60s: rate(1),
        hashrate_15m: rate(2),
        shares_accepted: good,
        shares_rejected: total.saturating_sub(good),
        pool: v.pointer("/connection/pool").and_then(Value::as_str).map(String::from),
        algo: v.get("algo").and_then(Value::as_str).map(String::from),
        backend_version: v.get("version").and_then(Value::as_str).map(String::from),
        uptime_secs: v.get("uptime").and_then(Value::as_u64),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_summary() {
        let body = r#"{
            "version": "6.22.2", "algo": "rx/0", "uptime": 125,
            "hashrate": {"total": [5321.4, 5290.0, null], "highest": 5400.2},
            "results": {"shares_good": 7, "shares_total": 8},
            "connection": {"pool": "pool.example.com:3333"}
        }"#;
        let s = parse_summary(body).unwrap();
        assert_eq!(s.hashrate_10s, Some(5321.4));
        assert_eq!(s.hashrate_15m, None);
        assert_eq!((s.shares_accepted, s.shares_rejected), (7, 1));
        assert_eq!(s.pool.as_deref(), Some("pool.example.com:3333"));
        assert_eq!(s.uptime_secs, Some(125));
    }

    #[test]
    fn tolerates_missing_fields() {
        let s = parse_summary("{}").unwrap();
        assert_eq!(s, LiveStats::default());
        assert!(parse_summary("not json").is_err());
    }
}

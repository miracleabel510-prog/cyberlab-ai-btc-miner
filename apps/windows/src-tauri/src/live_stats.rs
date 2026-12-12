//! Live statistics from whichever backend is running, in one shape for
//! the UI and the database.
//!
//! * XMRig: its local HTTP API (`GET /2/summary`), parsed here.
//! * T-Rex and TeamRedMiner: read and normalised by
//!   `performance_monitor::miner_stats`, converted here.

use performance_monitor::miner_stats::{GpuDeviceStats, MinerStats};
use serde::Serialize;
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LiveStats {
    pub hashrate_10s: Option<f64>,
    pub hashrate_60s: Option<f64>,
    pub hashrate_15m: Option<f64>,
    /// The longest average the backend reports (T-Rex: one hour;
    /// TeamRedMiner: since start), when it is not one of the above.
    pub hashrate_long: Option<f64>,
    pub shares_accepted: u64,
    pub shares_rejected: u64,
    pub pool: Option<String>,
    pub algo: Option<String>,
    pub backend_version: Option<String>,
    pub uptime_secs: Option<u64>,
    /// One entry per GPU (empty for CPU mining).
    pub devices: Vec<GpuDeviceStats>,
    /// Hottest GPU.
    pub max_temperature_c: Option<f64>,
    /// All GPUs together, when every one reports power.
    pub power_watts: Option<f64>,
}

impl LiveStats {
    /// Best measured hashrate for profit decisions: the longest window.
    pub fn steady_hashrate(&self) -> Option<f64> {
        self.hashrate_15m.or(self.hashrate_long).or(self.hashrate_60s)
    }
}

/// Convert GPU backend statistics. The shortest window goes in the 10 s
/// slot and the one-minute window in the 60 s slot; nothing is relabelled
/// as a window it is not.
pub fn from_gpu(stats: &MinerStats, algo: &str) -> LiveStats {
    LiveStats {
        hashrate_10s: stats.hashrate_now,
        hashrate_60s: stats.hashrate_1m,
        hashrate_15m: None,
        hashrate_long: stats.hashrate_long,
        shares_accepted: stats.accepted,
        shares_rejected: stats.rejected,
        pool: stats.pool.clone(),
        algo: Some(algo.to_string()),
        backend_version: stats.version.clone(),
        uptime_secs: stats.uptime_secs,
        max_temperature_c: stats.max_temperature_c(),
        power_watts: stats.total_power_w(),
        devices: stats.devices.clone(),
    }
}

pub fn fetch_xmrig(port: u16, token: &str) -> Result<LiveStats, String> {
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
        ..LiveStats::default()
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
    fn converts_gpu_stats() {
        let stats = MinerStats {
            hashrate_now: Some(30e6),
            hashrate_1m: Some(29e6),
            hashrate_long: Some(28e6),
            accepted: 4,
            rejected: 1,
            devices: vec![
                GpuDeviceStats { index: 0, temperature_c: Some(70.0), power_w: Some(110.0), ..GpuDeviceStats::default() },
                GpuDeviceStats { index: 1, temperature_c: Some(76.0), power_w: Some(115.0), ..GpuDeviceStats::default() },
            ],
            ..MinerStats::default()
        };
        let l = from_gpu(&stats, "kawpow");
        assert_eq!(l.hashrate_10s, Some(30e6));
        assert_eq!(l.hashrate_60s, Some(29e6));
        assert_eq!(l.hashrate_15m, None);
        assert_eq!(l.steady_hashrate(), Some(28e6));
        assert_eq!(l.max_temperature_c, Some(76.0));
        assert_eq!(l.power_watts, Some(225.0));
        assert_eq!(l.algo.as_deref(), Some("kawpow"));
    }

    #[test]
    fn tolerates_missing_fields() {
        let s = parse_summary("{}").unwrap();
        assert_eq!(s, LiveStats::default());
        assert!(parse_summary("not json").is_err());
    }
}

//! Live statistics from the GPU backends, normalised to H/s with one
//! reading per GPU.
//!
//! * T-Rex: `GET /summary` on its local HTTP API. Fields follow the T-Rex
//!   API wiki (`hashrate`, `hashrate_minute`, `hashrate_hour`,
//!   `accepted_count`, `rejected_count`, `uptime`, `gpus[]` with
//!   `device_id`, `name`, `hashrate`, `temperature`, `fan_speed`). Power is
//!   not in the documented example, so any numeric `power…` field is read
//!   if present, and `nvidia-smi` fills the gap otherwise.
//! * TeamRedMiner: the sgminer-style API, read with the ASIC client.
//!
//! Parsing is by pattern and tolerant of missing fields: a backend update
//! that renames a field loses that reading, not the whole sample.

use asic_manager::json::{self, Json};
use asic_manager::AsicStatus;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GpuDeviceStats {
    pub index: u32,
    pub name: Option<String>,
    pub hashrate: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
    pub fan_percent: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MinerStats {
    /// H/s over the backend's shortest window.
    pub hashrate_now: Option<f64>,
    /// H/s over one minute, when reported.
    pub hashrate_1m: Option<f64>,
    /// H/s over the longest window reported (T-Rex: one hour; sgminer:
    /// since start).
    pub hashrate_long: Option<f64>,
    pub accepted: u64,
    pub rejected: u64,
    pub uptime_secs: Option<u64>,
    pub pool: Option<String>,
    pub version: Option<String>,
    pub devices: Vec<GpuDeviceStats>,
}

impl MinerStats {
    pub fn max_temperature_c(&self) -> Option<f64> {
        self.devices.iter().filter_map(|d| d.temperature_c).reduce(f64::max)
    }

    /// Total GPU power, only when every device reports it.
    pub fn total_power_w(&self) -> Option<f64> {
        if self.devices.is_empty() || self.devices.iter().any(|d| d.power_w.is_none()) {
            return None;
        }
        Some(self.devices.iter().filter_map(|d| d.power_w).sum())
    }

    /// Fill missing temperature and power from separate readings, matched
    /// by device index.
    pub fn merge_telemetry(&mut self, readings: &[hardware_manager::GpuTelemetry]) {
        for d in &mut self.devices {
            if let Some(r) = readings.iter().find(|r| r.index == d.index) {
                d.temperature_c = d.temperature_c.or(r.temperature_c);
                d.power_w = d.power_w.or(r.power_w);
                d.fan_percent = d.fan_percent.or(r.fan_percent);
                if d.name.is_none() {
                    d.name = Some(r.name.clone());
                }
            }
        }
        if self.devices.is_empty() {
            self.devices = readings
                .iter()
                .map(|r| GpuDeviceStats {
                    index: r.index,
                    name: Some(r.name.clone()),
                    hashrate: None,
                    temperature_c: r.temperature_c,
                    power_w: r.power_w,
                    fan_percent: r.fan_percent,
                })
                .collect();
        }
    }
}

fn rate(v: Option<&Json>) -> Option<f64> {
    v.and_then(Json::as_f64).filter(|h| h.is_finite() && *h >= 0.0)
}

/// First numeric field whose lower-case name starts with `prefix`.
fn by_prefix(obj: &Json, prefix: &str, exclude: &[&str]) -> Option<f64> {
    obj.as_object().iter().find_map(|(k, v)| {
        let k = k.to_ascii_lowercase();
        (k.starts_with(prefix) && !exclude.iter().any(|x| k.contains(x)))
            .then(|| v.as_f64())
            .flatten()
            .filter(|x| x.is_finite() && *x >= 0.0)
    })
}

pub fn parse_trex_summary(body: &str) -> Result<MinerStats, String> {
    let v = json::parse(body).map_err(|e| format!("unreadable T-Rex statistics: {e}"))?;
    if v.as_object().is_empty() {
        return Err("T-Rex statistics were empty".into());
    }
    let devices = v
        .get("gpus")
        .map(Json::as_array)
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(i, g)| GpuDeviceStats {
            index: g.get("device_id").and_then(Json::as_u64).unwrap_or(i as u64) as u32,
            name: g.get("name").and_then(Json::as_str).map(String::from),
            hashrate: rate(g.get("hashrate")),
            temperature_c: g.get("temperature").and_then(Json::as_f64).filter(|t| *t > 0.0 && *t < 150.0),
            power_w: by_prefix(g, "power", &["limit", "target"]).filter(|p| *p > 0.0 && *p < 2000.0),
            fan_percent: g.get("fan_speed").and_then(Json::as_f64).filter(|f| (0.0..=100.0).contains(f)),
        })
        .collect();
    Ok(MinerStats {
        hashrate_now: rate(v.get("hashrate")),
        hashrate_1m: rate(v.get("hashrate_minute")),
        hashrate_long: rate(v.get("hashrate_hour")),
        accepted: v.get("accepted_count").and_then(Json::as_u64).unwrap_or(0),
        rejected: v.get("rejected_count").and_then(Json::as_u64).unwrap_or(0),
        uptime_secs: v.get("uptime").and_then(Json::as_u64),
        pool: v
            .get("active_pool")
            .and_then(|p| p.get("url"))
            .and_then(Json::as_str)
            .map(String::from),
        version: v.get("version").and_then(Json::as_str).map(String::from),
        devices,
    })
}

/// Normalise an sgminer-style status (TeamRedMiner).
pub fn from_sgminer(status: &AsicStatus) -> MinerStats {
    MinerStats {
        hashrate_now: status.hashrate_now,
        hashrate_1m: None,
        hashrate_long: status.hashrate_avg,
        accepted: status.accepted.unwrap_or(0),
        rejected: status.rejected.unwrap_or(0),
        uptime_secs: status.elapsed_secs,
        pool: status.pools.iter().find(|p| p.active).or(status.pools.first()).map(|p| p.url.clone()),
        version: status.miner.clone(),
        devices: status
            .devices
            .iter()
            .map(|d| GpuDeviceStats {
                index: d.index,
                name: d.name.clone(),
                hashrate: d.hashrate,
                temperature_c: d.temperature_c,
                power_w: d.power_w,
                fan_percent: d.fan_percent,
            })
            .collect(),
    }
}

pub fn fetch_trex(port: u16, timeout: Duration) -> Result<MinerStats, String> {
    let body = crate::local_http_get(port, "/summary", "", timeout)?;
    parse_trex_summary(&body)
}

pub fn fetch_teamredminer(port: u16, timeout: Duration) -> Result<MinerStats, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let status = asic_manager::read_status(addr, timeout).map_err(|e| e.to_string())?;
    Ok(from_sgminer(&status))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like the T-Rex API wiki's /summary example (values synthetic).
    const TREX: &str = r#"{
        "accepted_count": 42, "rejected_count": 1, "algorithm": "kawpow",
        "api": "1.2", "description": "T-Rex NVIDIA GPU miner", "version": "0.26.8",
        "hashrate": 23500000, "hashrate_minute": 23400000, "hashrate_hour": 23100000,
        "uptime": 3605,
        "active_pool": {"difficulty": 1.2, "ping": 40, "retries": 0, "url": "stratum+tcp://rvn.pool.example:6060", "user": "R.rig1"},
        "gpu_total": 2,
        "gpus": [
            {"device_id": 0, "gpu_user_id": 0, "name": "RTX 3060", "vendor": "Gigabyte",
             "hashrate": 11800000, "hashrate_minute": 11700000, "temperature": 66, "fan_speed": 60,
             "intensity": 22, "power": 121,
             "shares": {"accepted_count": 21, "invalid_count": 0, "rejected_count": 0, "solved_count": 0}},
            {"device_id": 1, "gpu_user_id": 1, "name": "RTX 3060", "vendor": "MSI",
             "hashrate": 11700000, "temperature": 78, "fan_speed": 80,
             "disabled": false}
        ]
    }"#;

    #[test]
    fn parses_trex() {
        let s = parse_trex_summary(TREX).unwrap();
        assert_eq!(s.hashrate_now, Some(23_500_000.0));
        assert_eq!(s.hashrate_1m, Some(23_400_000.0));
        assert_eq!(s.hashrate_long, Some(23_100_000.0));
        assert_eq!((s.accepted, s.rejected), (42, 1));
        assert_eq!(s.uptime_secs, Some(3605));
        assert_eq!(s.pool.as_deref(), Some("stratum+tcp://rvn.pool.example:6060"));
        assert_eq!(s.devices.len(), 2);
        assert_eq!(s.devices[0].power_w, Some(121.0));
        assert_eq!(s.devices[1].power_w, None);
        assert_eq!(s.max_temperature_c(), Some(78.0));
        assert_eq!(s.total_power_w(), None, "one GPU has no power reading");
    }

    #[test]
    fn telemetry_fills_gaps() {
        let mut s = parse_trex_summary(TREX).unwrap();
        let smi = hardware_manager::parse_nvidia_telemetry(
            "0, NVIDIA GeForce RTX 3060, 65, 119.0, 60, 100\n1, NVIDIA GeForce RTX 3060, 79, 125.5, 80, 100\n",
        );
        s.merge_telemetry(&smi);
        assert_eq!(s.devices[0].power_w, Some(121.0), "the backend's own reading wins");
        assert_eq!(s.devices[1].power_w, Some(125.5));
        assert_eq!(s.devices[1].temperature_c, Some(78.0));
        assert_eq!(s.total_power_w(), Some(246.5));

        let mut empty = MinerStats::default();
        empty.merge_telemetry(&smi);
        assert_eq!(empty.devices.len(), 2);
        assert_eq!(empty.max_temperature_c(), Some(79.0));
    }

    #[test]
    fn tolerates_missing_fields() {
        let s = parse_trex_summary(r#"{"hashrate": 5}"#).unwrap();
        assert_eq!(s.hashrate_now, Some(5.0));
        assert!(s.devices.is_empty());
        assert!(parse_trex_summary("{}").is_err());
        assert!(parse_trex_summary("<html>").is_err());
    }

    #[test]
    fn sgminer_status_converts() {
        let status = AsicStatus {
            hashrate_now: Some(44_000_000.0),
            hashrate_avg: Some(43_000_000.0),
            accepted: Some(9),
            rejected: Some(0),
            elapsed_secs: Some(900),
            devices: vec![asic_manager::DeviceReading {
                index: 0,
                name: None,
                hashrate: Some(44_000_000.0),
                temperature_c: Some(70.0),
                fan_percent: Some(50.0),
                power_w: Some(130.0),
            }],
            ..AsicStatus::default()
        };
        let s = from_sgminer(&status);
        assert_eq!(s.hashrate_long, Some(43_000_000.0));
        assert_eq!(s.total_power_w(), Some(130.0));
        assert_eq!(s.accepted, 9);
    }

    #[test]
    fn reads_a_local_trex_api() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut buf = [0u8; 2048];
            let n = s.read(&mut buf).unwrap();
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let body = TREX;
            let reply = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}", body.len());
            s.write_all(reply.as_bytes()).unwrap();
            req
        });
        let s = fetch_trex(port, Duration::from_secs(2)).unwrap();
        assert_eq!(s.devices.len(), 2);
        let req = server.join().unwrap();
        assert!(req.starts_with("GET /summary HTTP/1.1"));
        assert!(!req.contains("Authorization"), "no token is sent when there is none");
    }
}

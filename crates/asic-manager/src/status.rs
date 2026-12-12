//! Turn API replies into one normalised status.
//!
//! Firmware differs in units and field names, so parsing is by pattern:
//! * hashrate fields are `<K|M|G|T|P>HS <window>` (cgminer uses `MHS 5s`,
//!   many ASIC firmwares `GHS 5s`); all are converted to H/s;
//! * temperatures are any numeric `temp…` field in `stats`, or
//!   `Temperature` in `devs`; fans are numeric `fan…` fields;
//! * `devs` also gives one reading per device (GPU or hash board):
//!   hashrate, temperature, fan percent and, where reported, power (any
//!   numeric `…power…` field that is not a setting such as `Powertune`).
//!
//! TeamRedMiner (AMD GPUs) serves the same sgminer-style API, so the GPU
//! controller reads it with this module too.

use crate::api::{self, ApiError, Query};
use crate::json::Json;
use std::net::SocketAddr;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AsicPool {
    pub index: u32,
    pub url: String,
    pub user: String,
    pub status: String,
    pub priority: i64,
    pub active: bool,
    pub accepted: u64,
    pub rejected: u64,
}

/// One device from `devs`: a GPU, or an ASIC hash board.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DeviceReading {
    pub index: u32,
    pub name: Option<String>,
    /// H/s, shortest window reported.
    pub hashrate: Option<f64>,
    pub temperature_c: Option<f64>,
    pub fan_percent: Option<f64>,
    pub power_w: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AsicStatus {
    /// Model or software, e.g. "Antminer S9" or "cgminer 4.11.1".
    pub miner: Option<String>,
    /// Current hashrate in H/s (shortest window reported).
    pub hashrate_now: Option<f64>,
    /// Average hashrate since start, in H/s.
    pub hashrate_avg: Option<f64>,
    pub accepted: Option<u64>,
    pub rejected: Option<u64>,
    pub hardware_errors: Option<u64>,
    pub elapsed_secs: Option<u64>,
    pub pools: Vec<AsicPool>,
    pub max_temp_c: Option<f64>,
    pub fans_rpm: Vec<u32>,
    /// Per-device readings from `devs`.
    pub devices: Vec<DeviceReading>,
    /// Sum of device power, when every device reports it.
    pub power_w: Option<f64>,
    /// Sections that could not be read; the status is still usable.
    pub warnings: Vec<String>,
}

fn prefix_factor(p: &str) -> Option<f64> {
    Some(match p {
        "" => 1.0,
        "K" => 1e3,
        "M" => 1e6,
        "G" => 1e9,
        "T" => 1e12,
        "P" => 1e15,
        _ => return None,
    })
}

/// `"MHS 5s"` → (1e6, "5s").
fn rate_key(key: &str) -> Option<(f64, &str)> {
    let (unit, window) = key.split_once(' ')?;
    let prefix = unit.strip_suffix("HS")?;
    Some((prefix_factor(prefix)?, window))
}

/// Windows accepted as "current" hashrate, shortest first.
const NOW_WINDOWS: [&str; 6] = ["5s", "10s", "30s", "1m", "5m", "15m"];

fn section<'a>(reply: &'a Json, name: &str) -> Option<&'a Json> {
    reply.get(name).and_then(|s| s.at(0))
}

pub fn apply_summary(status: &mut AsicStatus, reply: &Json) {
    let Some(s) = section(reply, "SUMMARY") else {
        status.warnings.push("summary had no SUMMARY section".into());
        return;
    };
    let mut rates: Vec<(&str, f64)> = Vec::new();
    for (key, value) in s.as_object() {
        if let (Some((factor, window)), Some(v)) = (rate_key(key), value.as_f64()) {
            rates.push((window, v * factor));
        }
    }
    let find = |w: &str| rates.iter().find(|(win, _)| *win == w).map(|(_, v)| *v);
    status.hashrate_now = NOW_WINDOWS.iter().find_map(|w| find(w));
    status.hashrate_avg = find("av");
    status.accepted = s.get("Accepted").and_then(Json::as_u64);
    status.rejected = s.get("Rejected").and_then(Json::as_u64);
    status.hardware_errors = s.get("Hardware Errors").and_then(Json::as_u64);
    status.elapsed_secs = s.get("Elapsed").and_then(Json::as_u64);
}

pub fn apply_pools(status: &mut AsicStatus, reply: &Json) {
    status.pools = reply
        .get("POOLS")
        .map(Json::as_array)
        .unwrap_or_default()
        .iter()
        .map(|p| AsicPool {
            index: p.get("POOL").and_then(Json::as_u64).unwrap_or(0) as u32,
            url: p.get("URL").and_then(Json::as_str).unwrap_or("").to_string(),
            user: p.get("User").and_then(Json::as_str).unwrap_or("").to_string(),
            status: p.get("Status").and_then(Json::as_str).unwrap_or("").to_string(),
            priority: p.get("Priority").and_then(Json::as_f64).unwrap_or(0.0) as i64,
            active: p.get("Stratum Active").and_then(Json::as_bool).unwrap_or(false),
            accepted: p.get("Accepted").and_then(Json::as_u64).unwrap_or(0),
            rejected: p.get("Rejected").and_then(Json::as_u64).unwrap_or(0),
        })
        .collect();
    status.pools.sort_by_key(|p| (p.priority, p.index));
}

fn is_reading_key(key: &str, prefix: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.starts_with(prefix) && !["num", "pwm", "mode", "percent", "duty"].iter().any(|x| k.contains(x))
}

pub fn apply_stats(status: &mut AsicStatus, reply: &Json) {
    let mut max_temp: Option<f64> = status.max_temp_c;
    let mut fans: Vec<u32> = Vec::new();
    for entry in reply.get("STATS").map(Json::as_array).unwrap_or_default() {
        if status.miner.is_none() {
            if let Some(t) = entry.get("Type").and_then(Json::as_str) {
                status.miner = Some(t.to_string());
            }
        }
        for (key, value) in entry.as_object() {
            let Some(v) = value.as_f64() else { continue };
            if is_reading_key(key, "temp") && v > 0.0 && v < 150.0 {
                max_temp = Some(max_temp.map_or(v, |m| m.max(v)));
            } else if is_reading_key(key, "fan") && v > 0.0 && v < 100_000.0 {
                fans.push(v as u32);
            }
        }
    }
    status.max_temp_c = max_temp;
    status.fans_rpm = fans;
}

fn is_power_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.contains("power") && !["tune", "limit", "target", "mode", "state"].iter().any(|x| k.contains(x))
}

pub fn apply_devs(status: &mut AsicStatus, reply: &Json) {
    let mut devices = Vec::new();
    for (i, dev) in reply.get("DEVS").map(Json::as_array).unwrap_or_default().iter().enumerate() {
        let temperature_c = dev.get("Temperature").and_then(Json::as_f64).filter(|t| *t > 0.0 && *t < 150.0);
        if let Some(t) = temperature_c {
            status.max_temp_c = Some(status.max_temp_c.map_or(t, |m| m.max(t)));
        }
        let mut rates: Vec<(&str, f64)> = Vec::new();
        let mut power_w = None;
        for (key, value) in dev.as_object() {
            let Some(v) = value.as_f64() else { continue };
            if let Some((factor, window)) = rate_key(key) {
                rates.push((window, v * factor));
            } else if is_power_key(key) && v > 0.0 && v < 5000.0 {
                power_w = Some(v);
            }
        }
        let hashrate = NOW_WINDOWS
            .iter()
            .find_map(|w| rates.iter().find(|(win, _)| win == w).map(|(_, v)| *v))
            .or_else(|| rates.iter().find(|(win, _)| *win == "av").map(|(_, v)| *v));
        let index = ["GPU", "ASC", "PGA", "ID"]
            .iter()
            .find_map(|k| dev.get(k).and_then(Json::as_u64))
            .unwrap_or(i as u64) as u32;
        devices.push(DeviceReading {
            index,
            name: dev.get("Name").and_then(Json::as_str).map(String::from),
            hashrate,
            temperature_c,
            fan_percent: dev.get("Fan Percent").and_then(Json::as_f64).filter(|f| (0.0..=100.0).contains(f)),
            power_w,
        });
    }
    status.power_w = if !devices.is_empty() && devices.iter().all(|d| d.power_w.is_some()) {
        Some(devices.iter().filter_map(|d| d.power_w).sum())
    } else {
        None
    };
    status.devices = devices;
}

pub fn apply_version(status: &mut AsicStatus, reply: &Json) {
    let Some(v) = section(reply, "VERSION") else { return };
    if let Some(t) = v.get("Type").and_then(Json::as_str) {
        status.miner = Some(t.to_string());
        return;
    }
    for (key, value) in v.as_object() {
        if key != "API" {
            if let Some(ver) = value.as_str() {
                status.miner.get_or_insert_with(|| format!("{} {ver}", key.to_ascii_lowercase()));
            }
        }
    }
}

/// Read a full status. Fails only if `summary` cannot be read; other
/// sections become warnings.
pub fn read_status(addr: SocketAddr, timeout: Duration) -> Result<AsicStatus, ApiError> {
    let mut status = AsicStatus::default();
    let summary = api::query(addr, Query::Summary, timeout)?;
    apply_summary(&mut status, &summary);

    type Apply = fn(&mut AsicStatus, &Json);
    let optional: [(Query, Apply); 4] = [
        (Query::Version, apply_version),
        (Query::Pools, apply_pools),
        (Query::Stats, apply_stats),
        (Query::Devs, apply_devs),
    ];
    for (q, apply) in optional {
        match api::query(addr, q, timeout) {
            Ok(reply) => apply(&mut status, &reply),
            Err(e) => status.warnings.push(format!("{q:?}: {e}")),
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shaped like sgminer 5.5 output as served by TeamRedMiner for two AMD
    /// GPUs (synthetic values).
    const DEVS: &str = r#"{"STATUS":[{"STATUS":"S","Msg":"2 GPU(s)"}],"DEVS":[
        {"GPU":0,"Enabled":"Y","Status":"Alive","Temperature":64.0,"Fan Speed":1800,"Fan Percent":55,
         "GPU Activity":100,"Powertune":0,"KHS av":22100.5,"KHS 30s":22300.0,"GPU Power":118.0},
        {"GPU":1,"Enabled":"Y","Status":"Alive","Temperature":71.0,"Fan Percent":62,
         "KHS av":21000.0,"KHS 30s":20950.0,"GPU Power":121.5}
    ],"id":1}"#;

    #[test]
    fn reads_gpu_devices() {
        let mut s = AsicStatus::default();
        apply_devs(&mut s, &crate::json::parse(DEVS).unwrap());
        assert_eq!(s.devices.len(), 2);
        assert_eq!(s.devices[0].index, 0);
        assert_eq!(s.devices[0].hashrate, Some(22_300_000.0));
        assert_eq!(s.devices[0].fan_percent, Some(55.0));
        assert_eq!(s.devices[1].power_w, Some(121.5));
        assert_eq!(s.power_w, Some(239.5));
        assert_eq!(s.max_temp_c, Some(71.0));
    }

    #[test]
    fn power_settings_are_not_readings() {
        assert!(is_power_key("GPU Power"));
        assert!(is_power_key("power"));
        assert!(!is_power_key("Powertune"));
        assert!(!is_power_key("Power Limit"));
        let one = r#"{"DEVS":[{"GPU":0,"Temperature":60,"KHS 30s":1.0},{"GPU":1,"Temperature":61,"KHS 30s":1.0,"Power":90}]}"#;
        let mut s = AsicStatus::default();
        apply_devs(&mut s, &crate::json::parse(one).unwrap());
        assert_eq!(s.power_w, None, "a total needs every device");
    }

    #[test]
    fn thirty_second_window_counts_as_current() {
        let summary = r#"{"SUMMARY":[{"KHS av":100.0,"KHS 30s":120.0,"Accepted":5,"Rejected":1,"Elapsed":600}]}"#;
        let mut s = AsicStatus::default();
        apply_summary(&mut s, &crate::json::parse(summary).unwrap());
        assert_eq!(s.hashrate_now, Some(120_000.0));
        assert_eq!(s.hashrate_avg, Some(100_000.0));
        assert_eq!((s.accepted, s.rejected), (Some(5), Some(1)));
    }
}

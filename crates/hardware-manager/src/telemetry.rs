//! Live GPU readings for the thermal and power safeguards.
//!
//! NVIDIA: `nvidia-smi`, which ships with the driver. AMD cards are read
//! through TeamRedMiner's own API instead, because Windows has no standard
//! command-line tool for them.

use crate::run_with_timeout;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GpuTelemetry {
    pub index: u32,
    pub name: String,
    pub temperature_c: Option<f64>,
    pub power_w: Option<f64>,
    pub fan_percent: Option<f64>,
    pub utilization_percent: Option<f64>,
}

const QUERY: &str = "--query-gpu=index,name,temperature.gpu,power.draw,fan.speed,utilization.gpu";

/// Read every NVIDIA GPU. Takes a fraction of a second; call it every few
/// seconds at most.
pub fn read_nvidia_telemetry(timeout: Duration) -> Result<Vec<GpuTelemetry>, String> {
    let out = run_with_timeout("nvidia-smi", &[QUERY, "--format=csv,noheader,nounits"], timeout)?;
    Ok(parse_nvidia_telemetry(&out))
}

/// Parse `index, name, temperature, power, fan, utilization` lines.
/// Values the card does not report (`[N/A]`, `[Not Supported]`) are `None`.
pub fn parse_nvidia_telemetry(output: &str) -> Vec<GpuTelemetry> {
    let num = |s: &str| s.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() < 6 {
                return None;
            }
            Some(GpuTelemetry {
                index: parts[0].parse().ok()?,
                name: parts[1].to_string(),
                temperature_c: num(parts[2]).filter(|t| *t < 150.0),
                power_w: num(parts[3]),
                fan_percent: num(parts[4]).filter(|f| *f <= 100.0),
                utilization_percent: num(parts[5]).filter(|u| *u <= 100.0),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_readings() {
        let out = "0, NVIDIA GeForce RTX 3060, 61, 120.53, 55, 100\n\
                   1, NVIDIA GeForce RTX 3070 Laptop GPU, 72, 85.10, [N/A], 98\n\
                   2, Tesla T4, 40, [Not Supported], [Not Supported], 0\n";
        let t = parse_nvidia_telemetry(out);
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].temperature_c, Some(61.0));
        assert_eq!(t[0].power_w, Some(120.53));
        assert_eq!(t[1].fan_percent, None);
        assert_eq!(t[2].power_w, None);
        assert_eq!(t[2].utilization_percent, Some(0.0));
        assert!(parse_nvidia_telemetry("NVIDIA-SMI has failed because it couldn't communicate").is_empty());
    }
}

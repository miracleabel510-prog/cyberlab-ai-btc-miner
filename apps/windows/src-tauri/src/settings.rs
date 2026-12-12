//! User settings, stored as JSON in `app_settings`.

use performance_monitor::guards::{GuardSettings, RandomxMode};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// ISO currency code used for prices and costs, e.g. "USD" or "NGN".
    pub currency: String,
    pub electricity_price_per_kwh: f64,
    /// Measured or estimated wall power while CPU mining, in watts.
    pub cpu_power_watts: f64,
    /// Percentage of CPU threads the miner may use.
    pub cpu_threads_percent: u8,
    /// 0 (idle) to 5 (highest). 1 keeps the desktop responsive.
    pub cpu_priority: u8,
    /// Allow integrations that are implemented but not yet verified.
    pub allow_experimental: bool,
    pub min_improvement_percent: f64,
    pub min_minutes_between_switches: u64,
    pub max_electricity_cost_per_day: Option<f64>,
    pub stop_when_unprofitable: bool,
    pub max_temperature_c: Option<f64>,
    /// Path of a trusted XMRig executable.
    pub xmrig_path: Option<String>,
    /// RandomX memory mode: fast needs about 2.5 GB free, light about 400 MB.
    pub randomx_mode: RandomxMode,
    /// Pause on battery and continue on mains power.
    pub pause_on_battery: bool,
    /// Pause while the computer is in use; continue after `idle_minutes`.
    pub mine_only_when_idle: bool,
    pub idle_minutes: u32,
    /// While mining, check live prices every 15 minutes and stop if the
    /// current coin loses money after electricity and fees.
    pub auto_stop_unprofitable: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            currency: "USD".into(),
            electricity_price_per_kwh: 0.15,
            cpu_power_watts: 65.0,
            cpu_threads_percent: 50,
            cpu_priority: 1,
            allow_experimental: false,
            min_improvement_percent: 5.0,
            min_minutes_between_switches: 30,
            max_electricity_cost_per_day: None,
            stop_when_unprofitable: true,
            max_temperature_c: Some(85.0),
            xmrig_path: None,
            randomx_mode: RandomxMode::Auto,
            pause_on_battery: true,
            mine_only_when_idle: false,
            idle_minutes: 5,
            auto_stop_unprofitable: false,
        }
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        let currency_ok = (3..=4).contains(&self.currency.len())
            && self.currency.chars().all(|c| c.is_ascii_uppercase());
        if !currency_ok {
            return Err("currency must be a 3-letter code such as USD".into());
        }
        let finite_non_negative = |v: f64| v.is_finite() && v >= 0.0;
        if !finite_non_negative(self.electricity_price_per_kwh) {
            return Err("electricity price must be zero or more".into());
        }
        if !(finite_non_negative(self.cpu_power_watts) && self.cpu_power_watts <= 2000.0) {
            return Err("CPU power must be between 0 and 2000 W".into());
        }
        if !(1..=100).contains(&self.cpu_threads_percent) {
            return Err("CPU threads must be between 1% and 100%".into());
        }
        if self.cpu_priority > 5 {
            return Err("CPU priority must be between 0 and 5".into());
        }
        if !(finite_non_negative(self.min_improvement_percent) && self.min_improvement_percent <= 100.0) {
            return Err("minimum improvement must be between 0% and 100%".into());
        }
        if let Some(max) = self.max_electricity_cost_per_day {
            if !finite_non_negative(max) {
                return Err("maximum electricity cost must be zero or more".into());
            }
        }
        if !(1..=240).contains(&self.idle_minutes) {
            return Err("idle time must be between 1 and 240 minutes".into());
        }
        if let Some(t) = self.max_temperature_c {
            if !(t.is_finite() && (40.0..=110.0).contains(&t)) {
                return Err("temperature limit must be between 40 and 110 °C".into());
            }
        }
        Ok(())
    }

    pub fn guard_settings(&self) -> GuardSettings {
        GuardSettings {
            required_free_mb: self.randomx_mode.required_free_mb(),
            pause_on_battery: self.pause_on_battery,
            mine_only_when_idle: self.mine_only_when_idle,
            idle_minutes: self.idle_minutes,
        }
    }

    pub fn electricity_cost_per_day(&self, watts: f64) -> f64 {
        profitability_engine::electricity_per_day(watts, self.electricity_price_per_kwh).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert_eq!(Settings::default().validate(), Ok(()));
    }

    #[test]
    fn rejects_bad_values() {
        let bad = [
            Settings { currency: "usd".into(), ..Settings::default() },
            Settings { cpu_threads_percent: 0, ..Settings::default() },
            Settings { cpu_priority: 6, ..Settings::default() },
            Settings { electricity_price_per_kwh: f64::NAN, ..Settings::default() },
            Settings { max_temperature_c: Some(200.0), ..Settings::default() },
            Settings { idle_minutes: 0, ..Settings::default() },
        ];
        for s in bad {
            assert!(s.validate().is_err(), "{s:?}");
        }
    }

    #[test]
    fn missing_fields_take_defaults() {
        let s: Settings = serde_json::from_str(r#"{"currency":"NGN"}"#).unwrap();
        assert_eq!(s.currency, "NGN");
        assert_eq!(s.cpu_threads_percent, 50);
        assert_eq!(s.randomx_mode, RandomxMode::Auto);
        assert!(s.pause_on_battery);
    }
}

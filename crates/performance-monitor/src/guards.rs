//! Resource guards for computers that are also used for other things,
//! laptops especially.
//!
//! * Start (and resume) needs enough free memory for the backend.
//! * Optionally pause on battery, and continue on mains power.
//! * Optionally mine only while the computer is idle: pause on keyboard
//!   or mouse use, continue after N idle minutes.
//!
//! Guards act only inside a session the user started. A guard pause may
//! be resumed by a guard; a user pause never is.

use hardware_manager::SystemReadings;

/// RandomX needs a 2080 MiB dataset plus a 256 MiB cache in fast mode,
/// and only the 256 MiB cache in light mode. The figures below add room
/// for the miner itself and for Windows.
pub const RANDOMX_FAST_MB: u64 = 2600;
pub const RANDOMX_LIGHT_MB: u64 = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum RandomxMode {
    /// XMRig picks fast mode when memory allows.
    Auto,
    Fast,
    /// About a tenth of the speed, for computers with little memory.
    Light,
}

impl RandomxMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RandomxMode::Auto => "auto",
            RandomxMode::Fast => "fast",
            RandomxMode::Light => "light",
        }
    }

    pub fn required_free_mb(self) -> u64 {
        match self {
            RandomxMode::Auto | RandomxMode::Fast => RANDOMX_FAST_MB,
            RandomxMode::Light => RANDOMX_LIGHT_MB,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GuardSettings {
    pub required_free_mb: u64,
    pub pause_on_battery: bool,
    pub mine_only_when_idle: bool,
    pub idle_minutes: u32,
}

/// Keyboard or mouse use within this many seconds counts as "in use".
pub const ACTIVE_WITHIN_SECS: u64 = 5;

fn mb_text(mb: u64) -> String {
    if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0)
    } else {
        format!("{mb} MB")
    }
}

/// Problems that must stop a session from starting or resuming. Unknown
/// readings never block: the guard only acts on what it can measure.
pub fn start_blockers(r: &SystemReadings, g: &GuardSettings) -> Vec<String> {
    let mut problems = Vec::new();
    if let Some(free) = r.available_memory_mb {
        if free < g.required_free_mb {
            problems.push(format!(
                "only {} of memory is free and the miner needs about {}. Close other programs, or choose light mode in Settings",
                mb_text(free),
                mb_text(g.required_free_mb)
            ));
        }
    }
    if g.pause_on_battery && r.on_ac_power == Some(false) {
        problems.push("the computer is on battery; plug it in, or turn off \"pause on battery\" in Settings".into());
    }
    problems
}

/// Why a running session should pause now, if it should.
pub fn pause_reason(r: &SystemReadings, g: &GuardSettings) -> Option<String> {
    if g.pause_on_battery && r.on_ac_power == Some(false) {
        return Some("on battery".into());
    }
    if g.mine_only_when_idle {
        if let Some(idle) = r.idle_secs {
            if idle < ACTIVE_WITHIN_SECS {
                return Some("computer in use".into());
            }
        }
    }
    None
}

/// Whether a guard-paused session may continue.
pub fn may_resume(r: &SystemReadings, g: &GuardSettings) -> bool {
    if g.pause_on_battery && r.on_ac_power == Some(false) {
        return false;
    }
    if g.mine_only_when_idle {
        match r.idle_secs {
            Some(idle) if idle >= u64::from(g.idle_minutes) * 60 => {}
            Some(_) => return false,
            None => {}
        }
    }
    start_blockers(r, g).is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn readings(free: u64, ac: bool, idle: u64) -> SystemReadings {
        SystemReadings {
            total_memory_mb: Some(4096),
            available_memory_mb: Some(free),
            on_ac_power: Some(ac),
            battery_percent: None,
            idle_secs: Some(idle),
        }
    }

    fn settings(idle_only: bool) -> GuardSettings {
        GuardSettings {
            required_free_mb: RandomxMode::Fast.required_free_mb(),
            pause_on_battery: true,
            mine_only_when_idle: idle_only,
            idle_minutes: 5,
        }
    }

    #[test]
    fn memory_blocks_start() {
        let b = start_blockers(&readings(400, true, 0), &settings(false));
        assert_eq!(b.len(), 1);
        assert!(b[0].contains("400 MB"), "{}", b[0]);
        assert!(start_blockers(&readings(3000, true, 0), &settings(false)).is_empty());
        let light = GuardSettings { required_free_mb: RandomxMode::Light.required_free_mb(), ..settings(false) };
        assert!(start_blockers(&readings(500, true, 0), &light).is_empty());
    }

    #[test]
    fn battery_blocks_and_pauses() {
        assert_eq!(start_blockers(&readings(3000, false, 0), &settings(false)).len(), 1);
        assert_eq!(pause_reason(&readings(3000, false, 0), &settings(false)).as_deref(), Some("on battery"));
        assert!(!may_resume(&readings(3000, false, 999), &settings(false)));
        assert!(may_resume(&readings(3000, true, 0), &settings(false)));
        let off = GuardSettings { pause_on_battery: false, ..settings(false) };
        assert!(pause_reason(&readings(3000, false, 0), &off).is_none());
    }

    #[test]
    fn idle_only_mining() {
        let g = settings(true);
        assert_eq!(pause_reason(&readings(3000, true, 1), &g).as_deref(), Some("computer in use"));
        assert!(pause_reason(&readings(3000, true, 60), &g).is_none());
        assert!(!may_resume(&readings(3000, true, 120), &g), "needs 5 idle minutes");
        assert!(may_resume(&readings(3000, true, 300), &g));
    }

    #[test]
    fn unknown_readings_never_block() {
        let r = SystemReadings::default();
        assert!(start_blockers(&r, &settings(true)).is_empty());
        assert!(pause_reason(&r, &settings(true)).is_none());
        assert!(may_resume(&r, &settings(true)));
    }

    #[test]
    fn resume_rechecks_memory() {
        assert!(!may_resume(&readings(100, true, 999), &settings(false)));
    }
}

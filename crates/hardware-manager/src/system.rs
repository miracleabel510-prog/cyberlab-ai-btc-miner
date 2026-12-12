//! Live system readings used by the resource guards: free memory, mains
//! power and how long the user has been away from the keyboard and mouse.
//!
//! Windows: `GlobalMemoryStatusEx`, `GetSystemPowerStatus` and
//! `GetLastInputInfo`, which are cheap enough to call every few seconds.
//! Linux (development and CI): `/proc/meminfo` and
//! `/sys/class/power_supply`; idle time is not available there.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SystemReadings {
    pub total_memory_mb: Option<u64>,
    pub available_memory_mb: Option<u64>,
    /// `Some(false)` when running on battery.
    pub on_ac_power: Option<bool>,
    pub battery_percent: Option<u8>,
    /// Seconds since the last keyboard or mouse input.
    pub idle_secs: Option<u64>,
}

pub fn read_system() -> SystemReadings {
    platform::read()
}

#[cfg(windows)]
mod platform {
    use super::SystemReadings;
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    use windows_sys::Win32::System::SystemInformation::{GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};

    pub fn read() -> SystemReadings {
        let mut r = SystemReadings::default();

        // SAFETY: plain C structs, zero-initialised, with their size field set
        // as the API requires; the pointers are valid for the call.
        unsafe {
            let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
            mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut mem) != 0 {
                r.total_memory_mb = Some(mem.ullTotalPhys / (1024 * 1024));
                r.available_memory_mb = Some(mem.ullAvailPhys / (1024 * 1024));
            }

            let mut power: SYSTEM_POWER_STATUS = std::mem::zeroed();
            if GetSystemPowerStatus(&mut power) != 0 {
                let has_battery = power.BatteryFlag != 128 && power.BatteryFlag != 255;
                r.on_ac_power = match power.ACLineStatus {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                };
                if !has_battery {
                    // Desktops report no battery: treat as mains.
                    r.on_ac_power = Some(true);
                }
                if has_battery && power.BatteryLifePercent <= 100 {
                    r.battery_percent = Some(power.BatteryLifePercent);
                }
            }

            let mut input = LASTINPUTINFO {
                cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
                dwTime: 0,
            };
            if GetLastInputInfo(&mut input) != 0 {
                let idle_ms = GetTickCount().wrapping_sub(input.dwTime);
                r.idle_secs = Some(u64::from(idle_ms) / 1000);
            }
        }
        r
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{parse_meminfo, SystemReadings};

    pub fn read() -> SystemReadings {
        let mut r = SystemReadings::default();
        if let Ok(info) = std::fs::read_to_string("/proc/meminfo") {
            let (total, available) = parse_meminfo(&info);
            r.total_memory_mb = total;
            r.available_memory_mb = available;
        }
        r.on_ac_power = read_linux_power();
        r
    }

    fn read_linux_power() -> Option<bool> {
        let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
        let mut saw_battery = false;
        for e in entries.flatten() {
            let p = e.path();
            let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
            match kind.trim() {
                "Mains" => {
                    if let Ok(online) = std::fs::read_to_string(p.join("online")) {
                        return Some(online.trim() == "1");
                    }
                }
                "Battery" => saw_battery = true,
                _ => {}
            }
        }
        // No battery at all: a desktop or a server, so on mains.
        (!saw_battery).then_some(true)
    }
}

/// Parse `MemTotal` and `MemAvailable` (kB) from `/proc/meminfo` into MB.
pub fn parse_meminfo(info: &str) -> (Option<u64>, Option<u64>) {
    let field = |name: &str| {
        info.lines().find_map(|l| {
            let rest = l.strip_prefix(name)?.strip_prefix(':')?;
            rest.split_whitespace().next()?.parse::<u64>().ok().map(|kb| kb / 1024)
        })
    };
    (field("MemTotal"), field("MemAvailable"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meminfo() {
        let info = "MemTotal:        4030464 kB\nMemFree:          212000 kB\nMemAvailable:     409600 kB\n";
        assert_eq!(parse_meminfo(info), (Some(3936), Some(400)));
        assert_eq!(parse_meminfo("garbage"), (None, None));
    }

    #[test]
    fn reads_something_on_this_machine() {
        let r = read_system();
        if cfg!(target_os = "linux") {
            assert!(r.total_memory_mb.unwrap_or(0) > 0);
            assert!(r.available_memory_mb.is_some());
        }
    }
}

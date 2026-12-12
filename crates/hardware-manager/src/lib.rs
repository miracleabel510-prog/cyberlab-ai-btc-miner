//! Hardware discovery.
//!
//! * CPU: thread count from the standard library; model name from the
//!   Windows registry (`reg query`) or `/proc/cpuinfo`.
//! * NVIDIA GPUs: `nvidia-smi`, which ships with the driver.
//! * Other GPUs on Windows: `Win32_VideoController` through PowerShell.
//!   Its memory figure is capped at 4 GB by Windows, so it is reported as
//!   unknown above that.
//! * ASICs are not scanned for. Probing the local network needs the
//!   user's consent and arrives with ASIC management in Phase 2.
//!
//! Every external command runs with a timeout, and the parsers are pure
//! functions tested against captured output.
//!
//! A GPU only counts as mining hardware if a supported backend drives it
//! (NVIDIA or AMD) and it has enough memory for a DAG. Integrated Intel
//! graphics, for example, are listed but marked unusable, so the app never
//! offers GPU coins on a laptop that cannot mine them.

pub mod system;
pub mod telemetry;

pub use system::{read_system, SystemReadings};
pub use telemetry::{parse_nvidia_telemetry, read_nvidia_telemetry, GpuTelemetry};

use mining_core::ComputeClass;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Device {
    /// Stable within one detection run, e.g. `cpu0`, `nvidia0`, `gpu1`.
    pub id: String,
    pub compute: ComputeClass,
    pub vendor: String,
    pub name: String,
    pub threads: Option<u32>,
    pub memory_mb: Option<u64>,
    pub driver: Option<String>,
    /// Whether a supported backend can mine on this device.
    pub usable_for_mining: bool,
    /// Why a device cannot be used, or a caution about it.
    pub note: Option<String>,
}

/// GPUs with less memory cannot hold the KAWPOW, Etchash or Autolykos v2
/// data sets.
pub const MIN_GPU_MEMORY_MB: u64 = 4000;

impl Device {
    /// Fill `usable_for_mining` and `note` from the other fields.
    pub fn assessed(mut self) -> Self {
        let (usable, note) = match self.compute {
            ComputeClass::Cpu => (true, None),
            ComputeClass::Asic => (false, Some("ASICs mine on their own firmware; see the ASICs page".to_string())),
            ComputeClass::Gpu => match self.vendor.as_str() {
                "NVIDIA" | "AMD" => match self.memory_mb {
                    Some(mb) if mb < MIN_GPU_MEMORY_MB => (
                        false,
                        Some(format!("{mb} MB of graphics memory is too little for GPU coins (4 GB or more needed)")),
                    ),
                    _ => (true, None),
                },
                "Intel" => (
                    false,
                    Some("Intel graphics are not supported by any GPU miner this app can run".to_string()),
                ),
                _ => (false, Some("no supported GPU miner for this graphics adapter".to_string())),
            },
        };
        self.usable_for_mining = usable;
        self.note = note;
        self
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DetectionReport {
    pub devices: Vec<Device>,
    /// Problems that did not stop detection (missing tools, timeouts).
    pub warnings: Vec<String>,
}

impl DetectionReport {
    /// Hardware classes that can actually mine here.
    pub fn compute_classes(&self) -> Vec<ComputeClass> {
        let mut classes: Vec<ComputeClass> =
            self.devices.iter().filter(|d| d.usable_for_mining).map(|d| d.compute).collect();
        classes.sort();
        classes.dedup();
        classes
    }

    pub fn has(&self, class: ComputeClass) -> bool {
        self.devices.iter().any(|d| d.compute == class && d.usable_for_mining)
    }

    /// True if a usable GPU from this vendor ("NVIDIA" or "AMD") is present.
    pub fn has_gpu_vendor(&self, vendor: &str) -> bool {
        self.devices
            .iter()
            .any(|d| d.compute == ComputeClass::Gpu && d.usable_for_mining && d.vendor == vendor)
    }
}

const COMMAND_TIMEOUT: Duration = Duration::from_secs(8);

/// Run a command and return stdout, or an error string. Never blocks for
/// longer than `timeout`.
pub fn run_with_timeout(program: &str, args: &[&str], timeout: Duration) -> Result<String, String> {
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        // Short-lived system queries: don't flash a console window.
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{program}: {e}"))?;

    // Read stdout on a thread so a full pipe cannot deadlock the wait.
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let reader = std::thread::spawn(move || {
        let mut buf = String::new();
        let _ = std::io::Read::read_to_string(&mut stdout, &mut buf);
        buf
    });

    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = reader.join().unwrap_or_default();
                return if status.success() {
                    Ok(out)
                } else {
                    Err(format!("{program} exited with {status}"))
                };
            }
            Ok(None) if started.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{program} timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("{program}: {e}")),
        }
    }
}

/// Detect devices on this machine.
pub fn detect() -> DetectionReport {
    let mut report = DetectionReport::default();

    let threads = std::thread::available_parallelism().map(|n| n.get() as u32).ok();
    let name = cpu_name().unwrap_or_else(|| "Unknown CPU".to_string());
    report.devices.push(Device {
        id: "cpu0".into(),
        compute: ComputeClass::Cpu,
        vendor: vendor_from_name(&name).to_string(),
        name,
        threads,
        memory_mb: None,
        driver: None,
        usable_for_mining: true,
        note: None,
    });

    let nvidia = match run_with_timeout(
        "nvidia-smi",
        &[
            "--query-gpu=index,name,memory.total,driver_version",
            "--format=csv,noheader,nounits",
        ],
        COMMAND_TIMEOUT,
    ) {
        Ok(out) => parse_nvidia_smi(&out),
        Err(_) => Vec::new(), // No NVIDIA driver is normal.
    };
    let found_nvidia = !nvidia.is_empty();
    report.devices.extend(nvidia);

    if cfg!(windows) {
        match run_with_timeout(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-CimInstance Win32_VideoController | ForEach-Object { \"$($_.Name)|$($_.AdapterRAM)|$($_.DriverVersion)\" }",
            ],
            COMMAND_TIMEOUT,
        ) {
            Ok(out) => {
                let others = parse_video_controllers(&out)
                    .into_iter()
                    .filter(|d| !(found_nvidia && d.vendor == "NVIDIA"));
                report.devices.extend(others);
            }
            Err(e) => report.warnings.push(format!("GPU listing unavailable: {e}")),
        }
    }

    report
}

fn cpu_name() -> Option<String> {
    if cfg!(windows) {
        let out = run_with_timeout(
            "reg",
            &[
                "query",
                r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0",
                "/v",
                "ProcessorNameString",
            ],
            COMMAND_TIMEOUT,
        )
        .ok()?;
        parse_reg_cpu_name(&out)
    } else {
        let info = std::fs::read_to_string("/proc/cpuinfo").ok()?;
        parse_proc_cpuinfo(&info)
    }
}

pub fn vendor_from_name(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.contains("nvidia") || n.contains("geforce") || n.contains("quadro") || n.contains("rtx") {
        "NVIDIA"
    } else if n.contains("amd") || n.contains("radeon") || n.contains("ryzen") || n.contains("epyc") {
        "AMD"
    } else if n.contains("intel") {
        "Intel"
    } else {
        "Other"
    }
}

/// Parse `nvidia-smi --query-gpu=index,name,memory.total,driver_version
/// --format=csv,noheader,nounits`.
pub fn parse_nvidia_smi(output: &str) -> Vec<Device> {
    output
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split(',').map(str::trim).collect();
            if parts.len() < 4 || parts[1].is_empty() {
                return None;
            }
            let index: u32 = parts[0].parse().ok()?;
            Some(Device {
                id: format!("nvidia{index}"),
                compute: ComputeClass::Gpu,
                vendor: "NVIDIA".into(),
                name: parts[1].to_string(),
                threads: None,
                memory_mb: parts[2].parse().ok(),
                driver: Some(parts[3].to_string()).filter(|s| !s.is_empty()),
                usable_for_mining: false,
                note: None,
            }
            .assessed())
        })
        .collect()
}

/// Parse lines of `Name|AdapterRAM|DriverVersion`.
pub fn parse_video_controllers(output: &str) -> Vec<Device> {
    output
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .filter_map(|(i, line)| {
            let mut parts = line.split('|');
            let name = parts.next()?.trim();
            if name.is_empty() || is_virtual_adapter(name) {
                return None;
            }
            let ram: Option<u64> = parts.next().and_then(|s| s.trim().parse().ok());
            // AdapterRAM is a uint32: 4 GB or more is not representable.
            let memory_mb = ram.filter(|b| *b > 0 && *b < 0xFFF0_0000).map(|b| b / (1024 * 1024));
            let driver = parts.next().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
            Some(Device {
                id: format!("gpu{i}"),
                compute: ComputeClass::Gpu,
                vendor: vendor_from_name(name).to_string(),
                name: name.to_string(),
                threads: None,
                memory_mb,
                driver,
                usable_for_mining: false,
                note: None,
            }
            .assessed())
        })
        .collect()
}

fn is_virtual_adapter(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.contains("basic display") || n.contains("basic render") || n.contains("remote display") || n.contains("virtual")
}

/// Parse `reg query ... /v ProcessorNameString`.
pub fn parse_reg_cpu_name(output: &str) -> Option<String> {
    output.lines().find_map(|line| {
        let (_, value) = line.split_once("REG_SZ")?;
        let value = value.trim();
        (!value.is_empty()).then(|| value.to_string())
    })
}

pub fn parse_proc_cpuinfo(info: &str) -> Option<String> {
    info.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "model name").then(|| value.trim().to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nvidia_smi() {
        let out = "0, NVIDIA GeForce RTX 3060, 12288, 551.86\n1, NVIDIA GeForce RTX 4090, 24564, 551.86\n\n";
        let d = parse_nvidia_smi(out);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].id, "nvidia0");
        assert_eq!(d[1].name, "NVIDIA GeForce RTX 4090");
        assert_eq!(d[1].memory_mb, Some(24564));
        assert_eq!(d[0].driver.as_deref(), Some("551.86"));
        assert!(parse_nvidia_smi("garbage").is_empty());
        assert!(parse_nvidia_smi("NVIDIA-SMI has failed").is_empty());
    }

    #[test]
    fn parses_video_controllers() {
        let out = "AMD Radeon RX 6900 XT|4293918720|31.0.21029.1003\r\n\
                   Intel(R) UHD Graphics 750|1073741824|31.0.101.2111\r\n\
                   Microsoft Basic Display Adapter||10.0.22621.1\r\n\
                   NVIDIA GeForce RTX 3060|4293918720|31.0.15.5186\r\n";
        let d = parse_video_controllers(out);
        assert_eq!(d.len(), 3);
        assert_eq!(d[0].vendor, "AMD");
        assert_eq!(d[0].memory_mb, None, "capped value is not trusted");
        assert_eq!(d[1].vendor, "Intel");
        assert_eq!(d[1].memory_mb, Some(1024));
        assert_eq!(d[2].vendor, "NVIDIA");
        assert!(d[0].usable_for_mining, "a discrete AMD card can mine");
        assert!(!d[1].usable_for_mining, "Intel graphics cannot");
        assert!(d[1].note.as_deref().unwrap().contains("Intel"));
    }

    #[test]
    fn only_capable_gpus_count() {
        // The laptop this app was first built for: Intel HD Graphics only.
        let laptop = DetectionReport {
            devices: parse_video_controllers("Intel(R) HD Graphics Family|134217728|20.19.15.4531\r\n"),
            warnings: vec![],
        };
        assert!(!laptop.has(ComputeClass::Gpu));
        assert!(laptop.compute_classes().is_empty());

        let small = parse_nvidia_smi("0, NVIDIA GeForce GTX 1050, 2048, 551.86\n");
        assert!(!small[0].usable_for_mining);
        assert!(small[0].note.as_deref().unwrap().contains("2048 MB"));

        let rig = DetectionReport { devices: parse_nvidia_smi("0, NVIDIA GeForce RTX 3060, 12288, 551.86\n"), warnings: vec![] };
        assert!(rig.has(ComputeClass::Gpu));
        assert!(rig.has_gpu_vendor("NVIDIA"));
        assert!(!rig.has_gpu_vendor("AMD"));
    }

    #[test]
    fn parses_cpu_names() {
        let reg = "\r\nHKEY_LOCAL_MACHINE\\HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\r\n    ProcessorNameString    REG_SZ    11th Gen Intel(R) Core(TM) i9-11900 @ 2.50GHz\r\n\r\n";
        assert_eq!(parse_reg_cpu_name(reg).as_deref(), Some("11th Gen Intel(R) Core(TM) i9-11900 @ 2.50GHz"));
        assert_eq!(parse_reg_cpu_name("ERROR: not found"), None);

        let cpuinfo = "processor\t: 0\nvendor_id\t: AuthenticAMD\nmodel name\t: AMD Ryzen 9 7950X 16-Core Processor\n";
        assert_eq!(parse_proc_cpuinfo(cpuinfo).as_deref(), Some("AMD Ryzen 9 7950X 16-Core Processor"));
    }

    #[test]
    fn vendors() {
        assert_eq!(vendor_from_name("AMD Ryzen 7 5800X"), "AMD");
        assert_eq!(vendor_from_name("11th Gen Intel(R) Core(TM) i9-11900"), "Intel");
        assert_eq!(vendor_from_name("NVIDIA GeForce RTX 4090"), "NVIDIA");
        assert_eq!(vendor_from_name("Apple M2"), "Other");
    }

    #[test]
    fn detect_always_reports_a_cpu() {
        let r = detect();
        assert!(r.has(ComputeClass::Cpu));
        assert_eq!(r.devices[0].id, "cpu0");
        assert!(r.compute_classes().contains(&ComputeClass::Cpu));
    }

    #[cfg(unix)]
    #[test]
    fn timeouts_are_enforced() {
        let started = Instant::now();
        let r = run_with_timeout("sleep", &["5"], Duration::from_millis(200));
        assert!(r.unwrap_err().contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(run_with_timeout("echo", &["hi"], COMMAND_TIMEOUT).unwrap().trim(), "hi");
        assert!(run_with_timeout("definitely-not-a-real-binary", &[], COMMAND_TIMEOUT).is_err());
    }
}

//! XMRig command line for CPU (RandomX / Monero) mining.
//!
//! XMRig is GPL-3.0. It is run as a separate program and never linked,
//! so this application's own licence is unaffected. Official XMRig builds
//! keep a minimum 1% developer donation; the UI says so.

use std::path::PathBuf;

/// Everything needed to start XMRig. Values must already be validated by
/// the pool and wallet managers; this module only formats them.
#[derive(Debug, Clone, PartialEq)]
pub struct XmrigConfig {
    pub executable: PathBuf,
    /// `host:port` (IPv6 in brackets).
    pub pool_host_port: String,
    pub tls: bool,
    pub wallet: String,
    pub worker: String,
    /// Percentage of CPU threads XMRig may use, 1–100.
    pub cpu_max_threads_hint: u8,
    /// Process priority 0 (idle) to 5 (highest). Default 1 keeps the
    /// desktop responsive.
    pub cpu_priority: u8,
    /// Local HTTP API for live statistics, bound to 127.0.0.1 only.
    pub api_port: u16,
    /// Per-session random bearer token for that API.
    pub api_token: String,
    /// 1% is the minimum official XMRig builds accept.
    pub donate_level: u8,
    /// "auto", "fast" or "light".
    pub randomx_mode: &'static str,
    /// Pool password, if the pool needs one. Otherwise the worker name is
    /// sent, which is what most Monero pools expect.
    pub password: Option<String>,
}

impl XmrigConfig {
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            "--no-color".to_string(),
            "--coin=monero".to_string(),
            format!("--url={}", self.pool_host_port),
            format!("--user={}", self.wallet),
            format!("--pass={}", self.password.as_deref().unwrap_or(&self.worker)),
            format!("--rig-id={}", self.worker),
            "--keepalive".to_string(),
            format!("--cpu-max-threads-hint={}", self.cpu_max_threads_hint.clamp(1, 100)),
            format!("--cpu-priority={}", self.cpu_priority.min(5)),
            format!("--donate-level={}", self.donate_level.max(1)),
            "--http-host=127.0.0.1".to_string(),
            format!("--http-port={}", self.api_port),
            format!("--http-access-token={}", self.api_token),
            "--print-time=60".to_string(),
            format!("--randomx-mode={}", self.randomx_mode),
        ];
        if self.tls {
            args.push("--tls".to_string());
        }
        args
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> XmrigConfig {
        XmrigConfig {
            executable: PathBuf::from("xmrig.exe"),
            pool_host_port: "pool.example.com:3333".into(),
            tls: false,
            wallet: "4ADDR".into(),
            worker: "rig1".into(),
            cpu_max_threads_hint: 50,
            cpu_priority: 1,
            api_port: 18088,
            api_token: "tok".into(),
            donate_level: 1,
            randomx_mode: "auto",
            password: None,
        }
    }

    #[test]
    fn builds_arguments() {
        let a = cfg().args();
        assert!(a.contains(&"--url=pool.example.com:3333".to_string()));
        assert!(a.contains(&"--user=4ADDR".to_string()));
        assert!(a.contains(&"--http-host=127.0.0.1".to_string()));
        assert!(a.contains(&"--cpu-max-threads-hint=50".to_string()));
        assert!(!a.contains(&"--tls".to_string()));
        assert!(a.contains(&"--randomx-mode=auto".to_string()));
        let tls = XmrigConfig { tls: true, ..cfg() }.args();
        assert!(tls.contains(&"--tls".to_string()));
    }

    #[test]
    fn clamps_limits() {
        let a = XmrigConfig { cpu_max_threads_hint: 0, cpu_priority: 9, donate_level: 0, ..cfg() }.args();
        assert!(a.contains(&"--cpu-max-threads-hint=1".to_string()));
        assert!(a.contains(&"--cpu-priority=5".to_string()));
        assert!(a.contains(&"--donate-level=1".to_string()));
        let a = XmrigConfig { cpu_max_threads_hint: 200, ..cfg() }.args();
        assert!(a.contains(&"--cpu-max-threads-hint=100".to_string()));
    }

    #[test]
    fn pool_password_replaces_the_worker_name() {
        let mut c = cfg();
        assert!(c.args().contains(&"--pass=rig1".to_string()));
        c.password = Some("s3cret".into());
        let a = c.args();
        assert!(a.contains(&"--pass=s3cret".to_string()));
        assert!(a.contains(&"--rig-id=rig1".to_string()));
    }
}

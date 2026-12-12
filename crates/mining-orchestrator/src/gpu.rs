//! Command lines for the GPU backends.
//!
//! * T-Rex (NVIDIA): `-a`, `-o`, `-u`, `-p`; HTTP API bound to 127.0.0.1
//!   and read-only; `--no-watchdog` so there is exactly one process to
//!   supervise; its own `--temperature-limit` as a second safety net.
//! * TeamRedMiner (AMD): `-a`, `-o`, `-u`, `-p`; the sgminer-compatible API
//!   (`--api_listen`) bound to 127.0.0.1, read by the same client as the
//!   ASIC page; its own `--temp_limit` as a second safety net.
//!
//! Both are closed source and keep a developer fee (see
//! [`BackendKind::dev_fee_percent`]); the UI shows it before Start.

use mining_core::{Algorithm, BackendKind};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuConfigError {
    NotAGpuBackend(BackendKind),
    UnsupportedAlgorithm(BackendKind, Algorithm),
}

impl fmt::Display for GpuConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GpuConfigError::NotAGpuBackend(b) => write!(f, "{b} is not a GPU miner"),
            GpuConfigError::UnsupportedAlgorithm(b, a) => write!(f, "{b} cannot mine {a}"),
        }
    }
}

impl std::error::Error for GpuConfigError {}

/// The backend's own name for an algorithm.
pub fn algorithm_arg(backend: BackendKind, algorithm: Algorithm) -> Option<&'static str> {
    match (backend, algorithm) {
        (BackendKind::Trex | BackendKind::Teamredminer, Algorithm::KawPow) => Some("kawpow"),
        (BackendKind::Trex | BackendKind::Teamredminer, Algorithm::Etchash) => Some("etchash"),
        (BackendKind::Trex | BackendKind::Teamredminer, Algorithm::Autolykos2) => Some("autolykos2"),
        _ => None,
    }
}

/// Everything needed to start a GPU backend. Values must already be
/// validated by the pool and wallet managers; this module only formats them.
#[derive(Debug, Clone, PartialEq)]
pub struct GpuMinerConfig {
    pub backend: BackendKind,
    pub algorithm: Algorithm,
    /// `stratum+tcp://host:port` or `stratum+ssl://host:port`.
    pub pool_url: String,
    pub wallet: String,
    pub worker: String,
    /// Local statistics API, bound to 127.0.0.1 only.
    pub api_port: u16,
    /// The backend stops a GPU above this; the app's own limit stops the
    /// whole session.
    pub temperature_limit_c: Option<u8>,
    /// Pool password; "x" (the usual placeholder) when not set.
    pub password: Option<String>,
}

impl GpuMinerConfig {
    /// Pools for these coins take `wallet.worker` as the user name.
    fn user(&self) -> String {
        if self.worker.is_empty() {
            self.wallet.clone()
        } else {
            format!("{}.{}", self.wallet, self.worker)
        }
    }

    pub fn args(&self) -> Result<Vec<String>, GpuConfigError> {
        let algo = algorithm_arg(self.backend, self.algorithm)
            .ok_or(GpuConfigError::UnsupportedAlgorithm(self.backend, self.algorithm))?;
        let mut args = vec![
            "-a".to_string(),
            algo.to_string(),
            "-o".to_string(),
            self.pool_url.clone(),
            "-u".to_string(),
            self.user(),
            "-p".to_string(),
            self.password.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| "x".to_string()),
        ];
        let limit = self.temperature_limit_c.map(|t| t.clamp(50, 100));
        match self.backend {
            BackendKind::Trex => {
                args.extend([
                    "--api-bind-http".to_string(),
                    format!("127.0.0.1:{}", self.api_port),
                    "--api-read-only".to_string(),
                    "--no-watchdog".to_string(),
                ]);
                if let Some(t) = limit {
                    args.extend([
                        "--temperature-limit".to_string(),
                        t.to_string(),
                        "--temperature-start".to_string(),
                        (t - 15).to_string(),
                    ]);
                }
            }
            BackendKind::Teamredminer => {
                args.push(format!("--api_listen=127.0.0.1:{}", self.api_port));
                if let Some(t) = limit {
                    args.push(format!("--temp_limit={t}"));
                    args.push(format!("--temp_resume={}", t - 15));
                }
            }
            other => return Err(GpuConfigError::NotAGpuBackend(other)),
        }
        Ok(args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(backend: BackendKind, algorithm: Algorithm) -> GpuMinerConfig {
        GpuMinerConfig {
            backend,
            algorithm,
            pool_url: "stratum+tcp://rvn.pool.example:6060".into(),
            wallet: "RWALLET".into(),
            worker: "rig1".into(),
            api_port: 40123,
            temperature_limit_c: Some(83),
            password: None,
        }
    }

    fn pair(args: &[String], flag: &str) -> Option<String> {
        args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned()
    }

    #[test]
    fn trex_arguments() {
        let a = cfg(BackendKind::Trex, Algorithm::KawPow).args().unwrap();
        assert_eq!(pair(&a, "-a").as_deref(), Some("kawpow"));
        assert_eq!(pair(&a, "-o").as_deref(), Some("stratum+tcp://rvn.pool.example:6060"));
        assert_eq!(pair(&a, "-u").as_deref(), Some("RWALLET.rig1"));
        assert_eq!(pair(&a, "--api-bind-http").as_deref(), Some("127.0.0.1:40123"));
        assert!(a.contains(&"--api-read-only".to_string()));
        assert!(a.contains(&"--no-watchdog".to_string()));
        assert_eq!(pair(&a, "--temperature-limit").as_deref(), Some("83"));
        assert_eq!(pair(&a, "--temperature-start").as_deref(), Some("68"));
    }

    #[test]
    fn teamredminer_arguments() {
        let a = cfg(BackendKind::Teamredminer, Algorithm::Autolykos2).args().unwrap();
        assert_eq!(pair(&a, "-a").as_deref(), Some("autolykos2"));
        assert!(a.contains(&"--api_listen=127.0.0.1:40123".to_string()));
        assert!(a.contains(&"--temp_limit=83".to_string()));
        assert!(a.contains(&"--temp_resume=68".to_string()));
        let etc = cfg(BackendKind::Teamredminer, Algorithm::Etchash).args().unwrap();
        assert_eq!(pair(&etc, "-a").as_deref(), Some("etchash"));
    }

    #[test]
    fn api_is_never_bound_beyond_loopback() {
        for backend in [BackendKind::Trex, BackendKind::Teamredminer] {
            let a = cfg(backend, Algorithm::Etchash).args().unwrap();
            assert!(!a.iter().any(|x| x.contains("0.0.0.0")), "{backend}");
            assert!(a.iter().any(|x| x.contains("127.0.0.1:40123")), "{backend}");
        }
    }

    #[test]
    fn limits_and_errors() {
        let hot = GpuMinerConfig { temperature_limit_c: Some(120), ..cfg(BackendKind::Trex, Algorithm::KawPow) };
        assert_eq!(pair(&hot.args().unwrap(), "--temperature-limit").as_deref(), Some("100"));
        let none = GpuMinerConfig { temperature_limit_c: None, worker: String::new(), ..cfg(BackendKind::Trex, Algorithm::KawPow) };
        let a = none.args().unwrap();
        assert!(!a.contains(&"--temperature-limit".to_string()));
        assert_eq!(pair(&a, "-u").as_deref(), Some("RWALLET"));
        assert_eq!(
            cfg(BackendKind::Trex, Algorithm::RandomX).args(),
            Err(GpuConfigError::UnsupportedAlgorithm(BackendKind::Trex, Algorithm::RandomX))
        );
        assert_eq!(
            cfg(BackendKind::Xmrig, Algorithm::KawPow).args(),
            Err(GpuConfigError::UnsupportedAlgorithm(BackendKind::Xmrig, Algorithm::KawPow))
        );
    }

    #[test]
    fn pool_password() {
        assert_eq!(pair(&cfg(BackendKind::Trex, Algorithm::KawPow).args().unwrap(), "-p").as_deref(), Some("x"));
        let with = GpuMinerConfig { password: Some("c=RVN".into()), ..cfg(BackendKind::Teamredminer, Algorithm::KawPow) };
        assert_eq!(pair(&with.args().unwrap(), "-p").as_deref(), Some("c=RVN"));
    }

    #[test]
    fn every_registered_gpu_coin_has_an_algorithm_name() {
        for algo in [Algorithm::KawPow, Algorithm::Etchash, Algorithm::Autolykos2] {
            for backend in [BackendKind::Trex, BackendKind::Teamredminer] {
                assert!(algorithm_arg(backend, algo).is_some(), "{backend} {algo}");
            }
        }
    }
}

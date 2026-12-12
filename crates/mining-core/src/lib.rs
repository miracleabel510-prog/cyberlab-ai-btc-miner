//! Shared domain types for CyberLab AI BTC Miner.
//!
//! Everything here is plain data with no I/O, so every other crate can
//! depend on it. The only optional dependency is `serde`, used by the
//! desktop app to send these types to the UI.

use std::fmt;

/// Seconds since the Unix epoch.
pub type UnixSeconds = u64;

/// Current wall-clock time in Unix seconds (0 if the clock is before 1970).
pub fn now_unix() -> UnixSeconds {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Cryptocurrencies in the initial integration registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum CoinId {
    #[cfg_attr(feature = "serde", serde(rename = "BTC"))]
    Btc,
    #[cfg_attr(feature = "serde", serde(rename = "LTC"))]
    Ltc,
    #[cfg_attr(feature = "serde", serde(rename = "DOGE"))]
    Doge,
    #[cfg_attr(feature = "serde", serde(rename = "XMR"))]
    Xmr,
    #[cfg_attr(feature = "serde", serde(rename = "RVN"))]
    Rvn,
    #[cfg_attr(feature = "serde", serde(rename = "ETC"))]
    Etc,
    #[cfg_attr(feature = "serde", serde(rename = "ZEC"))]
    Zec,
    #[cfg_attr(feature = "serde", serde(rename = "ERG"))]
    Erg,
}

impl CoinId {
    pub const ALL: [CoinId; 8] = [
        CoinId::Btc,
        CoinId::Ltc,
        CoinId::Doge,
        CoinId::Xmr,
        CoinId::Rvn,
        CoinId::Etc,
        CoinId::Zec,
        CoinId::Erg,
    ];

    pub fn ticker(self) -> &'static str {
        match self {
            CoinId::Btc => "BTC",
            CoinId::Ltc => "LTC",
            CoinId::Doge => "DOGE",
            CoinId::Xmr => "XMR",
            CoinId::Rvn => "RVN",
            CoinId::Etc => "ETC",
            CoinId::Zec => "ZEC",
            CoinId::Erg => "ERG",
        }
    }

    /// Parse a ticker, ignoring case and surrounding whitespace.
    pub fn from_ticker(s: &str) -> Option<CoinId> {
        let s = s.trim();
        CoinId::ALL
            .into_iter()
            .find(|c| c.ticker().eq_ignore_ascii_case(s))
    }
}

impl fmt::Display for CoinId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.ticker())
    }
}

/// Proof-of-work algorithms the registry knows about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Algorithm {
    #[cfg_attr(feature = "serde", serde(rename = "sha256d"))]
    Sha256d,
    #[cfg_attr(feature = "serde", serde(rename = "scrypt"))]
    Scrypt,
    #[cfg_attr(feature = "serde", serde(rename = "randomx"))]
    RandomX,
    #[cfg_attr(feature = "serde", serde(rename = "kawpow"))]
    KawPow,
    #[cfg_attr(feature = "serde", serde(rename = "etchash"))]
    Etchash,
    #[cfg_attr(feature = "serde", serde(rename = "equihash_200_9"))]
    Equihash200_9,
    #[cfg_attr(feature = "serde", serde(rename = "autolykos2"))]
    Autolykos2,
}

impl Algorithm {
    pub const ALL: [Algorithm; 7] = [
        Algorithm::Sha256d,
        Algorithm::Scrypt,
        Algorithm::RandomX,
        Algorithm::KawPow,
        Algorithm::Etchash,
        Algorithm::Equihash200_9,
        Algorithm::Autolykos2,
    ];

    /// Stable identifier, also used as the database key.
    pub fn id(self) -> &'static str {
        match self {
            Algorithm::Sha256d => "sha256d",
            Algorithm::Scrypt => "scrypt",
            Algorithm::RandomX => "randomx",
            Algorithm::KawPow => "kawpow",
            Algorithm::Etchash => "etchash",
            Algorithm::Equihash200_9 => "equihash_200_9",
            Algorithm::Autolykos2 => "autolykos2",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Algorithm::Sha256d => "SHA-256d",
            Algorithm::Scrypt => "Scrypt",
            Algorithm::RandomX => "RandomX",
            Algorithm::KawPow => "KAWPOW",
            Algorithm::Etchash => "Etchash",
            Algorithm::Equihash200_9 => "Equihash 200,9",
            Algorithm::Autolykos2 => "Autolykos v2",
        }
    }

    /// Equihash counts solutions, every other algorithm counts hashes.
    pub fn hashrate_unit(self) -> &'static str {
        match self {
            Algorithm::Equihash200_9 => "Sol/s",
            _ => "H/s",
        }
    }
}

impl fmt::Display for Algorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Broad class of hardware a workload runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum ComputeClass {
    Cpu,
    Gpu,
    /// External, network-attached mining hardware. ASICs run their own
    /// firmware and connect to the pool themselves; this app can only
    /// configure and monitor them.
    Asic,
}

impl fmt::Display for ComputeClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ComputeClass::Cpu => "CPU",
            ComputeClass::Gpu => "GPU",
            ComputeClass::Asic => "ASIC",
        })
    }
}

/// External, independently maintained mining programs the orchestrator
/// knows how to drive. Algorithms are never reimplemented in this repo, and
/// no backend is ever downloaded by the app: the user installs it, and the
/// app runs it only after the user has trusted its SHA-256.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "lowercase")
)]
pub enum BackendKind {
    /// XMRig (GPL-3.0), CPU. Run as a separate process, never linked.
    Xmrig,
    /// T-Rex (closed source), NVIDIA GPUs.
    Trex,
    /// TeamRedMiner (closed source), AMD GPUs.
    Teamredminer,
}

impl BackendKind {
    pub const ALL: [BackendKind; 3] = [BackendKind::Xmrig, BackendKind::Trex, BackendKind::Teamredminer];

    /// Stable identifier, used in the database and settings.
    pub fn id(self) -> &'static str {
        match self {
            BackendKind::Xmrig => "xmrig",
            BackendKind::Trex => "trex",
            BackendKind::Teamredminer => "teamredminer",
        }
    }

    pub fn from_id(id: &str) -> Option<BackendKind> {
        BackendKind::ALL.into_iter().find(|b| b.id() == id)
    }

    pub fn display_name(self) -> &'static str {
        match self {
            BackendKind::Xmrig => "XMRig",
            BackendKind::Trex => "T-Rex",
            BackendKind::Teamredminer => "TeamRedMiner",
        }
    }

    /// Usual file name of the Windows executable, shown as a hint.
    pub fn executable_hint(self) -> &'static str {
        match self {
            BackendKind::Xmrig => "xmrig.exe",
            BackendKind::Trex => "t-rex.exe",
            BackendKind::Teamredminer => "teamredminer.exe",
        }
    }

    pub fn compute(self) -> ComputeClass {
        match self {
            BackendKind::Xmrig => ComputeClass::Cpu,
            BackendKind::Trex | BackendKind::Teamredminer => ComputeClass::Gpu,
        }
    }

    /// GPU vendor this backend drives, if it is a GPU backend.
    pub fn gpu_vendor(self) -> Option<&'static str> {
        match self {
            BackendKind::Xmrig => None,
            BackendKind::Trex => Some("NVIDIA"),
            BackendKind::Teamredminer => Some("AMD"),
        }
    }

    /// The developer fee the backend keeps, in percent of mining time, as
    /// published by its authors. Shown to the user and used in estimates.
    pub fn dev_fee_percent(self, algorithm: Algorithm) -> f64 {
        match (self, algorithm) {
            (BackendKind::Xmrig, _) => 1.0,
            (BackendKind::Trex, Algorithm::Autolykos2) => 2.0,
            (BackendKind::Trex, _) => 1.0,
            (BackendKind::Teamredminer, Algorithm::Etchash) => 1.0,
            (BackendKind::Teamredminer, _) => 2.0,
        }
    }
}

impl fmt::Display for BackendKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.display_name())
    }
}

/// Format a rate with SI prefixes, e.g. `format_rate(12_340.0, "H/s")`
/// gives `"12.34 kH/s"`.
pub fn format_rate(value: f64, unit: &str) -> String {
    if !value.is_finite() || value < 0.0 {
        return format!("— {unit}");
    }
    const PREFIXES: [&str; 7] = ["", "k", "M", "G", "T", "P", "E"];
    let mut v = value;
    let mut i = 0;
    while v >= 1000.0 && i < PREFIXES.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    format!("{v:.2} {}{unit}", PREFIXES[i])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tickers_round_trip() {
        for c in CoinId::ALL {
            assert_eq!(CoinId::from_ticker(c.ticker()), Some(c));
            assert_eq!(CoinId::from_ticker(&c.ticker().to_lowercase()), Some(c));
        }
        assert_eq!(CoinId::from_ticker(" xmr "), Some(CoinId::Xmr));
        assert_eq!(CoinId::from_ticker("ETH"), None);
    }

    #[test]
    fn algorithm_ids_are_unique() {
        let mut ids: Vec<_> = Algorithm::ALL.iter().map(|a| a.id()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), Algorithm::ALL.len());
    }

    #[test]
    fn formats_rates() {
        assert_eq!(format_rate(0.0, "H/s"), "0.00 H/s");
        assert_eq!(format_rate(12_340.0, "H/s"), "12.34 kH/s");
        assert_eq!(format_rate(200e12, "H/s"), "200.00 TH/s");
        assert_eq!(format_rate(f64::NAN, "H/s"), "— H/s");
    }
}

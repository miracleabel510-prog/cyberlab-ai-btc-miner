//! Algorithm and coin registry.
//!
//! The registry is the single source of truth for what the application
//! can actually do. Every coin carries an integration status, and the UI
//! and Smart Mining both read it, so the app never advertises a
//! capability it does not have.
//!
//! A status may move to `SupportedTested` only after the integration has
//! mined accepted shares on a real pool with reference hardware, and the
//! result is recorded in `docs/algorithms/verification.md`.

use mining_core::{Algorithm, BackendKind, CoinId, ComputeClass};

use BackendKind::{Teamredminer, Trex, Xmrig};

const GPU_BACKENDS: &[BackendKind] = &[Trex, Teamredminer];

/// How far along an integration is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum SupportStatus {
    /// Verified end to end with accepted shares on reference hardware.
    SupportedTested,
    /// Implemented, but not yet verified end to end. Runs only when the
    /// user enables experimental integrations.
    SupportedExperimental,
    /// The hardware class cannot mine this coin competitively, or at all.
    HardwareIncompatible,
    /// Planned, not built.
    NotYetImplemented,
}

impl SupportStatus {
    pub fn is_runnable(self, allow_experimental: bool) -> bool {
        match self {
            SupportStatus::SupportedTested => true,
            SupportStatus::SupportedExperimental => allow_experimental,
            SupportStatus::HardwareIncompatible | SupportStatus::NotYetImplemented => false,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            SupportStatus::SupportedTested => "Supported and tested",
            SupportStatus::SupportedExperimental => "Supported but experimental",
            SupportStatus::HardwareIncompatible => "Hardware incompatible",
            SupportStatus::NotYetImplemented => "Not yet implemented",
        }
    }
}

/// Static facts about an algorithm.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct AlgorithmInfo {
    pub algorithm: Algorithm,
    pub name: &'static str,
    pub hashrate_unit: &'static str,
    /// Hardware classes that can mine this algorithm competitively.
    pub viable_compute: &'static [ComputeClass],
}

/// Static facts about a coin plus the state of our integration.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct CoinProfile {
    pub coin: CoinId,
    pub name: &'static str,
    pub algorithm: Algorithm,
    /// Protocol target, used as a default. Live data should override it.
    pub target_block_time_secs: u32,
    /// Hardware classes that can mine this coin competitively.
    pub viable_compute: &'static [ComputeClass],
    /// State of *our* integration on the hardware classes its backends
    /// cover.
    pub integration: SupportStatus,
    /// External backends that can perform the hashing, in order of
    /// preference. Empty when not integrated.
    pub backends: &'static [BackendKind],
    /// Coins mined at the same time by the same hardware (merged mining).
    pub merge_mined_with: Option<CoinId>,
    pub notes: &'static str,
}

impl CoinProfile {
    /// Support status of this coin on a given hardware class.
    pub fn support_on(&self, class: ComputeClass) -> SupportStatus {
        if !self.viable_compute.contains(&class) {
            SupportStatus::HardwareIncompatible
        } else if self.backends.iter().any(|b| b.compute() == class) {
            self.integration
        } else {
            // Viable hardware, but none of our backends drive it (an
            // Etchash ASIC, say).
            SupportStatus::NotYetImplemented
        }
    }

    /// Backends that can mine this coin on a hardware class.
    pub fn backends_on(&self, class: ComputeClass) -> impl Iterator<Item = BackendKind> + '_ {
        self.backends.iter().copied().filter(move |b| b.compute() == class)
    }

    /// Best status across the hardware classes the user actually has.
    pub fn best_support_on(&self, classes: &[ComputeClass]) -> SupportStatus {
        let rank = |s: SupportStatus| match s {
            SupportStatus::SupportedTested => 0,
            SupportStatus::SupportedExperimental => 1,
            SupportStatus::NotYetImplemented => 2,
            SupportStatus::HardwareIncompatible => 3,
        };
        classes
            .iter()
            .map(|c| self.support_on(*c))
            .min_by_key(|s| rank(*s))
            .unwrap_or(SupportStatus::HardwareIncompatible)
    }
}

use ComputeClass::{Asic, Cpu, Gpu};

static ALGORITHMS: [AlgorithmInfo; 7] = [
    AlgorithmInfo {
        algorithm: Algorithm::Sha256d,
        name: "SHA-256d",
        hashrate_unit: "H/s",
        viable_compute: &[Asic],
    },
    AlgorithmInfo {
        algorithm: Algorithm::Scrypt,
        name: "Scrypt",
        hashrate_unit: "H/s",
        viable_compute: &[Asic],
    },
    AlgorithmInfo {
        algorithm: Algorithm::RandomX,
        name: "RandomX",
        hashrate_unit: "H/s",
        viable_compute: &[Cpu],
    },
    AlgorithmInfo {
        algorithm: Algorithm::KawPow,
        name: "KAWPOW",
        hashrate_unit: "H/s",
        viable_compute: &[Gpu],
    },
    AlgorithmInfo {
        algorithm: Algorithm::Etchash,
        name: "Etchash",
        hashrate_unit: "H/s",
        viable_compute: &[Gpu, Asic],
    },
    AlgorithmInfo {
        algorithm: Algorithm::Equihash200_9,
        name: "Equihash 200,9",
        hashrate_unit: "Sol/s",
        viable_compute: &[Asic],
    },
    AlgorithmInfo {
        algorithm: Algorithm::Autolykos2,
        name: "Autolykos v2",
        hashrate_unit: "H/s",
        viable_compute: &[Gpu],
    },
];

static COINS: [CoinProfile; 8] = [
    CoinProfile {
        coin: CoinId::Btc,
        name: "Bitcoin",
        algorithm: Algorithm::Sha256d,
        target_block_time_secs: 600,
        viable_compute: &[Asic],
        integration: SupportStatus::NotYetImplemented,
        backends: &[],
        merge_mined_with: None,
        notes: "ASIC only. ASICs mine on their own firmware; the ASICs page \
                monitors cgminer-compatible ones on your network (experimental).",
    },
    CoinProfile {
        coin: CoinId::Ltc,
        name: "Litecoin",
        algorithm: Algorithm::Scrypt,
        target_block_time_secs: 150,
        viable_compute: &[Asic],
        integration: SupportStatus::NotYetImplemented,
        backends: &[],
        merge_mined_with: Some(CoinId::Doge),
        notes: "ASIC only. Scrypt ASICs merge-mine LTC and DOGE together; \
                monitor them on the ASICs page.",
    },
    CoinProfile {
        coin: CoinId::Doge,
        name: "Dogecoin",
        algorithm: Algorithm::Scrypt,
        target_block_time_secs: 60,
        viable_compute: &[Asic],
        integration: SupportStatus::NotYetImplemented,
        backends: &[],
        merge_mined_with: Some(CoinId::Ltc),
        notes: "ASIC only. Scrypt ASICs merge-mine LTC and DOGE together; \
                monitor them on the ASICs page.",
    },
    CoinProfile {
        coin: CoinId::Xmr,
        name: "Monero",
        algorithm: Algorithm::RandomX,
        target_block_time_secs: 120,
        viable_compute: &[Cpu],
        integration: SupportStatus::SupportedExperimental,
        backends: &[Xmrig],
        merge_mined_with: None,
        notes: "CPU via XMRig, run as a separate process. Experimental until \
                verified with accepted shares on reference hardware. XMRig \
                keeps a 1% developer donation by default.",
    },
    CoinProfile {
        coin: CoinId::Rvn,
        name: "Ravencoin",
        algorithm: Algorithm::KawPow,
        target_block_time_secs: 60,
        viable_compute: &[Gpu],
        integration: SupportStatus::SupportedExperimental,
        backends: GPU_BACKENDS,
        merge_mined_with: None,
        notes: "GPU via T-Rex (NVIDIA, 1% developer fee) or TeamRedMiner \
                (AMD, 2%), run as a separate process. The KAWPOW DAG keeps \
                growing, so cards with 8 GB of memory are the safe choice. \
                Experimental until verified with accepted shares.",
    },
    CoinProfile {
        coin: CoinId::Etc,
        name: "Ethereum Classic",
        algorithm: Algorithm::Etchash,
        target_block_time_secs: 13,
        viable_compute: &[Gpu, Asic],
        integration: SupportStatus::SupportedExperimental,
        backends: GPU_BACKENDS,
        merge_mined_with: None,
        notes: "GPU via T-Rex (NVIDIA, 1% developer fee) or TeamRedMiner \
                (AMD, 1%). Etchash ASICs mine on their own firmware; monitor \
                them on the ASICs page. Experimental until verified with \
                accepted shares.",
    },
    CoinProfile {
        coin: CoinId::Zec,
        name: "Zcash",
        algorithm: Algorithm::Equihash200_9,
        target_block_time_secs: 75,
        viable_compute: &[Asic],
        integration: SupportStatus::NotYetImplemented,
        backends: &[],
        merge_mined_with: None,
        notes: "ASIC only. GPUs can run Equihash 200,9 but have not been \
                competitive on Zcash since Equihash ASICs arrived in 2018.",
    },
    CoinProfile {
        coin: CoinId::Erg,
        name: "Ergo",
        algorithm: Algorithm::Autolykos2,
        target_block_time_secs: 120,
        viable_compute: &[Gpu],
        integration: SupportStatus::SupportedExperimental,
        backends: GPU_BACKENDS,
        merge_mined_with: None,
        notes: "GPU via T-Rex (NVIDIA, 2% developer fee) or TeamRedMiner \
                (AMD, 2%). Experimental until verified with accepted shares.",
    },
];

pub fn algorithms() -> &'static [AlgorithmInfo] {
    &ALGORITHMS
}

pub fn algorithm(a: Algorithm) -> &'static AlgorithmInfo {
    ALGORITHMS
        .iter()
        .find(|info| info.algorithm == a)
        .expect("every Algorithm variant is registered (checked by tests)")
}

pub fn coins() -> &'static [CoinProfile] {
    &COINS
}

pub fn coin(id: CoinId) -> &'static CoinProfile {
    COINS
        .iter()
        .find(|p| p.coin == id)
        .expect("every CoinId variant is registered (checked by tests)")
}

/// Coins that can be started on the given hardware right now.
pub fn runnable_coins(
    classes: &[ComputeClass],
    allow_experimental: bool,
) -> Vec<&'static CoinProfile> {
    COINS
        .iter()
        .filter(|p| p.best_support_on(classes).is_runnable(allow_experimental))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_coin_and_algorithm_is_registered_once() {
        for id in CoinId::ALL {
            assert_eq!(COINS.iter().filter(|p| p.coin == id).count(), 1, "{id}");
        }
        for a in Algorithm::ALL {
            assert_eq!(ALGORITHMS.iter().filter(|i| i.algorithm == a).count(), 1, "{a}");
            assert_eq!(algorithm(a).hashrate_unit, a.hashrate_unit());
        }
    }

    #[test]
    fn coin_hardware_is_a_subset_of_its_algorithm_hardware() {
        for p in coins() {
            let algo = algorithm(p.algorithm);
            for c in p.viable_compute {
                assert!(algo.viable_compute.contains(c), "{} on {c}", p.coin);
            }
        }
    }

    #[test]
    fn supported_coins_name_a_backend() {
        for p in coins() {
            let supported = matches!(
                p.integration,
                SupportStatus::SupportedTested | SupportStatus::SupportedExperimental
            );
            assert_eq!(supported, !p.backends.is_empty(), "{}", p.coin);
            for b in p.backends {
                assert!(p.viable_compute.contains(&b.compute()), "{} backend {b}", p.coin);
            }
        }
    }

    #[test]
    fn integration_status_is_never_hardware_incompatible() {
        // Hardware incompatibility is derived per compute class, not stored.
        for p in coins() {
            assert_ne!(p.integration, SupportStatus::HardwareIncompatible, "{}", p.coin);
        }
    }

    #[test]
    fn merge_mining_is_symmetric() {
        for p in coins() {
            if let Some(other) = p.merge_mined_with {
                assert_eq!(coin(other).merge_mined_with, Some(p.coin));
                assert_eq!(coin(other).algorithm, p.algorithm);
            }
        }
    }

    #[test]
    fn hardware_reality() {
        assert_eq!(coin(CoinId::Btc).support_on(Cpu), SupportStatus::HardwareIncompatible);
        assert_eq!(coin(CoinId::Btc).support_on(Gpu), SupportStatus::HardwareIncompatible);
        assert_eq!(coin(CoinId::Zec).support_on(Gpu), SupportStatus::HardwareIncompatible);
        assert_eq!(coin(CoinId::Xmr).support_on(Gpu), SupportStatus::HardwareIncompatible);
        assert_eq!(coin(CoinId::Xmr).support_on(Cpu), SupportStatus::SupportedExperimental);
        assert_eq!(coin(CoinId::Rvn).support_on(Cpu), SupportStatus::HardwareIncompatible);
        assert_eq!(coin(CoinId::Rvn).support_on(Gpu), SupportStatus::SupportedExperimental);
    }

    #[test]
    fn runnable_coins_respect_the_experimental_switch() {
        assert!(runnable_coins(&[Cpu, Gpu], false).is_empty());
        let ids = |classes: &[ComputeClass]| -> Vec<CoinId> {
            runnable_coins(classes, true).iter().map(|p| p.coin).collect()
        };
        assert_eq!(ids(&[Cpu]), vec![CoinId::Xmr]);
        assert_eq!(ids(&[Gpu]), vec![CoinId::Rvn, CoinId::Etc, CoinId::Erg]);
        assert_eq!(ids(&[Cpu, Gpu]), vec![CoinId::Xmr, CoinId::Rvn, CoinId::Etc, CoinId::Erg]);
        assert!(ids(&[Asic]).is_empty());
    }

    #[test]
    fn best_support_prefers_the_most_capable_class() {
        let etc = coin(CoinId::Etc);
        assert_eq!(etc.best_support_on(&[Cpu]), SupportStatus::HardwareIncompatible);
        assert_eq!(etc.best_support_on(&[Cpu, Gpu]), SupportStatus::SupportedExperimental);
        // Etchash ASICs are viable but driven by their own firmware.
        assert_eq!(etc.support_on(Asic), SupportStatus::NotYetImplemented);
        assert_eq!(etc.best_support_on(&[]), SupportStatus::HardwareIncompatible);
    }

    #[test]
    fn gpu_coins_use_gpu_backends() {
        for id in [CoinId::Rvn, CoinId::Etc, CoinId::Erg] {
            let backends: Vec<_> = coin(id).backends_on(Gpu).collect();
            assert_eq!(backends, vec![Trex, Teamredminer], "{id}");
            assert_eq!(coin(id).backends_on(Cpu).count(), 0);
        }
        assert_eq!(coin(CoinId::Xmr).backends_on(Cpu).collect::<Vec<_>>(), vec![Xmrig]);
    }
}

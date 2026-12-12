//! Block subsidies from each chain's emission schedule (fees excluded).

/// Monero's permanent tail emission: 0.6 XMR per block.
pub const MONERO_TAIL_EMISSION: f64 = 0.6;

fn halving_subsidy(height: u64, initial_coins: u64, interval: u64) -> f64 {
    const UNITS: u64 = 100_000_000;
    let halvings = height / interval;
    if halvings >= 64 {
        return 0.0;
    }
    ((initial_coins * UNITS) >> halvings) as f64 / UNITS as f64
}

/// 50 BTC, halving every 210,000 blocks.
pub fn bitcoin(height: u64) -> f64 {
    halving_subsidy(height, 50, 210_000)
}

/// 50 LTC, halving every 840,000 blocks.
pub fn litecoin(height: u64) -> f64 {
    halving_subsidy(height, 50, 840_000)
}

/// 5,000 RVN, halving every 2,100,000 blocks (about four years).
pub fn ravencoin(height: u64) -> f64 {
    halving_subsidy(height, 5_000, 2_100_000)
}

/// Ethereum Classic, ECIP-1017: 5 ETC in era 1 (blocks 1–5,000,000), then
/// 20% less every 5,000,000 blocks. Uncle rewards and fees are excluded.
pub fn ethereum_classic(height: u64) -> f64 {
    let era = height.saturating_sub(1) / 5_000_000;
    5.0 * 0.8f64.powi(era.min(1000) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitcoin_schedule() {
        assert_eq!(bitcoin(0), 50.0);
        assert_eq!(bitcoin(209_999), 50.0);
        assert_eq!(bitcoin(210_000), 25.0);
        assert_eq!(bitcoin(630_000), 6.25);
        assert_eq!(bitcoin(840_000), 3.125); // April 2024 halving
        assert_eq!(bitcoin(1_050_000), 1.5625);
        assert_eq!(bitcoin(210_000 * 64), 0.0);
    }

    #[test]
    fn litecoin_schedule() {
        assert_eq!(litecoin(0), 50.0);
        assert_eq!(litecoin(840_000), 25.0);
        assert_eq!(litecoin(2_520_000), 6.25); // August 2023 halving
        assert_eq!(litecoin(3_360_000), 3.125);
    }

    #[test]
    fn ravencoin_schedule() {
        assert_eq!(ravencoin(1), 5000.0);
        assert_eq!(ravencoin(2_099_999), 5000.0);
        assert_eq!(ravencoin(2_100_000), 2500.0); // January 2022
        assert_eq!(ravencoin(4_200_000), 1250.0); // January 2026
        assert_eq!(ravencoin(4_448_019), 1250.0);
    }

    #[test]
    fn ethereum_classic_schedule() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(close(ethereum_classic(1), 5.0));
        assert!(close(ethereum_classic(5_000_000), 5.0));
        assert!(close(ethereum_classic(5_000_001), 4.0));
        assert!(close(ethereum_classic(15_000_001), 2.56));
        assert!(close(ethereum_classic(20_000_001), 2.048)); // 2024
        assert!(close(ethereum_classic(25_210_301), 1.6384));
    }
}

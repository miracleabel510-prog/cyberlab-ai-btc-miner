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
}

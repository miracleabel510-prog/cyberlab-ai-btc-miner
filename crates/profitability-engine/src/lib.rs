//! Profitability estimates.
//!
//! ```text
//! coins/day      = (your hashrate / network hashrate) × (86 400 / block time) × block reward
//! gross revenue  = coins/day × price
//! pool fees      = gross revenue × pool fee
//! electricity    = watts × 24 / 1000 × price per kWh
//! net profit     = gross revenue − electricity − pool fees − other costs
//! ```
//!
//! Hashrate alone never establishes profitability. Every estimate needs
//! network hashrate, block reward, block time, price, pool fee, the
//! hardware's measured efficiency and the user's electricity price, and
//! carries how fresh and how trustworthy those inputs are.
//!
//! The engine takes network *hashrate*, not difficulty, because the
//! difficulty-to-hashrate conversion differs per chain. A helper is given
//! for Bitcoin-style difficulty only, where the formula is standard.

use mining_core::{CoinId, UnixSeconds};
use std::fmt;

const SECONDS_PER_DAY: f64 = 86_400.0;

/// Network and market data for one coin at one moment.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MarketSnapshot {
    pub coin: CoinId,
    /// Network hashrate in H/s (Sol/s for Equihash).
    pub network_hashrate: f64,
    /// Coins paid per block to the miner (subsidy plus typical fees).
    pub block_reward: f64,
    /// Observed average block time in seconds.
    pub block_time_secs: f64,
    /// Price of one coin in the user's currency.
    pub price: f64,
    pub fetched_at: UnixSeconds,
    /// Where the data came from, for display and audit.
    pub source: String,
}

/// Where a hashrate figure came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum HashrateSource {
    /// Measured by benchmarking or live mining on this machine.
    Measured,
    /// Typed in by the user or taken from a published figure.
    Estimated,
}

/// The user's hardware on one algorithm.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct HardwareProfile {
    pub hashrate: f64,
    /// Power drawn at the wall while mining, in watts.
    pub power_watts: f64,
    pub hashrate_source: HashrateSource,
}

/// The user's costs.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct CostInputs {
    pub electricity_price_per_kwh: f64,
    /// Pool fee as a fraction, e.g. 0.01 for 1%.
    pub pool_fee_fraction: f64,
    /// Any other daily cost (backend dev fee in currency, cooling, ...).
    pub other_costs_per_day: f64,
}

/// How old market data may be before it loses weight.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct FreshnessPolicy {
    /// Data younger than this is fresh.
    pub fresh_for_secs: u64,
    /// Data older than this is expired and must not drive decisions.
    pub usable_for_secs: u64,
}

impl Default for FreshnessPolicy {
    fn default() -> Self {
        FreshnessPolicy {
            fresh_for_secs: 10 * 60,
            usable_for_secs: 60 * 60,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum Freshness {
    Fresh,
    Stale,
    Expired,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// Result of an estimate. Money values are per day in the user's currency.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ProfitEstimate {
    pub coin: CoinId,
    pub coins_per_day: f64,
    pub gross_revenue_per_day: f64,
    pub pool_fees_per_day: f64,
    pub electricity_kwh_per_day: f64,
    pub electricity_cost_per_day: f64,
    pub other_costs_per_day: f64,
    pub net_profit_per_day: f64,
    pub data_age_secs: u64,
    pub freshness: Freshness,
    pub confidence: Confidence,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProfitError {
    /// A number was NaN, infinite or out of range.
    InvalidInput(&'static str),
    /// Our hashrate exceeds the whole network's: the data is wrong.
    HashrateExceedsNetwork,
    /// The snapshot claims to come from the future (clock skew or bad data).
    SnapshotFromFuture { ahead_secs: u64 },
}

impl fmt::Display for ProfitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfitError::InvalidInput(field) => write!(f, "invalid value for {field}"),
            ProfitError::HashrateExceedsNetwork => {
                f.write_str("your hashrate is larger than the network's; the network data is wrong")
            }
            ProfitError::SnapshotFromFuture { ahead_secs } => {
                write!(f, "market data is timestamped {ahead_secs}s in the future")
            }
        }
    }
}

impl std::error::Error for ProfitError {}

/// Tolerated clock skew between this machine and the data source.
const MAX_FUTURE_SKEW_SECS: u64 = 5 * 60;

fn check(value: f64, field: &'static str, strictly_positive: bool) -> Result<(), ProfitError> {
    let ok = value.is_finite() && if strictly_positive { value > 0.0 } else { value >= 0.0 };
    if ok {
        Ok(())
    } else {
        Err(ProfitError::InvalidInput(field))
    }
}

pub fn freshness(age_secs: u64, policy: &FreshnessPolicy) -> Freshness {
    if age_secs <= policy.fresh_for_secs {
        Freshness::Fresh
    } else if age_secs <= policy.usable_for_secs {
        Freshness::Stale
    } else {
        Freshness::Expired
    }
}

pub fn confidence(freshness: Freshness, source: HashrateSource) -> Confidence {
    match (freshness, source) {
        (Freshness::Fresh, HashrateSource::Measured) => Confidence::High,
        (Freshness::Fresh, HashrateSource::Estimated) | (Freshness::Stale, HashrateSource::Measured) => {
            Confidence::Medium
        }
        _ => Confidence::Low,
    }
}

/// Daily electricity use and cost.
pub fn electricity_per_day(power_watts: f64, price_per_kwh: f64) -> (f64, f64) {
    let kwh = power_watts * 24.0 / 1000.0;
    (kwh, kwh * price_per_kwh)
}

/// Estimate daily profit for one coin.
pub fn estimate(
    snapshot: &MarketSnapshot,
    hardware: &HardwareProfile,
    costs: &CostInputs,
    policy: &FreshnessPolicy,
    now: UnixSeconds,
) -> Result<ProfitEstimate, ProfitError> {
    check(snapshot.network_hashrate, "network hashrate", true)?;
    check(snapshot.block_reward, "block reward", false)?;
    check(snapshot.block_time_secs, "block time", true)?;
    check(snapshot.price, "price", false)?;
    check(hardware.hashrate, "hashrate", false)?;
    check(hardware.power_watts, "power", false)?;
    check(costs.electricity_price_per_kwh, "electricity price", false)?;
    check(costs.other_costs_per_day, "other costs", false)?;
    if !(costs.pool_fee_fraction.is_finite() && (0.0..1.0).contains(&costs.pool_fee_fraction)) {
        return Err(ProfitError::InvalidInput("pool fee"));
    }
    if hardware.hashrate > snapshot.network_hashrate {
        return Err(ProfitError::HashrateExceedsNetwork);
    }
    if snapshot.fetched_at > now + MAX_FUTURE_SKEW_SECS {
        return Err(ProfitError::SnapshotFromFuture {
            ahead_secs: snapshot.fetched_at - now,
        });
    }

    let age = now.saturating_sub(snapshot.fetched_at);
    let fresh = freshness(age, policy);

    let share_of_network = hardware.hashrate / snapshot.network_hashrate;
    let blocks_per_day = SECONDS_PER_DAY / snapshot.block_time_secs;
    let coins_per_day = share_of_network * blocks_per_day * snapshot.block_reward;
    let gross = coins_per_day * snapshot.price;
    let pool_fees = gross * costs.pool_fee_fraction;
    let (kwh, electricity) = electricity_per_day(hardware.power_watts, costs.electricity_price_per_kwh);
    let net = gross - electricity - pool_fees - costs.other_costs_per_day;

    Ok(ProfitEstimate {
        coin: snapshot.coin,
        coins_per_day,
        gross_revenue_per_day: gross,
        pool_fees_per_day: pool_fees,
        electricity_kwh_per_day: kwh,
        electricity_cost_per_day: electricity,
        other_costs_per_day: costs.other_costs_per_day,
        net_profit_per_day: net,
        data_age_secs: age,
        freshness: fresh,
        confidence: confidence(fresh, hardware.hashrate_source),
    })
}

/// Bitcoin-style chains (SHA-256d, and Scrypt chains that use the same
/// difficulty encoding): network hashrate = difficulty × 2³² / block time.
pub fn network_hashrate_from_bitcoin_difficulty(difficulty: f64, block_time_secs: f64) -> f64 {
    difficulty * 4_294_967_296.0 / block_time_secs
}

/// Hashrate at which net profit is zero, given everything else.
/// Returns `None` when the coin earns nothing per hash.
pub fn break_even_hashrate(
    snapshot: &MarketSnapshot,
    power_watts: f64,
    costs: &CostInputs,
) -> Option<f64> {
    let revenue_per_hs_per_day = (1.0 / snapshot.network_hashrate)
        * (SECONDS_PER_DAY / snapshot.block_time_secs)
        * snapshot.block_reward
        * snapshot.price
        * (1.0 - costs.pool_fee_fraction);
    if !(revenue_per_hs_per_day.is_finite() && revenue_per_hs_per_day > 0.0) {
        return None;
    }
    let (_, electricity) = electricity_per_day(power_watts, costs.electricity_price_per_kwh);
    Some((electricity + costs.other_costs_per_day) / revenue_per_hs_per_day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn btc_snapshot(now: UnixSeconds) -> MarketSnapshot {
        MarketSnapshot {
            coin: CoinId::Btc,
            network_hashrate: 800e18,
            block_reward: 3.125,
            block_time_secs: 600.0,
            price: 100_000.0,
            fetched_at: now,
            source: "test".into(),
        }
    }

    fn asic() -> HardwareProfile {
        HardwareProfile {
            hashrate: 200e12,
            power_watts: 3500.0,
            hashrate_source: HashrateSource::Measured,
        }
    }

    fn costs(price_kwh: f64) -> CostInputs {
        CostInputs {
            electricity_price_per_kwh: price_kwh,
            pool_fee_fraction: 0.02,
            other_costs_per_day: 0.0,
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
    }

    #[test]
    fn worked_example() {
        let now = 1_000_000;
        let e = estimate(&btc_snapshot(now), &asic(), &costs(0.10), &FreshnessPolicy::default(), now).unwrap();
        // 200 TH/s / 800 EH/s = 2.5e-7 of the network; 144 blocks × 3.125 BTC.
        assert!(close(e.coins_per_day, 2.5e-7 * 144.0 * 3.125));
        assert!(close(e.gross_revenue_per_day, 11.25));
        assert!(close(e.pool_fees_per_day, 0.225));
        assert!(close(e.electricity_kwh_per_day, 84.0));
        assert!(close(e.electricity_cost_per_day, 8.4));
        assert!(close(e.net_profit_per_day, 11.25 - 0.225 - 8.4));
        assert_eq!(e.freshness, Freshness::Fresh);
        assert_eq!(e.confidence, Confidence::High);
    }

    #[test]
    fn expensive_power_makes_it_negative() {
        let now = 10;
        let e = estimate(&btc_snapshot(now), &asic(), &costs(0.25), &FreshnessPolicy::default(), now).unwrap();
        assert!(e.net_profit_per_day < 0.0);
    }

    #[test]
    fn freshness_and_confidence_decay() {
        let p = FreshnessPolicy { fresh_for_secs: 60, usable_for_secs: 600 };
        assert_eq!(freshness(0, &p), Freshness::Fresh);
        assert_eq!(freshness(60, &p), Freshness::Fresh);
        assert_eq!(freshness(61, &p), Freshness::Stale);
        assert_eq!(freshness(601, &p), Freshness::Expired);
        assert_eq!(confidence(Freshness::Fresh, HashrateSource::Estimated), Confidence::Medium);
        assert_eq!(confidence(Freshness::Stale, HashrateSource::Estimated), Confidence::Low);
        assert_eq!(confidence(Freshness::Expired, HashrateSource::Measured), Confidence::Low);

        let mut snap = btc_snapshot(0);
        snap.fetched_at = 1000;
        let e = estimate(&snap, &asic(), &costs(0.1), &p, 1000 + 700).unwrap();
        assert_eq!(e.freshness, Freshness::Expired);
        assert_eq!(e.data_age_secs, 700);
    }

    #[test]
    fn rejects_bad_inputs() {
        let now = 100;
        let p = FreshnessPolicy::default();
        let mut s = btc_snapshot(now);
        s.network_hashrate = 0.0;
        assert_eq!(estimate(&s, &asic(), &costs(0.1), &p, now), Err(ProfitError::InvalidInput("network hashrate")));

        let mut s = btc_snapshot(now);
        s.price = f64::NAN;
        assert!(estimate(&s, &asic(), &costs(0.1), &p, now).is_err());

        let mut c = costs(0.1);
        c.pool_fee_fraction = 1.0;
        assert_eq!(estimate(&btc_snapshot(now), &asic(), &c, &p, now), Err(ProfitError::InvalidInput("pool fee")));

        let mut s = btc_snapshot(now);
        s.network_hashrate = 1e12;
        assert_eq!(estimate(&s, &asic(), &costs(0.1), &p, now), Err(ProfitError::HashrateExceedsNetwork));

        let s = btc_snapshot(now + 3600);
        assert_eq!(
            estimate(&s, &asic(), &costs(0.1), &p, now),
            Err(ProfitError::SnapshotFromFuture { ahead_secs: 3600 })
        );
    }

    #[test]
    fn small_clock_skew_is_tolerated() {
        let now = 1000;
        let s = btc_snapshot(now + 30);
        let e = estimate(&s, &asic(), &costs(0.1), &FreshnessPolicy::default(), now).unwrap();
        assert_eq!(e.data_age_secs, 0);
    }

    #[test]
    fn difficulty_conversion() {
        assert!(close(network_hashrate_from_bitcoin_difficulty(1.0, 600.0), 4_294_967_296.0 / 600.0));
    }

    #[test]
    fn break_even_is_where_net_is_zero() {
        let now = 0;
        let snap = btc_snapshot(now);
        let c = costs(0.10);
        let h = break_even_hashrate(&snap, 3500.0, &c).unwrap();
        let hw = HardwareProfile { hashrate: h, ..asic() };
        let e = estimate(&snap, &hw, &c, &FreshnessPolicy::default(), now).unwrap();
        assert!(e.net_profit_per_day.abs() < 1e-9);

        let mut free = snap.clone();
        free.price = 0.0;
        assert_eq!(break_even_hashrate(&free, 3500.0, &c), None);
    }
}

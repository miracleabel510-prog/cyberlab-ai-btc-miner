//! Smart Mining: rank eligible coins and decide whether to switch.
//!
//! This module only *decides*. It never starts anything: the controller
//! calls [`decide`] only while a session the user started is running, or
//! when the user presses Start in Smart mode.
//!
//! Switching protection:
//! * a minimum improvement (relative and absolute) before switching;
//! * a minimum time between switches;
//! * candidates whose pool recently failed are skipped (cooldown);
//! * no switch while a share submission is in flight;
//! * a manual override pins a coin;
//! * a maximum daily electricity cost stops mining outright;
//! * optionally, stop when even the best coin loses money.

pub mod plan;

pub use plan::{plan, CoinSetup, Plan, PlanInputs};

use algorithm_registry::SupportStatus;
use mining_core::{CoinId, UnixSeconds};
use profitability_engine::{Freshness, MarketSnapshot, ProfitEstimate};

/// User preferences that shape eligibility.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Preferences {
    pub enabled_coins: Vec<CoinId>,
    pub allow_experimental: bool,
    pub max_electricity_cost_per_day: Option<f64>,
    pub stop_when_unprofitable: bool,
}

/// One coin the engine could mine, with its estimate and status on the
/// user's hardware.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub estimate: ProfitEstimate,
    pub status: SupportStatus,
    pub pool_cooldown_until: Option<UnixSeconds>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "kind", rename_all = "snake_case")
)]
pub enum ExclusionReason {
    NotEnabled,
    NotImplemented,
    HardwareIncompatible,
    ExperimentalNotAllowed,
    DataExpired,
    PoolCoolingDown { until: UnixSeconds },
    ElectricityLimit { cost_per_day: f64, limit_per_day: f64 },
}

impl ExclusionReason {
    /// Reasons a manual override cannot bypass.
    fn is_hard(&self) -> bool {
        matches!(
            self,
            ExclusionReason::NotImplemented
                | ExclusionReason::HardwareIncompatible
                | ExclusionReason::ExperimentalNotAllowed
                | ExclusionReason::ElectricityLimit { .. }
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Exclusion {
    pub coin: CoinId,
    pub reason: ExclusionReason,
}

/// Eligible coins, best first, plus every excluded coin and why.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Ranking {
    pub eligible: Vec<ProfitEstimate>,
    pub excluded: Vec<Exclusion>,
}

impl Ranking {
    fn eligible_estimate(&self, coin: CoinId) -> Option<&ProfitEstimate> {
        self.eligible.iter().find(|e| e.coin == coin)
    }

    fn exclusion(&self, coin: CoinId) -> Option<&ExclusionReason> {
        self.excluded.iter().find(|x| x.coin == coin).map(|x| &x.reason)
    }
}

fn exclusion_for(c: &Candidate, prefs: &Preferences, now: UnixSeconds) -> Option<ExclusionReason> {
    let coin = c.estimate.coin;
    if !prefs.enabled_coins.contains(&coin) {
        return Some(ExclusionReason::NotEnabled);
    }
    match c.status {
        SupportStatus::HardwareIncompatible => return Some(ExclusionReason::HardwareIncompatible),
        SupportStatus::NotYetImplemented => return Some(ExclusionReason::NotImplemented),
        SupportStatus::SupportedExperimental if !prefs.allow_experimental => {
            return Some(ExclusionReason::ExperimentalNotAllowed)
        }
        _ => {}
    }
    if c.estimate.freshness == Freshness::Expired {
        return Some(ExclusionReason::DataExpired);
    }
    if let Some(limit) = prefs.max_electricity_cost_per_day {
        if c.estimate.electricity_cost_per_day > limit {
            return Some(ExclusionReason::ElectricityLimit {
                cost_per_day: c.estimate.electricity_cost_per_day,
                limit_per_day: limit,
            });
        }
    }
    if let Some(until) = c.pool_cooldown_until {
        if until > now {
            return Some(ExclusionReason::PoolCoolingDown { until });
        }
    }
    None
}

/// Split candidates into eligible (sorted by net profit, best first) and
/// excluded.
pub fn rank(candidates: &[Candidate], prefs: &Preferences, now: UnixSeconds) -> Ranking {
    let mut ranking = Ranking::default();
    for c in candidates {
        match exclusion_for(c, prefs, now) {
            Some(reason) => ranking.excluded.push(Exclusion {
                coin: c.estimate.coin,
                reason,
            }),
            None => ranking.eligible.push(c.estimate.clone()),
        }
    }
    ranking.eligible.sort_by(|a, b| {
        b.net_profit_per_day
            .total_cmp(&a.net_profit_per_day)
            .then(a.confidence.cmp(&b.confidence))
            .then(a.coin.cmp(&b.coin))
    });
    ranking
}

/// Thresholds that stop the miner flapping between coins.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SwitchPolicy {
    /// Required gain relative to the current coin's net profit (0.05 = 5%).
    pub min_improvement_fraction: f64,
    /// Required gain in currency per day, whatever the relative gain.
    pub min_improvement_per_day: f64,
    pub min_secs_between_switches: u64,
}

impl Default for SwitchPolicy {
    fn default() -> Self {
        SwitchPolicy {
            min_improvement_fraction: 0.05,
            min_improvement_per_day: 0.0,
            min_secs_between_switches: 30 * 60,
        }
    }
}

/// What the session is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct MiningContext {
    pub current: Option<CoinId>,
    pub last_switch_at: Option<UnixSeconds>,
    pub share_submission_in_flight: bool,
    pub manual_override: Option<CoinId>,
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "kind", rename_all = "snake_case")
)]
pub enum StayReason {
    ManualOverride,
    ManualOverrideNotRunnable { coin: CoinId },
    AlreadyBest,
    NoAlternative,
    CurrentDataUnavailable,
    TooSoon { retry_in_secs: u64 },
    ImprovementTooSmall { gain_per_day: f64, required_per_day: f64 },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "kind", rename_all = "snake_case")
)]
pub enum StopCause {
    NoEligibleCoin,
    Unprofitable { best_net_per_day: f64 },
    ElectricityLimit { cost_per_day: f64, limit_per_day: f64 },
}

#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "action", rename_all = "snake_case")
)]
pub enum Decision {
    Start { coin: CoinId },
    Stay { reason: StayReason },
    Switch { from: CoinId, to: CoinId, gain_per_day: Option<f64> },
    /// A share is being submitted; ask again shortly.
    DeferShareInFlight,
    Stop { cause: StopCause },
}

fn electricity_stop(reason: Option<&ExclusionReason>) -> Option<Decision> {
    if let Some(ExclusionReason::ElectricityLimit {
        cost_per_day,
        limit_per_day,
    }) = reason
    {
        Some(Decision::Stop {
            cause: StopCause::ElectricityLimit {
                cost_per_day: *cost_per_day,
                limit_per_day: *limit_per_day,
            },
        })
    } else {
        None
    }
}

/// Decide what to do next.
pub fn decide(
    ranking: &Ranking,
    ctx: &MiningContext,
    policy: &SwitchPolicy,
    prefs: &Preferences,
    now: UnixSeconds,
) -> Decision {
    let best = ranking.eligible.first();

    let Some(current) = ctx.current else {
        // Starting a session the user asked for.
        if let Some(pinned) = ctx.manual_override {
            return match ranking.exclusion(pinned) {
                Some(r) if r.is_hard() => electricity_stop(Some(r)).unwrap_or(Decision::Stop {
                    cause: StopCause::NoEligibleCoin,
                }),
                _ => Decision::Start { coin: pinned },
            };
        }
        return match best {
            None => Decision::Stop {
                cause: StopCause::NoEligibleCoin,
            },
            Some(b) if prefs.stop_when_unprofitable && b.net_profit_per_day < 0.0 => Decision::Stop {
                cause: StopCause::Unprofitable {
                    best_net_per_day: b.net_profit_per_day,
                },
            },
            Some(b) => Decision::Start { coin: b.coin },
        };
    };

    // Hard limit on what is running now.
    if let Some(stop) = electricity_stop(ranking.exclusion(current)) {
        return stop;
    }

    if let Some(pinned) = ctx.manual_override {
        if pinned == current {
            return Decision::Stay {
                reason: StayReason::ManualOverride,
            };
        }
        if matches!(ranking.exclusion(pinned), Some(r) if r.is_hard()) {
            return Decision::Stay {
                reason: StayReason::ManualOverrideNotRunnable { coin: pinned },
            };
        }
        if ctx.share_submission_in_flight {
            return Decision::DeferShareInFlight;
        }
        return Decision::Switch {
            from: current,
            to: pinned,
            gain_per_day: None,
        };
    }

    let current_estimate = ranking.eligible_estimate(current);

    if prefs.stop_when_unprofitable {
        if let Some(ce) = current_estimate {
            let best_net = best.map(|b| b.net_profit_per_day).unwrap_or(ce.net_profit_per_day);
            if ce.net_profit_per_day < 0.0 && best_net < 0.0 {
                return Decision::Stop {
                    cause: StopCause::Unprofitable {
                        best_net_per_day: best_net,
                    },
                };
            }
        }
    }

    let Some(best) = best else {
        return Decision::Stay {
            reason: StayReason::NoAlternative,
        };
    };
    if best.coin == current {
        return Decision::Stay {
            reason: StayReason::AlreadyBest,
        };
    }

    let current_net = match current_estimate {
        Some(ce) => Some(ce.net_profit_per_day),
        None => match ranking.exclusion(current) {
            // We cannot compare against data we do not trust.
            None | Some(ExclusionReason::DataExpired) => {
                return Decision::Stay {
                    reason: StayReason::CurrentDataUnavailable,
                }
            }
            // Current coin became ineligible (disabled, pool failing, ...).
            Some(_) => None,
        },
    };

    if let Some(last) = ctx.last_switch_at {
        let next_allowed = last.saturating_add(policy.min_secs_between_switches);
        if now < next_allowed {
            return Decision::Stay {
                reason: StayReason::TooSoon {
                    retry_in_secs: next_allowed - now,
                },
            };
        }
    }

    if ctx.share_submission_in_flight {
        return Decision::DeferShareInFlight;
    }

    match current_net {
        Some(current_net) => {
            let gain = best.net_profit_per_day - current_net;
            let required = policy
                .min_improvement_per_day
                .max(current_net.abs() * policy.min_improvement_fraction);
            if gain <= 0.0 || gain < required {
                Decision::Stay {
                    reason: StayReason::ImprovementTooSmall {
                        gain_per_day: gain,
                        required_per_day: required,
                    },
                }
            } else {
                Decision::Switch {
                    from: current,
                    to: best.coin,
                    gain_per_day: Some(gain),
                }
            }
        }
        None => Decision::Switch {
            from: current,
            to: best.coin,
            gain_per_day: None,
        },
    }
}

/// Rejects market data that jumps implausibly between updates, so one bad
/// response from a pool or price feed cannot trigger a switch.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapshotGuard {
    /// Largest accepted relative change in price (0.5 = ±50%).
    pub max_price_change: f64,
    /// Largest accepted relative change in network hashrate.
    pub max_network_change: f64,
}

impl Default for SnapshotGuard {
    fn default() -> Self {
        SnapshotGuard {
            max_price_change: 0.5,
            max_network_change: 0.5,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum SnapshotVerdict {
    Accept,
    Suspicious(String),
}

impl SnapshotGuard {
    pub fn check(&self, previous: Option<&MarketSnapshot>, new: &MarketSnapshot) -> SnapshotVerdict {
        let Some(prev) = previous else {
            return SnapshotVerdict::Accept;
        };
        if prev.coin != new.coin {
            return SnapshotVerdict::Suspicious("snapshot is for a different coin".into());
        }
        if new.fetched_at < prev.fetched_at {
            return SnapshotVerdict::Suspicious("snapshot is older than the data it would replace".into());
        }
        let change = |old: f64, new: f64| if old > 0.0 { (new - old).abs() / old } else { f64::INFINITY };
        let price = change(prev.price, new.price);
        if price > self.max_price_change {
            return SnapshotVerdict::Suspicious(format!("price moved {:.0}% in one update", price * 100.0));
        }
        let net = change(prev.network_hashrate, new.network_hashrate);
        if net > self.max_network_change {
            return SnapshotVerdict::Suspicious(format!(
                "network hashrate moved {:.0}% in one update",
                net * 100.0
            ));
        }
        SnapshotVerdict::Accept
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use profitability_engine::Confidence;

    fn est(coin: CoinId, net: f64) -> ProfitEstimate {
        ProfitEstimate {
            coin,
            coins_per_day: 1.0,
            gross_revenue_per_day: net.max(0.0) + 1.0,
            pool_fees_per_day: 0.0,
            electricity_kwh_per_day: 1.0,
            electricity_cost_per_day: 1.0,
            other_costs_per_day: 0.0,
            net_profit_per_day: net,
            data_age_secs: 0,
            freshness: Freshness::Fresh,
            confidence: Confidence::High,
        }
    }

    fn cand(coin: CoinId, net: f64) -> Candidate {
        Candidate {
            estimate: est(coin, net),
            status: SupportStatus::SupportedTested,
            pool_cooldown_until: None,
        }
    }

    fn prefs() -> Preferences {
        Preferences {
            enabled_coins: CoinId::ALL.to_vec(),
            allow_experimental: false,
            max_electricity_cost_per_day: None,
            stop_when_unprofitable: true,
        }
    }

    fn mining(coin: CoinId) -> MiningContext {
        MiningContext {
            current: Some(coin),
            ..Default::default()
        }
    }

    #[test]
    fn ranks_by_net_profit_and_explains_exclusions() {
        let mut experimental = cand(CoinId::Xmr, 9.0);
        experimental.status = SupportStatus::SupportedExperimental;
        let mut expired = cand(CoinId::Etc, 50.0);
        expired.estimate.freshness = Freshness::Expired;
        let mut cooling = cand(CoinId::Erg, 40.0);
        cooling.pool_cooldown_until = Some(200);
        let mut nyi = cand(CoinId::Zec, 99.0);
        nyi.status = SupportStatus::NotYetImplemented;

        let r = rank(
            &[cand(CoinId::Rvn, 1.0), experimental, expired, cooling, nyi, cand(CoinId::Btc, 3.0)],
            &prefs(),
            100,
        );
        let order: Vec<_> = r.eligible.iter().map(|e| e.coin).collect();
        assert_eq!(order, vec![CoinId::Btc, CoinId::Rvn]);
        assert_eq!(r.exclusion(CoinId::Xmr), Some(&ExclusionReason::ExperimentalNotAllowed));
        assert_eq!(r.exclusion(CoinId::Etc), Some(&ExclusionReason::DataExpired));
        assert_eq!(r.exclusion(CoinId::Erg), Some(&ExclusionReason::PoolCoolingDown { until: 200 }));
        assert_eq!(r.exclusion(CoinId::Zec), Some(&ExclusionReason::NotImplemented));

        // Cooldown expires.
        let mut cooling = cand(CoinId::Erg, 40.0);
        cooling.pool_cooldown_until = Some(200);
        assert_eq!(rank(&[cooling], &prefs(), 200).eligible.len(), 1);
    }

    #[test]
    fn starts_on_the_best_coin() {
        let r = rank(&[cand(CoinId::Rvn, 1.0), cand(CoinId::Erg, 2.0)], &prefs(), 0);
        let d = decide(&r, &MiningContext::default(), &SwitchPolicy::default(), &prefs(), 0);
        assert_eq!(d, Decision::Start { coin: CoinId::Erg });
    }

    #[test]
    fn refuses_to_start_at_a_loss() {
        let r = rank(&[cand(CoinId::Rvn, -1.0)], &prefs(), 0);
        let d = decide(&r, &MiningContext::default(), &SwitchPolicy::default(), &prefs(), 0);
        assert_eq!(d, Decision::Stop { cause: StopCause::Unprofitable { best_net_per_day: -1.0 } });

        let mut p = prefs();
        p.stop_when_unprofitable = false;
        let d = decide(&r, &MiningContext::default(), &SwitchPolicy::default(), &p, 0);
        assert_eq!(d, Decision::Start { coin: CoinId::Rvn });

        let empty = Ranking::default();
        let d = decide(&empty, &MiningContext::default(), &SwitchPolicy::default(), &prefs(), 0);
        assert_eq!(d, Decision::Stop { cause: StopCause::NoEligibleCoin });
    }

    #[test]
    fn small_improvements_do_not_switch() {
        let p = SwitchPolicy::default(); // 5%
        let r = rank(&[cand(CoinId::Rvn, 10.0), cand(CoinId::Erg, 10.4)], &prefs(), 0);
        let d = decide(&r, &mining(CoinId::Rvn), &p, &prefs(), 0);
        assert!(matches!(d, Decision::Stay { reason: StayReason::ImprovementTooSmall { .. } }));

        let r = rank(&[cand(CoinId::Rvn, 10.0), cand(CoinId::Erg, 10.6)], &prefs(), 0);
        let d = decide(&r, &mining(CoinId::Rvn), &p, &prefs(), 0);
        assert!(matches!(d, Decision::Switch { from: CoinId::Rvn, to: CoinId::Erg, .. }));
    }

    #[test]
    fn absolute_threshold_applies() {
        let p = SwitchPolicy { min_improvement_per_day: 1.0, ..SwitchPolicy::default() };
        let r = rank(&[cand(CoinId::Rvn, 10.0), cand(CoinId::Erg, 10.9)], &prefs(), 0);
        assert!(matches!(
            decide(&r, &mining(CoinId::Rvn), &p, &prefs(), 0),
            Decision::Stay { reason: StayReason::ImprovementTooSmall { .. } }
        ));
    }

    #[test]
    fn respects_minimum_time_between_switches() {
        let r = rank(&[cand(CoinId::Rvn, 1.0), cand(CoinId::Erg, 5.0)], &prefs(), 0);
        let ctx = MiningContext { last_switch_at: Some(1000), ..mining(CoinId::Rvn) };
        let d = decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 1000 + 60);
        assert_eq!(d, Decision::Stay { reason: StayReason::TooSoon { retry_in_secs: 1740 } });
        let d = decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 1000 + 1800);
        assert!(matches!(d, Decision::Switch { .. }));
    }

    #[test]
    fn never_switches_mid_share() {
        let r = rank(&[cand(CoinId::Rvn, 1.0), cand(CoinId::Erg, 5.0)], &prefs(), 0);
        let ctx = MiningContext { share_submission_in_flight: true, ..mining(CoinId::Rvn) };
        assert_eq!(decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 0), Decision::DeferShareInFlight);
    }

    #[test]
    fn manual_override_pins_the_coin() {
        let r = rank(&[cand(CoinId::Rvn, 1.0), cand(CoinId::Erg, 50.0)], &prefs(), 0);
        let ctx = MiningContext { manual_override: Some(CoinId::Rvn), ..mining(CoinId::Rvn) };
        assert_eq!(
            decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 0),
            Decision::Stay { reason: StayReason::ManualOverride }
        );

        let ctx = MiningContext { manual_override: Some(CoinId::Rvn), ..mining(CoinId::Erg) };
        assert_eq!(
            decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 0),
            Decision::Switch { from: CoinId::Erg, to: CoinId::Rvn, gain_per_day: None }
        );
    }

    #[test]
    fn manual_override_cannot_bypass_hard_limits() {
        let mut nyi = cand(CoinId::Zec, 5.0);
        nyi.status = SupportStatus::NotYetImplemented;
        let r = rank(&[cand(CoinId::Rvn, 1.0), nyi], &prefs(), 0);
        let ctx = MiningContext { manual_override: Some(CoinId::Zec), ..mining(CoinId::Rvn) };
        assert_eq!(
            decide(&r, &ctx, &SwitchPolicy::default(), &prefs(), 0),
            Decision::Stay { reason: StayReason::ManualOverrideNotRunnable { coin: CoinId::Zec } }
        );
        let start = MiningContext { manual_override: Some(CoinId::Zec), ..Default::default() };
        assert_eq!(
            decide(&r, &start, &SwitchPolicy::default(), &prefs(), 0),
            Decision::Stop { cause: StopCause::NoEligibleCoin }
        );
    }

    #[test]
    fn electricity_limit_stops_mining() {
        let mut p = prefs();
        p.max_electricity_cost_per_day = Some(0.5);
        let r = rank(&[cand(CoinId::Rvn, 3.0)], &p, 0);
        let d = decide(&r, &mining(CoinId::Rvn), &SwitchPolicy::default(), &p, 0);
        assert_eq!(
            d,
            Decision::Stop { cause: StopCause::ElectricityLimit { cost_per_day: 1.0, limit_per_day: 0.5 } }
        );
    }

    #[test]
    fn stops_when_everything_loses_money() {
        let r = rank(&[cand(CoinId::Rvn, -2.0), cand(CoinId::Erg, -1.0)], &prefs(), 0);
        let d = decide(&r, &mining(CoinId::Rvn), &SwitchPolicy::default(), &prefs(), 0);
        assert_eq!(d, Decision::Stop { cause: StopCause::Unprofitable { best_net_per_day: -1.0 } });
    }

    #[test]
    fn switches_away_from_a_disabled_coin_but_not_from_expired_data() {
        let mut p = prefs();
        p.enabled_coins = vec![CoinId::Erg];
        let r = rank(&[cand(CoinId::Rvn, 9.0), cand(CoinId::Erg, 1.0)], &p, 0);
        assert_eq!(
            decide(&r, &mining(CoinId::Rvn), &SwitchPolicy::default(), &p, 0),
            Decision::Switch { from: CoinId::Rvn, to: CoinId::Erg, gain_per_day: None }
        );

        let mut expired = cand(CoinId::Rvn, 9.0);
        expired.estimate.freshness = Freshness::Expired;
        let r = rank(&[expired, cand(CoinId::Erg, 1.0)], &prefs(), 0);
        assert_eq!(
            decide(&r, &mining(CoinId::Rvn), &SwitchPolicy::default(), &prefs(), 0),
            Decision::Stay { reason: StayReason::CurrentDataUnavailable }
        );
    }

    #[test]
    fn negative_current_profit_uses_absolute_threshold() {
        // Current loses 1/day, best earns 0.01/day: gain 1.01 >= 5% of |−1|.
        let mut p = prefs();
        p.stop_when_unprofitable = false;
        let r = rank(&[cand(CoinId::Rvn, -1.0), cand(CoinId::Erg, 0.01)], &p, 0);
        assert!(matches!(
            decide(&r, &mining(CoinId::Rvn), &SwitchPolicy::default(), &p, 0),
            Decision::Switch { to: CoinId::Erg, .. }
        ));
    }

    fn snap(price: f64, net: f64, at: UnixSeconds) -> MarketSnapshot {
        MarketSnapshot {
            coin: CoinId::Xmr,
            network_hashrate: net,
            block_reward: 0.6,
            block_time_secs: 120.0,
            price,
            fetched_at: at,
            source: "test".into(),
        }
    }

    #[test]
    fn snapshot_guard_flags_implausible_jumps() {
        let g = SnapshotGuard::default();
        let prev = snap(100.0, 5e9, 10);
        assert_eq!(g.check(None, &prev), SnapshotVerdict::Accept);
        assert_eq!(g.check(Some(&prev), &snap(120.0, 5.5e9, 20)), SnapshotVerdict::Accept);
        assert!(matches!(g.check(Some(&prev), &snap(300.0, 5e9, 20)), SnapshotVerdict::Suspicious(_)));
        assert!(matches!(g.check(Some(&prev), &snap(100.0, 1e9, 20)), SnapshotVerdict::Suspicious(_)));
        assert!(matches!(g.check(Some(&prev), &snap(100.0, 5e9, 5)), SnapshotVerdict::Suspicious(_)));
        let mut other = snap(100.0, 5e9, 20);
        other.coin = CoinId::Rvn;
        assert!(matches!(g.check(Some(&prev), &other), SnapshotVerdict::Suspicious(_)));
    }
}

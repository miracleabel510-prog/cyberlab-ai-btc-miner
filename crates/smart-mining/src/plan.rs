//! From live market data and the user's own figures to a decision.
//!
//! [`plan`] builds one [`Candidate`] per coin the user enabled for a Smart
//! session, ranks them and calls [`decide`]. A coin without market data
//! (or whose estimate fails validation) is reported in `missing`, never
//! guessed: `decide` then refuses to switch away from a coin it cannot
//! compare.

use crate::{decide, rank, Candidate, Decision, MiningContext, Preferences, Ranking, SwitchPolicy};
use algorithm_registry::SupportStatus;
use mining_core::{CoinId, UnixSeconds};
use profitability_engine::{
    estimate, CostInputs, FreshnessPolicy, HardwareProfile, HashrateSource, MarketSnapshot,
};

/// What the user's machine does on one coin.
#[derive(Debug, Clone, PartialEq)]
pub struct CoinSetup {
    pub coin: CoinId,
    /// H/s on this machine.
    pub hashrate: f64,
    pub hashrate_source: HashrateSource,
    /// Wall power while mining this coin.
    pub power_watts: f64,
    /// Pool fee, as a fraction.
    pub pool_fee_fraction: f64,
    /// The backend's developer fee, as a fraction of mining time.
    pub backend_fee_fraction: f64,
    pub pool_cooldown_until: Option<UnixSeconds>,
    pub status: SupportStatus,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub ranking: Ranking,
    pub decision: Decision,
    /// Coins that could not be estimated, with the reason.
    pub missing: Vec<(CoinId, String)>,
}

pub struct PlanInputs<'a> {
    pub setups: &'a [CoinSetup],
    pub snapshots: &'a [MarketSnapshot],
    pub electricity_price_per_kwh: f64,
    pub prefs: &'a Preferences,
    pub ctx: &'a MiningContext,
    pub policy: &'a SwitchPolicy,
    pub now: UnixSeconds,
}

pub fn plan(inputs: &PlanInputs<'_>) -> Plan {
    let mut candidates = Vec::new();
    let mut missing = Vec::new();
    for setup in inputs.setups {
        let Some(snapshot) = inputs.snapshots.iter().find(|s| s.coin == setup.coin) else {
            missing.push((setup.coin, "no live market data".to_string()));
            continue;
        };
        let effective = setup.hashrate * (1.0 - setup.backend_fee_fraction.clamp(0.0, 0.5));
        let hw = HardwareProfile {
            hashrate: effective,
            power_watts: setup.power_watts,
            hashrate_source: setup.hashrate_source,
        };
        let costs = CostInputs {
            electricity_price_per_kwh: inputs.electricity_price_per_kwh,
            pool_fee_fraction: setup.pool_fee_fraction,
            other_costs_per_day: 0.0,
        };
        match estimate(snapshot, &hw, &costs, &FreshnessPolicy::default(), inputs.now) {
            Ok(est) => candidates.push(Candidate {
                estimate: est,
                status: setup.status,
                pool_cooldown_until: setup.pool_cooldown_until,
            }),
            Err(e) => missing.push((setup.coin, e.to_string())),
        }
    }
    let ranking = rank(&candidates, inputs.prefs, inputs.now);
    let decision = decide(&ranking, inputs.ctx, inputs.policy, inputs.prefs, inputs.now);
    Plan {
        ranking,
        decision,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StayReason, StopCause};

    const NOW: UnixSeconds = 1_000_000;

    fn snap(coin: CoinId, network_hashrate: f64, block_reward: f64, block_time: f64, price: f64) -> MarketSnapshot {
        MarketSnapshot {
            coin,
            network_hashrate,
            block_reward,
            block_time_secs: block_time,
            price,
            fetched_at: NOW - 60,
            source: "test".into(),
        }
    }

    fn setup(coin: CoinId, hashrate: f64) -> CoinSetup {
        CoinSetup {
            coin,
            hashrate,
            hashrate_source: HashrateSource::Measured,
            power_watts: 120.0,
            pool_fee_fraction: 0.01,
            backend_fee_fraction: 0.01,
            pool_cooldown_until: None,
            status: SupportStatus::SupportedExperimental,
        }
    }

    fn prefs(coins: &[CoinId]) -> Preferences {
        Preferences {
            enabled_coins: coins.to_vec(),
            allow_experimental: true,
            max_electricity_cost_per_day: None,
            stop_when_unprofitable: true,
        }
    }

    /// A GPU that earns 1.00 a day gross on RVN and 1.50 on ETC, with
    /// electricity at 0.10/kWh × 2.88 kWh = 0.288 a day.
    fn market() -> Vec<MarketSnapshot> {
        // coins/day = h/N × 86400/T × R; revenue = that × price.
        // RVN: 30 MH/s of 5 TH/s, 60 s blocks, 1250 RVN → 10.8 RVN/day.
        let rvn = snap(CoinId::Rvn, 5e12, 1250.0, 60.0, 1.0 / 10.8);
        // ETC: 60 MH/s of 150 TH/s, 13 s blocks, 1.6384 ETC.
        let etc_coins = 60e6 / 150e12 * 86400.0 / 13.0 * 1.6384;
        let etc = snap(CoinId::Etc, 150e12, 1.6384, 13.0, 1.5 / etc_coins);
        vec![rvn, etc]
    }

    fn run(ctx: MiningContext, setups: &[CoinSetup], snapshots: &[MarketSnapshot], price: f64) -> Plan {
        let p = prefs(&[CoinId::Rvn, CoinId::Etc, CoinId::Erg]);
        plan(&PlanInputs {
            setups,
            snapshots,
            electricity_price_per_kwh: price,
            prefs: &p,
            ctx: &ctx,
            policy: &SwitchPolicy::default(),
            now: NOW,
        })
    }

    #[test]
    fn starts_on_the_best_coin() {
        let setups = [setup(CoinId::Rvn, 30e6), setup(CoinId::Etc, 60e6), setup(CoinId::Erg, 100e6)];
        let p = run(MiningContext::default(), &setups, &market(), 0.10);
        assert_eq!(p.decision, Decision::Start { coin: CoinId::Etc });
        assert_eq!(p.missing, vec![(CoinId::Erg, "no live market data".to_string())]);
        let etc = &p.ranking.eligible[0];
        // Gross 1.50, less 1% backend fee, less 1% pool fee, less 0.288 power.
        assert!((etc.gross_revenue_per_day - 1.485).abs() < 1e-6, "{}", etc.gross_revenue_per_day);
        assert!((etc.net_profit_per_day - (1.485 * 0.99 - 0.288)).abs() < 1e-6);
    }

    #[test]
    fn switches_when_clearly_better() {
        let setups = [setup(CoinId::Rvn, 30e6), setup(CoinId::Etc, 60e6)];
        let ctx = MiningContext {
            current: Some(CoinId::Rvn),
            last_switch_at: Some(NOW - 3600),
            ..MiningContext::default()
        };
        let p = run(ctx, &setups, &market(), 0.10);
        // Net: ETC 1.50 × 0.99 × 0.99 − 0.288; RVN 1.00 × 0.99 × 0.99 − 0.288.
        let want = 0.5 * 0.99 * 0.99;
        assert!(
            matches!(p.decision, Decision::Switch { from: CoinId::Rvn, to: CoinId::Etc, gain_per_day: Some(g) } if (g - want).abs() < 1e-9),
            "{:?}",
            p.decision
        );
    }

    #[test]
    fn respects_the_minimum_time_between_switches() {
        let setups = [setup(CoinId::Rvn, 30e6), setup(CoinId::Etc, 60e6)];
        let ctx = MiningContext {
            current: Some(CoinId::Rvn),
            last_switch_at: Some(NOW - 60),
            ..MiningContext::default()
        };
        let p = run(ctx, &setups, &market(), 0.10);
        assert!(matches!(p.decision, Decision::Stay { reason: StayReason::TooSoon { .. } }));
    }

    #[test]
    fn stays_when_current_coin_has_no_data() {
        let setups = [setup(CoinId::Erg, 100e6), setup(CoinId::Etc, 60e6)];
        let ctx = MiningContext {
            current: Some(CoinId::Erg),
            ..MiningContext::default()
        };
        let p = run(ctx, &setups, &market(), 0.10);
        assert_eq!(p.decision, Decision::Stay { reason: StayReason::CurrentDataUnavailable });
    }

    #[test]
    fn stops_when_everything_loses_money() {
        let setups = [setup(CoinId::Rvn, 30e6), setup(CoinId::Etc, 60e6)];
        // 1.00 per kWh: 2.88 a day of electricity beats both coins.
        let p = run(MiningContext::default(), &setups, &market(), 1.0);
        assert!(matches!(p.decision, Decision::Stop { cause: StopCause::Unprofitable { .. } }));
    }

    #[test]
    fn bad_figures_are_reported_not_guessed() {
        let setups = [setup(CoinId::Rvn, f64::NAN), setup(CoinId::Etc, 60e6)];
        let p = run(MiningContext::default(), &setups, &market(), 0.10);
        assert_eq!(p.decision, Decision::Start { coin: CoinId::Etc });
        assert_eq!(p.missing.len(), 1);
        assert_eq!(p.missing[0].0, CoinId::Rvn);
    }
}

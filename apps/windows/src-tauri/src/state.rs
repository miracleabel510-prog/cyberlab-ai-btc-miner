//! Shared application state.
//!
//! Lock order, always: controller → db → hardware → asic_sampled.
//! `market` and `update` are only ever locked on their own, briefly.

use crate::controller::{Controller, GuardAction};
use crate::logging::Logger;
use hardware_manager::DetectionReport;
use market_data::MarketReport;
use mining_core::{now_unix, CoinId, UnixSeconds};
use rusqlite::Connection;
use security_manager::{Actor, AuditAction, AuditEvent};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

pub struct AppState {
    pub db: Mutex<Connection>,
    pub controller: Mutex<Controller>,
    pub hardware: Mutex<Option<DetectionReport>>,
    /// When each ASIC was last sampled into the database.
    pub asic_sampled: Mutex<HashMap<i64, u64>>,
    /// Latest live market data, and when a fetch was last attempted.
    pub market: Mutex<(Option<MarketReport>, UnixSeconds)>,
    /// Result of the last update check, if any.
    pub update: Mutex<Option<crate::updates::UpdateInfo>>,
    pub log: Logger,
    shut_down: AtomicBool,
}

/// Lock, recovering from poisoning so shutdown still works after a panic.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(conn: Connection, log: Logger, notice: Option<String>) -> Self {
        AppState {
            db: Mutex::new(conn),
            controller: Mutex::new(Controller::new(notice)),
            hardware: Mutex::new(None),
            asic_sampled: Mutex::new(HashMap::new()),
            market: Mutex::new((None, 0)),
            update: Mutex::new(None),
            log,
            shut_down: AtomicBool::new(false),
        }
    }

    /// Cached hardware report, detecting on first use.
    pub fn hardware_report(&self) -> DetectionReport {
        let mut guard = lock(&self.hardware);
        if guard.is_none() {
            *guard = Some(hardware_manager::detect());
        }
        guard.clone().unwrap_or_default()
    }

    pub fn is_shut_down(&self) -> bool {
        self.shut_down.load(Ordering::SeqCst)
    }

    /// Fetch live market data for every coin, keeping the previous value
    /// for any coin whose new figures jump implausibly.
    pub fn refresh_market(&self, currency: &str) -> MarketReport {
        let now = now_unix();
        lock(&self.market).1 = now;
        let fetcher = crate::market_http::HttpFetcher::new();
        let mut report = market_data::fetch_market(&fetcher, &CoinId::ALL, currency, now);
        let mut cache = lock(&self.market);
        if let Some(previous) = cache.0.as_ref().filter(|p| p.currency == report.currency) {
            let guard = smart_mining::SnapshotGuard::default();
            let mut kept = Vec::new();
            for snap in report.snapshots.iter_mut() {
                if let smart_mining::SnapshotVerdict::Suspicious(why) = guard.check(previous.snapshot(snap.coin), snap) {
                    if let Some(old) = previous.snapshot(snap.coin) {
                        kept.push((snap.coin, why));
                        *snap = old.clone();
                    }
                }
            }
            for (coin, why) in kept {
                report.errors.push(market_data::CoinError {
                    coin,
                    message: format!("new data looked wrong ({why}); kept the previous figures"),
                });
            }
        }
        cache.0 = Some(report.clone());
        report
    }

    /// Background work every few seconds: watch the miner, record stats,
    /// apply resource and thermal guards, the unprofitable auto-stop if
    /// enabled, and Smart Mining's re-evaluation for a Smart session.
    pub fn tick(&self) {
        if self.is_shut_down() {
            return;
        }
        let readings = hardware_manager::read_system();

        // Live data for auto-stop: fetched with no lock held.
        let (auto_stop, currency) = {
            let conn = lock(&self.db);
            let s = crate::db::load_settings(&conn).unwrap_or_default();
            (s.auto_stop_unprofitable, s.currency)
        };
        let watching = {
            let c = lock(&self.controller);
            c.current_coin().is_some() && (auto_stop || c.is_smart())
        };
        if watching {
            let (stale, last_try) = {
                let m = lock(&self.market);
                let age = m.0.as_ref().map_or(u64::MAX, |r| now_unix().saturating_sub(r.fetched_at));
                (age > 15 * 60, m.1)
            };
            if stale && now_unix().saturating_sub(last_try) > 5 * 60 {
                let report = self.refresh_market(&currency);
                self.log.info(&format!(
                    "live market data: {} coin(s), {} problem(s)",
                    report.snapshots.len(),
                    report.errors.len()
                ));
            }
        }
        let market = lock(&self.market).0.clone();

        let mut controller = lock(&self.controller);
        if self.is_shut_down() {
            return;
        }
        let conn = lock(&self.db);
        let settings = crate::db::load_settings(&conn).unwrap_or_default();
        controller.poll(&conn, &settings);
        match controller.apply_guards(&conn, &settings, &readings) {
            GuardAction::Paused(reason) => self.log.info(&format!("paused automatically: {reason}")),
            GuardAction::ResumeWanted => {
                let hardware = self.hardware_report();
                match controller.resume(&conn, &settings, &hardware, &readings) {
                    Ok(_) => self.log.info("resumed automatically"),
                    Err(e) => self.log.warn(&format!("automatic resume failed: {e}")),
                }
            }
            GuardAction::None => {}
        }
        if let Some(report) = market {
            if controller.current_coin().is_some() {
                let hardware = self.hardware_report();
                controller.apply_market(&conn, &settings, &report, &hardware, &readings);
            }
        }
    }

    /// Stop any mining and record the shutdown. Safe to call repeatedly.
    pub fn shutdown(&self, why: &str) {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut controller = lock(&self.controller);
        let conn = lock(&self.db);
        controller.shutdown(&conn);
        let _ = crate::db::audit(
            &conn,
            &AuditEvent::new(mining_core::now_unix(), Actor::System, AuditAction::AppClosing, why),
        );
        self.log.info(&format!("shutdown: {why}"));
    }
}

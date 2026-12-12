//! Mining controller: ties the session state machine to the worker
//! process, the database and the audit log.
//!
//! Every path that can leave a worker running goes through `stop`, and
//! `shutdown` (called when the window closes and when the app exits) uses
//! the same procedure.

use crate::db;
use crate::settings::Settings;
use crate::xmrig_api::{self, LiveStats};
use algorithm_registry::SupportStatus;
use hardware_manager::{DetectionReport, SystemReadings};
use market_data::MarketReport;
use mining_core::{now_unix, BackendKind, CoinId, UnixSeconds};
use mining_orchestrator::xmrig::XmrigConfig;
use mining_orchestrator::{ManagedWorker, StopOutcome, WorkerSpec};
use performance_monitor::guards;
use performance_monitor::{LimitTracker, LimitVerdict, ResourceLimits, Sample};
use profitability_engine::{estimate, CostInputs, FreshnessPolicy, HardwareProfile, HashrateSource};
use pool_manager::{CooldownPolicy, PoolEndpoint, Transport, ValidationOptions};
use rusqlite::Connection;
use security_manager::{Actor, AuditAction, AuditEvent};
use serde::{Deserialize, Serialize};
use session_manager::{PauseReason, Session, SessionEvent, SessionState, StartChecks, StartRequest, StopReason};
use smart_mining::{decide, rank, Candidate, Decision, MiningContext, Preferences, StopCause, SwitchPolicy};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const RECORD_EVERY_SECS: u64 = 30;
/// A worker that dies sooner than this most likely could not reach or
/// authenticate with its pool, so the pool is put on cooldown.
const EARLY_EXIT: Duration = Duration::from_secs(90);
/// Market data older than this is not used to stop a session.
const MARKET_MAX_AGE_SECS: u64 = 30 * 60;

/// What the resource guards want, for the caller to carry out.
pub enum GuardAction {
    None,
    Paused(String),
    /// Conditions allow a guard-paused session to continue.
    ResumeWanted,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub struct StartInput {
    pub coin: CoinId,
    pub pool_id: i64,
    pub wallet_id: i64,
}

#[derive(Debug, Clone, Copy)]
struct RunTarget {
    coin: CoinId,
    pool_id: i64,
    wallet_id: i64,
}

struct Launched {
    worker: ManagedWorker,
    api_port: u16,
    api_token: String,
    pool_url: String,
    backend_sha256: String,
}

struct ActiveRun {
    session_id: i64,
    target: RunTarget,
    worker: ManagedWorker,
    api_port: u16,
    api_token: String,
    last_recorded_at: UnixSeconds,
    pool_confirmed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    pub state: SessionState,
    pub label: &'static str,
    pub session_id: Option<i64>,
    pub worker_pid: Option<u32>,
    pub worker_uptime_secs: Option<u64>,
    pub live: Option<LiveStats>,
    pub notice: Option<String>,
}

pub struct Controller {
    session: Session,
    run: Option<ActiveRun>,
    paused: Option<(i64, RunTarget)>,
    live: Option<LiveStats>,
    limits: LimitTracker,
    notice: Option<String>,
}

fn audit(conn: &Connection, actor: Actor, action: AuditAction, detail: impl Into<String>) {
    let _ = db::audit(conn, &AuditEvent::new(now_unix(), actor, action, detail));
}

fn free_local_port() -> Result<u16, String> {
    std::net::TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|addr| addr.port())
        .map_err(|e| format!("no free local port for miner statistics: {e}"))
}

impl Controller {
    pub fn new(notice: Option<String>) -> Self {
        Controller {
            session: Session::new(),
            run: None,
            paused: None,
            live: None,
            limits: LimitTracker::default(),
            notice,
        }
    }

    pub fn status(&self) -> StatusView {
        StatusView {
            state: self.session.state().clone(),
            label: self.session.state().label(),
            session_id: self
                .run
                .as_ref()
                .map(|r| r.session_id)
                .or(self.paused.map(|(id, _)| id)),
            worker_pid: self.run.as_ref().map(|r| r.worker.pid()),
            worker_uptime_secs: self.run.as_ref().map(|r| r.worker.uptime().as_secs()),
            live: self.live.clone(),
            notice: self.notice.clone(),
        }
    }

    pub fn current_coin(&self) -> Option<CoinId> {
        match self.session.state() {
            SessionState::Mining { coin, .. } => Some(*coin),
            _ => None,
        }
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// Start a session. Only ever called from the Start button's command.
    pub fn start(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        input: StartInput,
    ) -> Result<StatusView, String> {
        let now = now_unix();
        self.session
            .apply(SessionEvent::Start(StartRequest::by_user(input.coin)), now)
            .map_err(|e| e.to_string())?;
        self.notice = None;
        audit(
            conn,
            Actor::User,
            AuditAction::SessionStartRequested,
            format!("{} pool #{} payout #{}", input.coin, input.pool_id, input.wallet_id),
        );

        let target = RunTarget {
            coin: input.coin,
            pool_id: input.pool_id,
            wallet_id: input.wallet_id,
        };
        let launched = match self.launch(conn, settings, hardware, readings, target) {
            Ok(launched) => launched,
            Err(problem) => return self.reject(conn, problem),
        };

        let pid = launched.worker.pid();
        let inserted = db::insert_session(
            conn,
            target.coin,
            "manual",
            target.pool_id,
            target.wallet_id,
            &launched.pool_url,
            "xmrig",
            &launched.backend_sha256,
            pid,
            now,
        );
        match inserted {
            Ok(session_id) => {
                self.install(session_id, target, launched, now);
                let _ = self.session.apply(SessionEvent::ValidationPassed { now }, now);
                audit(
                    conn,
                    Actor::User,
                    AuditAction::SessionStarted,
                    format!("session #{session_id} {} worker PID {pid}", target.coin),
                );
                Ok(self.status())
            }
            Err(e) => {
                let outcome = launched.worker.stop(STOP_TIMEOUT);
                self.reject(conn, format!("could not record the session ({e}); {outcome}"))
            }
        }
    }

    fn reject(&mut self, conn: &Connection, problem: String) -> Result<StatusView, String> {
        let _ = self
            .session
            .apply(SessionEvent::ValidationFailed(problem.clone()), now_unix());
        audit(conn, Actor::System, AuditAction::SessionStartRejected, problem.clone());
        Err(problem)
    }

    fn install(&mut self, session_id: i64, target: RunTarget, launched: Launched, now: UnixSeconds) {
        self.run = Some(ActiveRun {
            session_id,
            target,
            worker: launched.worker,
            api_port: launched.api_port,
            api_token: launched.api_token,
            last_recorded_at: now,
            pool_confirmed: false,
        });
        self.paused = None;
        self.live = None;
        self.limits = LimitTracker::default();
    }

    /// Run every pre-start check, then spawn the worker.
    fn launch(
        &self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        target: RunTarget,
    ) -> Result<Launched, String> {
        let now = now_unix();
        let mut checks = StartChecks::new();
        let coin = target.coin;
        let profile = algorithm_registry::coin(coin);

        // Hardware and integration status.
        let status = profile.best_support_on(&hardware.compute_classes());
        if !status.is_runnable(settings.allow_experimental) {
            checks.fail(match status {
                SupportStatus::SupportedExperimental => format!(
                    "{coin} support is experimental: turn on experimental integrations in Settings to use it"
                ),
                other => format!("{coin} cannot be mined on this computer: {}", other.label().to_lowercase()),
            });
        }
        if profile.backend != Some(BackendKind::Xmrig) {
            checks.fail(format!("no mining backend is integrated for {coin} yet"));
        }

        // Pool.
        let pool = db::get_pool(conn, target.pool_id).map_err(|e| e.to_string())?;
        let endpoint = match &pool {
            None => {
                checks.fail("the selected pool no longer exists");
                None
            }
            Some(p) => {
                checks.require(p.coin == coin, format!("pool '{}' is for {}, not {coin}", p.label, p.coin));
                if let Err(e) = pool_manager::validate_worker_name(&p.worker_name) {
                    checks.fail(e);
                }
                if p.cooldown_until.is_some_and(|until| until > now as i64) {
                    checks.fail(format!("pool '{}' failed recently; try again after its cooldown", p.label));
                }
                let opts = ValidationOptions {
                    allow_private_hosts: p.allow_private_host,
                };
                match PoolEndpoint::parse(&p.url, &opts) {
                    Ok(endpoint) => Some(endpoint),
                    Err(e) => {
                        checks.fail(format!("pool '{}': {e}", p.label));
                        None
                    }
                }
            }
        };

        // Payout address.
        let wallet = db::get_wallet(conn, target.wallet_id).map_err(|e| e.to_string())?;
        match &wallet {
            None => {
                checks.fail("the selected payout address no longer exists");
            }
            Some(w) => {
                checks.require(
                    w.coin == coin,
                    format!("payout address '{}' is for {}, not {coin}", w.label, w.coin),
                );
                if let Err(e) = wallet_manager::validate_payout_address(coin, &w.address) {
                    checks.fail(format!("payout address '{}': {e}", w.label));
                }
            }
        }

        // Backend binary: trusted, and unchanged since it was trusted.
        let backend = match settings.xmrig_path.as_deref() {
            None => {
                checks.fail("choose and trust an XMRig executable in Settings");
                None
            }
            Some(path) => match db::find_trusted_backend(conn, "xmrig", path).map_err(|e| e.to_string())? {
                None => {
                    checks.fail("the XMRig executable in Settings has not been trusted yet");
                    None
                }
                Some(record) => match mining_orchestrator::verify_file(Path::new(path), &record.sha256) {
                    Ok(()) => Some(record),
                    Err(e) => {
                        audit(conn, Actor::System, AuditAction::BackendRejected, e.to_string());
                        checks.fail(e.to_string());
                        None
                    }
                },
            },
        };

        // Limits.
        if let Some(max) = settings.max_electricity_cost_per_day {
            let cost = settings.electricity_cost_per_day(settings.cpu_power_watts);
            checks.require(
                cost <= max,
                format!(
                    "estimated electricity cost {cost:.2} {}/day is above your {max:.2} limit",
                    settings.currency
                ),
            );
        }

        // Resources: free memory for the backend, and mains power if asked.
        for problem in guards::start_blockers(readings, &settings.guard_settings()) {
            checks.fail(problem);
        }

        checks.into_result()?;
        let (Some(pool), Some(endpoint), Some(wallet), Some(backend)) = (pool, endpoint, wallet, backend) else {
            return Err("internal error: start checks incomplete".into());
        };

        let api_port = free_local_port()?;
        let api_token = security_manager::random_token();
        let exe = PathBuf::from(&backend.path);
        let config = XmrigConfig {
            executable: exe.clone(),
            pool_host_port: endpoint.host_port(),
            tls: endpoint.transport == Transport::Tls,
            wallet: wallet.address.clone(),
            worker: pool.worker_name.clone(),
            cpu_max_threads_hint: settings.cpu_threads_percent,
            cpu_priority: settings.cpu_priority,
            api_port,
            api_token: api_token.clone(),
            donate_level: 1,
            randomx_mode: settings.randomx_mode.as_str(),
        };
        let spec = WorkerSpec {
            program: exe.clone(),
            args: config.args(),
            working_dir: exe.parent().map(Path::to_path_buf),
        };
        let worker = ManagedWorker::spawn(&spec).map_err(|e| format!("could not start XMRig: {e}"))?;
        Ok(Launched {
            worker,
            api_port,
            api_token,
            pool_url: endpoint.to_url(),
            backend_sha256: backend.sha256,
        })
    }

    /// Stop the session from any state. Idempotent.
    pub fn stop(&mut self, conn: &Connection, reason: StopReason, actor: Actor) -> Result<StatusView, String> {
        let now = now_unix();
        self.session
            .apply(SessionEvent::Stop(reason.clone()), now)
            .map_err(|e| e.to_string())?;
        if !matches!(self.session.state(), SessionState::Stopping { .. }) {
            // Already stopped, or a failed session was acknowledged.
            self.paused = None;
            return Ok(self.status());
        }

        let session_id = self
            .run
            .as_ref()
            .map(|r| r.session_id)
            .or(self.paused.map(|(id, _)| id));
        let outcome = self.run.take().map(|run| run.worker.stop(STOP_TIMEOUT));
        self.paused = None;
        self.live = None;

        match outcome {
            Some(StopOutcome::NotConfirmed { pid, error }) => {
                let msg = format!("could not confirm the miner (PID {pid}) stopped: {error}. End it in Task Manager.");
                let _ = self.session.apply(SessionEvent::StopFailed(msg.clone()), now);
                if let Some(id) = session_id {
                    let _ = db::close_session(conn, id, now, "failed", &msg);
                }
                audit(conn, Actor::System, AuditAction::SessionFailed, msg.clone());
                self.notice = Some(msg.clone());
                Err(msg)
            }
            other => {
                let _ = self.session.apply(SessionEvent::WorkersStopped, now);
                let detail = match &other {
                    Some(o) => format!("{reason}; {o}"),
                    None => reason.to_string(),
                };
                if let Some(id) = session_id {
                    let _ = db::close_session(conn, id, now, "stopped", &detail);
                }
                audit(conn, actor, AuditAction::SessionStopped, detail);
                Ok(self.status())
            }
        }
    }

    pub fn pause(&mut self, conn: &Connection, reason: PauseReason) -> Result<StatusView, String> {
        if !matches!(self.session.state(), SessionState::Mining { .. }) {
            return Err("only a running session can be paused".into());
        }
        let Some(run) = self.run.take() else {
            return Err("no miner is running".into());
        };
        let (session_id, target) = (run.session_id, run.target);
        let outcome = run.worker.stop(STOP_TIMEOUT);
        let now = now_unix();
        self.live = None;

        if !outcome.is_confirmed() {
            let msg = format!("{outcome}. End it in Task Manager.");
            let _ = self.session.apply(SessionEvent::Stop(StopReason::UserRequested), now);
            let _ = self.session.apply(SessionEvent::StopFailed(msg.clone()), now);
            let _ = db::close_session(conn, session_id, now, "failed", &msg);
            audit(conn, Actor::System, AuditAction::SessionFailed, msg.clone());
            self.notice = Some(msg.clone());
            return Err(msg);
        }

        let actor = if reason.is_guard() { Actor::System } else { Actor::User };
        let why = match &reason {
            PauseReason::User => "by user".to_string(),
            PauseReason::Guard(r) => format!("automatically: {r}"),
        };
        let _ = self.session.apply(SessionEvent::Pause(reason), now);
        let _ = db::set_session_worker(conn, session_id, None);
        self.paused = Some((session_id, target));
        audit(conn, actor, AuditAction::SessionPaused, format!("session #{session_id} paused {why}; {outcome}"));
        Ok(self.status())
    }

    /// Resume re-runs every start check before spawning again.
    pub fn resume(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
    ) -> Result<StatusView, String> {
        let Some((session_id, target)) = self.paused else {
            return Err("there is no paused session".into());
        };
        let now = now_unix();
        self.session
            .apply(SessionEvent::Resume, now)
            .map_err(|e| e.to_string())?;
        match self.launch(conn, settings, hardware, readings, target) {
            Ok(launched) => {
                let pid = launched.worker.pid();
                let _ = db::set_session_worker(conn, session_id, Some(pid));
                self.install(session_id, target, launched, now);
                let _ = self.session.apply(SessionEvent::ValidationPassed { now }, now);
                audit(
                    conn,
                    Actor::User,
                    AuditAction::SessionStarted,
                    format!("session #{session_id} resumed, worker PID {pid}"),
                );
                Ok(self.status())
            }
            Err(problem) => {
                self.paused = None;
                let _ = db::close_session(conn, session_id, now, "failed", &problem);
                self.reject(conn, problem)
            }
        }
    }

    /// Check the worker, read live stats, record metrics and enforce limits.
    pub fn poll(&mut self, conn: &Connection, settings: &Settings) {
        let now = now_unix();
        let Some(run) = self.run.as_mut() else {
            return;
        };

        match run.worker.poll_exit() {
            Ok(Some(description)) => {
                let session_id = run.session_id;
                let pool_id = run.target.pool_id;
                let early = run.worker.uptime() < EARLY_EXIT;
                self.run = None;
                self.live = None;
                let msg = format!("the miner {description}");
                let _ = self.session.apply(SessionEvent::WorkerExited(msg.clone()), now);
                let _ = db::close_session(conn, session_id, now, "failed", &msg);
                if early {
                    if let Ok(Some(pool)) = db::get_pool(conn, pool_id) {
                        let failures = pool.consecutive_failures + 1;
                        let cooldown = CooldownPolicy::default().cooldown_for(failures as u32);
                        let _ = db::record_pool_failure(conn, pool_id, failures, now + cooldown);
                    }
                }
                audit(conn, Actor::System, AuditAction::SessionFailed, msg.clone());
                self.notice = Some(format!("{msg}. Check the miner window or the log for the cause."));
            }
            Ok(None) => {
                if let Ok(stats) = xmrig_api::fetch(run.api_port, &run.api_token) {
                    if now >= run.last_recorded_at + RECORD_EVERY_SECS {
                        run.last_recorded_at = now;
                        let _ = db::record_metrics(
                            conn,
                            run.session_id,
                            now,
                            stats.hashrate_10s,
                            stats.hashrate_60s,
                            stats.hashrate_15m,
                        );
                        let _ = db::record_shares(conn, run.session_id, now, stats.shares_accepted, stats.shares_rejected);
                    }
                    if !run.pool_confirmed && stats.shares_accepted > 0 {
                        run.pool_confirmed = true;
                        let _ = db::record_pool_success(conn, run.target.pool_id);
                    }
                    self.live = Some(stats);
                }

                // CPU temperature is not readable without a driver, so in
                // Phase 1 this guard only acts on GPU readings once GPU
                // backends land. The plumbing is here so it cannot be missed.
                let sample = Sample {
                    at: now,
                    hashrate: self.live.as_ref().and_then(|l| l.hashrate_60s),
                    temperature_c: None,
                    power_watts: None,
                };
                let limits = ResourceLimits {
                    max_temperature_c: settings.max_temperature_c,
                    ..ResourceLimits::default()
                };
                if let LimitVerdict::Breach(msg) = self.limits.observe(&sample, &limits) {
                    audit(conn, Actor::System, AuditAction::LimitBreached, msg.clone());
                    let _ = self.stop(conn, StopReason::LimitExceeded(msg), Actor::System);
                }
            }
            Err(e) => {
                self.notice = Some(format!("cannot check the miner process: {e}"));
            }
        }
    }

    /// Evaluate the resource guards. Pauses are carried out here; a wanted
    /// resume is returned so the caller can supply the hardware report.
    pub fn apply_guards(&mut self, conn: &Connection, settings: &Settings, readings: &SystemReadings) -> GuardAction {
        let g = settings.guard_settings();
        let state = self.session.state().clone();
        match &state {
            SessionState::Mining { .. } => match guards::pause_reason(readings, &g) {
                Some(reason) => match self.pause(conn, PauseReason::Guard(reason.clone())) {
                    Ok(_) => GuardAction::Paused(reason),
                    Err(_) => GuardAction::None,
                },
                None => GuardAction::None,
            },
            SessionState::Paused { reason, .. } if reason.is_guard() && guards::may_resume(readings, &g) => {
                GuardAction::ResumeWanted
            }
            _ => GuardAction::None,
        }
    }

    /// With auto-stop on, stop the session when live data says the coin
    /// being mined loses money (or breaks the electricity limit). Never
    /// starts or switches anything.
    pub fn apply_market(&mut self, conn: &Connection, settings: &Settings, report: &MarketReport) {
        if !settings.auto_stop_unprofitable {
            return;
        }
        let Some(coin) = self.current_coin() else { return };
        let now = now_unix();
        if now.saturating_sub(report.fetched_at) > MARKET_MAX_AGE_SECS || report.currency != settings.currency {
            return;
        }
        let Some(snapshot) = report.snapshot(coin) else { return };
        // Only act on a hashrate measured on this machine.
        let Some(hashrate) = self.live.as_ref().and_then(|l| l.hashrate_15m.or(l.hashrate_60s)) else {
            return;
        };
        let fee = db::get_pool(conn, self.run.as_ref().map_or(0, |r| r.target.pool_id))
            .ok()
            .flatten()
            .map_or(1.0, |p| p.pool_fee_percent);
        let hw = HardwareProfile {
            hashrate,
            power_watts: settings.cpu_power_watts,
            hashrate_source: HashrateSource::Measured,
        };
        let costs = CostInputs {
            electricity_price_per_kwh: settings.electricity_price_per_kwh,
            pool_fee_fraction: fee / 100.0,
            other_costs_per_day: 0.0,
        };
        let Ok(est) = estimate(snapshot, &hw, &costs, &FreshnessPolicy::default(), now) else { return };
        let status = algorithm_registry::coin(coin).integration;
        let prefs = Preferences {
            enabled_coins: vec![coin],
            allow_experimental: true,
            max_electricity_cost_per_day: settings.max_electricity_cost_per_day,
            stop_when_unprofitable: true,
        };
        let ranking = rank(
            &[Candidate {
                estimate: est,
                status,
                pool_cooldown_until: None,
            }],
            &prefs,
            now,
        );
        let ctx = MiningContext {
            current: Some(coin),
            ..MiningContext::default()
        };
        if let Decision::Stop { cause } = decide(&ranking, &ctx, &SwitchPolicy::default(), &prefs, now) {
            let (reason, text) = match cause {
                StopCause::Unprofitable { best_net_per_day } => (
                    StopReason::Unprofitable,
                    format!(
                        "Stopped automatically: {coin} was losing about {:.2} {} a day after electricity and fees (live data from {}).",
                        best_net_per_day.abs(),
                        settings.currency,
                        snapshot.source
                    ),
                ),
                StopCause::ElectricityLimit { cost_per_day, limit_per_day } => (
                    StopReason::LimitExceeded(format!("electricity {cost_per_day:.2}/day over {limit_per_day:.2}")),
                    format!(
                        "Stopped automatically: electricity of {cost_per_day:.2} {} a day is over your {limit_per_day:.2} limit.",
                        settings.currency
                    ),
                ),
                StopCause::NoEligibleCoin => return,
            };
            if self.stop(conn, reason, Actor::System).is_ok() {
                self.notice = Some(text);
            }
        }
    }

    /// Same stop procedure as the Stop button, for window close and exit.
    pub fn shutdown(&mut self, conn: &Connection) {
        let state = self.session.state();
        if state.may_have_live_workers() || matches!(state, SessionState::Paused { .. }) || self.run.is_some() {
            let _ = self.stop(conn, StopReason::AppClosing, Actor::System);
        }
    }
}

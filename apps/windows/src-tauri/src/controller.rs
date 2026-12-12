//! Mining controller: ties the session state machine to the worker
//! process, the database and the audit log.
//!
//! Every path that can leave a worker running goes through `stop`, and
//! `shutdown` (called when the window closes and when the app exits) uses
//! the same procedure.
//!
//! Backends: XMRig for Monero on the CPU; T-Rex (NVIDIA) or TeamRedMiner
//! (AMD) for the GPU coins. The backend is chosen at launch from the
//! detected hardware and the executables the user has trusted.
//!
//! Smart Mining: a session the user starts in Smart mode may move between
//! the coins the user picked, re-evaluated every few minutes with live
//! data, with the hysteresis and cooldown of `smart_mining::decide`. It
//! never starts mining on its own; a switch is a stop and a start inside a
//! session the user already started, and every switch is audited.

use crate::db::{self, MetricRow};
use crate::live_stats::{self, LiveStats};
use crate::settings::Settings;
use algorithm_registry::SupportStatus;
use hardware_manager::{DetectionReport, GpuTelemetry, SystemReadings};
use market_data::MarketReport;
use mining_core::{now_unix, BackendKind, CoinId, ComputeClass, UnixSeconds};
use mining_orchestrator::gpu::GpuMinerConfig;
use mining_orchestrator::xmrig::XmrigConfig;
use mining_orchestrator::{ManagedWorker, StopOutcome, WorkerSpec};
use performance_monitor::guards;
use performance_monitor::miner_stats;
use performance_monitor::{LimitTracker, LimitVerdict, ResourceLimits, Sample};
use profitability_engine::{estimate, CostInputs, FreshnessPolicy, HardwareProfile, HashrateSource};
use pool_manager::{CooldownPolicy, PoolEndpoint, Transport, ValidationOptions};
use rusqlite::Connection;
use security_manager::{Actor, AuditAction, AuditEvent};
use serde::{Deserialize, Serialize};
use session_manager::{PauseReason, Session, SessionEvent, SessionState, StartChecks, StartRequest, StopReason};
use smart_mining::{
    decide, plan, rank, Candidate, CoinSetup, Decision, MiningContext, PlanInputs, Preferences, StayReason, StopCause,
    SwitchPolicy,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const RECORD_EVERY_SECS: u64 = 30;
const STATS_TIMEOUT: Duration = Duration::from_millis(800);
/// `nvidia-smi` is asked at most this often, and only when the miner's own
/// statistics lack a temperature or power reading.
const TELEMETRY_EVERY_SECS: u64 = 10;
/// A worker that dies sooner than this most likely could not reach or
/// authenticate with its pool, so the pool is put on cooldown.
const EARLY_EXIT: Duration = Duration::from_secs(90);
/// Market data older than this is not used to stop or switch a session.
pub const MARKET_MAX_AGE_SECS: u64 = 30 * 60;
/// How often Smart Mining re-evaluates a running session.
const SMART_EVAL_SECS: u64 = 5 * 60;
/// A measured hashrate needs this many one-minute samples (five minutes
/// of mining) before Smart Mining prefers it over the user's figure.
const MIN_MEASURED_SAMPLES: i64 = 10;
/// Measured hashrates older than this are not used.
const MEASURED_WINDOW_SECS: u64 = 30 * 24 * 3600;

/// What the resource guards want, for the caller to carry out.
pub enum GuardAction {
    None,
    Paused(String),
    /// Conditions allow a guard-paused session to continue.
    ResumeWanted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub struct StartInput {
    pub coin: CoinId,
    pub pool_id: i64,
    pub wallet_id: i64,
}

/// The coins a Smart session may use, each with its pool and payout
/// address.
#[derive(Debug, Clone, Deserialize)]
pub struct SmartStartInput {
    pub coins: Vec<StartInput>,
}

type RunTarget = StartInput;

/// Where live statistics come from.
enum StatsApi {
    Xmrig { port: u16, token: String },
    Trex { port: u16 },
    Teamredminer { port: u16 },
}

struct Launched {
    worker: ManagedWorker,
    backend: BackendKind,
    api: StatsApi,
    pool_url: String,
    backend_sha256: String,
}

struct ActiveRun {
    session_id: i64,
    target: RunTarget,
    backend: BackendKind,
    worker: ManagedWorker,
    api: StatsApi,
    last_recorded_at: UnixSeconds,
    pool_confirmed: bool,
    telemetry: Vec<GpuTelemetry>,
    telemetry_at: UnixSeconds,
}

#[derive(Debug, Clone, Copy)]
struct PausedRun {
    session_id: i64,
    target: RunTarget,
    backend: BackendKind,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartRow {
    pub coin: CoinId,
    pub gross_per_day: f64,
    pub electricity_per_day: f64,
    pub net_per_day: f64,
    pub hashrate_measured: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartMissing {
    pub coin: CoinId,
    pub reason: String,
}

/// What the UI shows about a Smart session.
#[derive(Debug, Clone, Serialize, Default)]
pub struct SmartView {
    pub coins: Vec<CoinId>,
    pub evaluated_at: Option<UnixSeconds>,
    pub next_evaluation_at: Option<UnixSeconds>,
    pub last_switch_at: Option<UnixSeconds>,
    pub decision: Option<String>,
    pub ranking: Vec<SmartRow>,
    pub missing: Vec<SmartMissing>,
}

struct SmartRun {
    coins: Vec<StartInput>,
    last_switch_at: Option<UnixSeconds>,
    last_eval_at: UnixSeconds,
    view: SmartView,
}

#[derive(Debug, Clone, Serialize)]
pub struct StatusView {
    pub state: SessionState,
    pub label: &'static str,
    pub session_id: Option<i64>,
    pub mode: &'static str,
    pub backend: Option<BackendKind>,
    /// The running backend's developer fee for this coin, in percent.
    pub backend_fee_percent: Option<f64>,
    pub worker_pid: Option<u32>,
    pub worker_uptime_secs: Option<u64>,
    pub live: Option<LiveStats>,
    pub smart: Option<SmartView>,
    pub notice: Option<String>,
}

pub struct Controller {
    session: Session,
    run: Option<ActiveRun>,
    paused: Option<PausedRun>,
    live: Option<LiveStats>,
    limits: LimitTracker,
    smart: Option<SmartRun>,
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

/// Whether this computer has hardware the backend can drive.
pub fn hardware_supports(hardware: &DetectionReport, backend: BackendKind) -> bool {
    match backend.compute() {
        ComputeClass::Cpu => hardware.has(ComputeClass::Cpu),
        ComputeClass::Gpu => backend.gpu_vendor().is_some_and(|v| hardware.has_gpu_vendor(v)),
        ComputeClass::Asic => false,
    }
}

/// The backend that would mine `coin` here, ignoring whether it is
/// configured yet.
pub fn preferred_backend(hardware: &DetectionReport, coin: CoinId) -> Option<BackendKind> {
    algorithm_registry::coin(coin)
        .backends
        .iter()
        .copied()
        .find(|b| hardware_supports(hardware, *b))
}

fn describe_decision(d: &Decision, currency: &str) -> String {
    match d {
        Decision::Start { coin } => format!("start {coin}"),
        Decision::Switch { from, to, gain_per_day } => match gain_per_day {
            Some(g) => format!("switch from {from} to {to} (about {g:.2} {currency} a day more)"),
            None => format!("switch from {from} to {to}"),
        },
        Decision::Stay { reason } => match reason {
            StayReason::AlreadyBest => "stay: the current coin is the best".into(),
            StayReason::NoAlternative => "stay: no other coin qualifies".into(),
            StayReason::CurrentDataUnavailable => "stay: no live data for the current coin".into(),
            StayReason::TooSoon { retry_in_secs } => {
                format!("stay: the last switch was recent (can switch again in {} min)", retry_in_secs.div_ceil(60))
            }
            StayReason::ImprovementTooSmall { gain_per_day, required_per_day } => format!(
                "stay: a switch would gain only {gain_per_day:.2} {currency} a day (needs {required_per_day:.2})"
            ),
            StayReason::ManualOverride | StayReason::ManualOverrideNotRunnable { .. } => "stay: pinned by you".into(),
        },
        Decision::DeferShareInFlight => "wait: a share is being submitted".into(),
        Decision::Stop { cause } => match cause {
            StopCause::NoEligibleCoin => "stop: no coin can be mined".into(),
            StopCause::Unprofitable { best_net_per_day } => {
                format!("stop: every coin loses money (best {best_net_per_day:.2} {currency} a day)")
            }
            StopCause::ElectricityLimit { cost_per_day, limit_per_day } => {
                format!("stop: electricity {cost_per_day:.2} a day is over your {limit_per_day:.2} limit")
            }
        },
    }
}

fn stop_text(cause: &StopCause, coin: Option<CoinId>, currency: &str, source: &str) -> Option<(StopReason, String)> {
    match cause {
        StopCause::Unprofitable { best_net_per_day } => Some((
            StopReason::Unprofitable,
            match coin {
                Some(coin) => format!(
                    "Stopped automatically: {coin} was losing about {:.2} {currency} a day after electricity and fees (live data from {source}).",
                    best_net_per_day.abs()
                ),
                None => format!(
                    "Stopped automatically: every coin you picked would lose money after electricity and fees (best {best_net_per_day:.2} {currency} a day)."
                ),
            },
        )),
        StopCause::ElectricityLimit { cost_per_day, limit_per_day } => Some((
            StopReason::LimitExceeded(format!("electricity {cost_per_day:.2}/day over {limit_per_day:.2}")),
            format!(
                "Stopped automatically: electricity of {cost_per_day:.2} {currency} a day is over your {limit_per_day:.2} limit."
            ),
        )),
        StopCause::NoEligibleCoin => None,
    }
}

impl Controller {
    pub fn new(notice: Option<String>) -> Self {
        Controller {
            session: Session::new(),
            run: None,
            paused: None,
            live: None,
            limits: LimitTracker::default(),
            smart: None,
            notice,
        }
    }

    pub fn status(&self) -> StatusView {
        let backend = self.run.as_ref().map(|r| r.backend).or(self.paused.map(|p| p.backend));
        let coin = self.run.as_ref().map(|r| r.target.coin).or(self.paused.map(|p| p.target.coin));
        StatusView {
            state: self.session.state().clone(),
            label: self.session.state().label(),
            session_id: self.run.as_ref().map(|r| r.session_id).or(self.paused.map(|p| p.session_id)),
            mode: if self.smart.is_some() { "smart" } else { "manual" },
            backend,
            backend_fee_percent: match (backend, coin) {
                (Some(b), Some(c)) => Some(b.dev_fee_percent(algorithm_registry::coin(c).algorithm)),
                _ => None,
            },
            worker_pid: self.run.as_ref().map(|r| r.worker.pid()),
            worker_uptime_secs: self.run.as_ref().map(|r| r.worker.uptime().as_secs()),
            live: self.live.clone(),
            smart: self.smart.as_ref().map(|s| s.view.clone()),
            notice: self.notice.clone(),
        }
    }

    pub fn current_coin(&self) -> Option<CoinId> {
        match self.session.state() {
            SessionState::Mining { coin, .. } => Some(*coin),
            _ => None,
        }
    }

    pub fn is_smart(&self) -> bool {
        self.smart.is_some()
    }

    fn active_backend(&self) -> Option<BackendKind> {
        self.run.as_ref().map(|r| r.backend).or(self.paused.map(|p| p.backend))
    }

    pub fn dismiss_notice(&mut self) {
        self.notice = None;
    }

    /// Start a manual session. Only ever called from the Start button's
    /// command.
    pub fn start(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        input: StartInput,
    ) -> Result<StatusView, String> {
        let status = self.begin(conn, settings, hardware, readings, input, "manual")?;
        self.smart = None;
        Ok(StatusView { mode: "manual", ..status })
    }

    /// Start a Smart session: pick the best of the user's coins with live
    /// data, start it, and keep re-evaluating. Only ever called from the
    /// Start Smart Mining button's command.
    pub fn start_smart(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        report: Option<&MarketReport>,
        input: SmartStartInput,
    ) -> Result<StatusView, String> {
        let now = now_unix();
        if input.coins.is_empty() {
            return Err("pick at least one coin for Smart Mining".into());
        }
        for (i, c) in input.coins.iter().enumerate() {
            if input.coins[..i].iter().any(|o| o.coin == c.coin) {
                return Err(format!("{} is listed twice", c.coin));
            }
        }
        if !matches!(self.session.state(), SessionState::Stopped) {
            return Err("stop the current session first".into());
        }
        let report = report
            .filter(|r| r.currency == settings.currency && now.saturating_sub(r.fetched_at) <= MARKET_MAX_AGE_SECS)
            .ok_or("Smart Mining needs live market data from the last 30 minutes, and it could not be fetched")?;

        let (setups, mut missing) = self.smart_setups(conn, settings, hardware, &input.coins);
        let prefs = smart_prefs(settings, &input.coins);
        let policy = switch_policy(settings);
        let result = plan(&PlanInputs {
            setups: &setups,
            snapshots: &report.snapshots,
            electricity_price_per_kwh: settings.electricity_price_per_kwh,
            prefs: &prefs,
            ctx: &MiningContext::default(),
            policy: &policy,
            now,
        });
        missing.extend(result.missing.iter().cloned());
        let mut view = smart_view(&input.coins, &result, &missing, &setups, settings, now);

        let coin = match &result.decision {
            Decision::Start { coin } => *coin,
            other => {
                let why = describe_decision(other, &settings.currency);
                let detail = if missing.is_empty() {
                    String::new()
                } else {
                    format!(
                        " Not compared: {}.",
                        missing.iter().map(|(c, r)| format!("{c} ({r})")).collect::<Vec<_>>().join(", ")
                    )
                };
                return Err(format!("Smart Mining did not start: {why}.{detail}"));
            }
        };
        let target = *input.coins.iter().find(|c| c.coin == coin).ok_or("internal error: chosen coin not in list")?;
        let status = self.begin(conn, settings, hardware, readings, target, "smart")?;
        view.last_switch_at = Some(now);
        self.smart = Some(SmartRun {
            coins: input.coins,
            last_switch_at: Some(now),
            last_eval_at: now,
            view,
        });
        Ok(StatusView {
            mode: "smart",
            smart: self.smart.as_ref().map(|s| s.view.clone()),
            ..status
        })
    }

    fn begin(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        input: StartInput,
        mode: &str,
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
            format!("{mode}: {} pool #{} payout #{}", input.coin, input.pool_id, input.wallet_id),
        );

        let launched = match self.launch(conn, settings, hardware, readings, input) {
            Ok(launched) => launched,
            Err(problem) => return self.reject(conn, problem),
        };

        let pid = launched.worker.pid();
        let backend = launched.backend;
        let inserted = db::insert_session(
            conn,
            input.coin,
            mode,
            input.pool_id,
            input.wallet_id,
            &launched.pool_url,
            backend.id(),
            &launched.backend_sha256,
            pid,
            now,
        );
        match inserted {
            Ok(session_id) => {
                self.install(session_id, input, launched, now);
                let _ = self.session.apply(SessionEvent::ValidationPassed { now }, now);
                audit(
                    conn,
                    Actor::User,
                    AuditAction::SessionStarted,
                    format!("session #{session_id} {mode} {} with {backend}, worker PID {pid}", input.coin),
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
            backend: launched.backend,
            worker: launched.worker,
            api: launched.api,
            last_recorded_at: now,
            pool_confirmed: false,
            telemetry: Vec::new(),
            telemetry_at: 0,
        });
        self.paused = None;
        self.live = None;
        self.limits = LimitTracker::default();
    }

    /// Pick the backend for a coin: the first one, in the registry's order,
    /// that this hardware supports and the user has trusted. Problems are
    /// added to `checks`.
    fn choose_backend(
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        coin: CoinId,
        checks: &mut StartChecks,
    ) -> Option<(BackendKind, db::BackendRecord)> {
        let profile = algorithm_registry::coin(coin);
        if profile.backends.is_empty() {
            checks.fail(format!("no mining backend is integrated for {coin} yet"));
            return None;
        }
        let usable: Vec<BackendKind> =
            profile.backends.iter().copied().filter(|b| hardware_supports(hardware, *b)).collect();
        if usable.is_empty() {
            // The support-status check already explains the hardware.
            return None;
        }
        let mut problems = Vec::new();
        for backend in usable {
            let Some(path) = settings.backend_path(backend) else {
                problems.push(format!(
                    "choose and trust a {backend} executable ({}) in Settings",
                    backend.executable_hint()
                ));
                continue;
            };
            match db::find_trusted_backend(conn, backend.id(), path) {
                Err(e) => problems.push(e.to_string()),
                Ok(None) => problems.push(format!("the {backend} executable in Settings has not been trusted yet")),
                Ok(Some(record)) => match mining_orchestrator::verify_file(Path::new(path), &record.sha256) {
                    Ok(()) => return Some((backend, record)),
                    Err(e) => {
                        audit(conn, Actor::System, AuditAction::BackendRejected, format!("{backend}: {e}"));
                        problems.push(format!("{backend}: {e}"));
                    }
                },
            }
        }
        checks.fail(problems.join("; or "));
        None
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
                SupportStatus::HardwareIncompatible if profile.viable_compute.contains(&ComputeClass::Gpu) => format!(
                    "{coin} needs an NVIDIA or AMD graphics card with at least 4 GB of memory, and this computer has none"
                ),
                other => format!("{coin} cannot be mined on this computer: {}", other.label().to_lowercase()),
            });
        }
        let chosen = Self::choose_backend(conn, settings, hardware, coin, &mut checks);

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

        // Optional pool password, decrypted for this Windows user only.
        let password = match &pool {
            Some(p) if p.has_password => match db::pool_password(conn, p.id).map_err(|e| e.to_string())? {
                Some(blob) => match security_manager::dpapi::unprotect_str(&blob) {
                    Ok(pw) => Some(pw),
                    Err(e) => {
                        checks.fail(format!(
                            "cannot read the saved password for pool '{}' ({e}); enter it again on the Pools page",
                            p.label
                        ));
                        None
                    }
                },
                None => None,
            },
            _ => None,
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

        // Limits.
        let backend_for_limits = chosen
            .as_ref()
            .map(|(b, _)| *b)
            .or_else(|| preferred_backend(hardware, coin))
            .unwrap_or(BackendKind::Xmrig);
        if let Some(max) = settings.max_electricity_cost_per_day {
            let cost = settings.electricity_cost_per_day(settings.power_watts_for(backend_for_limits));
            checks.require(
                cost <= max,
                format!(
                    "estimated electricity cost {cost:.2} {}/day is above your {max:.2} limit",
                    settings.currency
                ),
            );
        }

        // Resources: free memory for the backend, and mains power if asked.
        for problem in guards::start_blockers(readings, &settings.guard_settings_for(backend_for_limits)) {
            checks.fail(problem);
        }

        checks.into_result()?;
        let (Some(pool), Some(endpoint), Some(wallet), Some((backend, record))) = (pool, endpoint, wallet, chosen) else {
            return Err("internal error: start checks incomplete".into());
        };

        let api_port = free_local_port()?;
        let exe = PathBuf::from(&record.path);
        let (args, api) = match backend {
            BackendKind::Xmrig => {
                let token = security_manager::random_token();
                let config = XmrigConfig {
                    executable: exe.clone(),
                    pool_host_port: endpoint.host_port(),
                    tls: endpoint.transport == Transport::Tls,
                    wallet: wallet.address.clone(),
                    worker: pool.worker_name.clone(),
                    cpu_max_threads_hint: settings.cpu_threads_percent,
                    cpu_priority: settings.cpu_priority,
                    api_port,
                    api_token: token.clone(),
                    donate_level: 1,
                    randomx_mode: settings.randomx_mode.as_str(),
                    password,
                };
                (config.args(), StatsApi::Xmrig { port: api_port, token })
            }
            BackendKind::Trex | BackendKind::Teamredminer => {
                let config = GpuMinerConfig {
                    backend,
                    algorithm: profile.algorithm,
                    pool_url: endpoint.to_url(),
                    wallet: wallet.address.clone(),
                    worker: pool.worker_name.clone(),
                    api_port,
                    temperature_limit_c: settings.max_temperature_c.map(|t| t.round().clamp(50.0, 100.0) as u8),
                    password,
                };
                let args = config.args().map_err(|e| e.to_string())?;
                let api = if backend == BackendKind::Trex {
                    StatsApi::Trex { port: api_port }
                } else {
                    StatsApi::Teamredminer { port: api_port }
                };
                (args, api)
            }
        };
        let spec = WorkerSpec {
            program: exe.clone(),
            args,
            working_dir: exe.parent().map(Path::to_path_buf),
        };
        // Hash through a write-denying handle and start the same file.
        let worker = mining_orchestrator::spawn_verified(&spec, &record.sha256).map_err(|e| {
            if let mining_orchestrator::LaunchError::Integrity(_) = e {
                audit(conn, Actor::System, AuditAction::BackendRejected, format!("{backend}: {e}"));
            }
            format!("{backend}: {e}")
        })?;
        Ok(Launched {
            worker,
            backend,
            api,
            pool_url: endpoint.to_url(),
            backend_sha256: record.sha256,
        })
    }

    /// One candidate per Smart coin: the user's pool fee, this machine's
    /// hashrate (measured if possible) and power. Coins that cannot be
    /// described are returned separately with the reason.
    fn smart_setups(
        &self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        coins: &[StartInput],
    ) -> (Vec<CoinSetup>, Vec<(CoinId, String)>) {
        let now = now_unix();
        let classes = hardware.compute_classes();
        let mut setups = Vec::new();
        let mut missing = Vec::new();
        for input in coins {
            let coin = input.coin;
            let profile = algorithm_registry::coin(coin);
            let Some(backend) = preferred_backend(hardware, coin) else {
                missing.push((coin, "no supported hardware on this computer".to_string()));
                continue;
            };
            // The running coin uses its live hashrate.
            let live = self
                .run
                .as_ref()
                .filter(|r| r.target.coin == coin)
                .and(self.live.as_ref())
                .and_then(LiveStats::steady_hashrate);
            let measured = db::measured_hashrate(conn, coin, now.saturating_sub(MEASURED_WINDOW_SECS))
                .ok()
                .flatten()
                .filter(|(_, n)| *n >= MIN_MEASURED_SAMPLES)
                .map(|(h, _)| h);
            let (hashrate, source) = match (live, measured, settings.smart_hashrates.get(&coin)) {
                (Some(h), _, _) | (None, Some(h), _) => (h, HashrateSource::Measured),
                (None, None, Some(h)) if *h > 0.0 => (*h, HashrateSource::Estimated),
                _ => {
                    missing.push((coin, "enter your hashrate for it on the Smart Mining page".to_string()));
                    continue;
                }
            };
            let pool = db::get_pool(conn, input.pool_id).ok().flatten();
            setups.push(CoinSetup {
                coin,
                hashrate,
                hashrate_source: source,
                power_watts: settings.power_watts_for(backend),
                pool_fee_fraction: pool.as_ref().map_or(0.01, |p| p.pool_fee_percent / 100.0),
                backend_fee_fraction: backend.dev_fee_percent(profile.algorithm) / 100.0,
                pool_cooldown_until: pool.and_then(|p| p.cooldown_until).map(|t| t.max(0) as UnixSeconds),
                status: profile.best_support_on(&classes),
            });
        }
        (setups, missing)
    }

    /// Stop the session from any state. Idempotent. Ends Smart Mining.
    pub fn stop(&mut self, conn: &Connection, reason: StopReason, actor: Actor) -> Result<StatusView, String> {
        let now = now_unix();
        self.session
            .apply(SessionEvent::Stop(reason.clone()), now)
            .map_err(|e| e.to_string())?;
        self.smart = None;
        if !matches!(self.session.state(), SessionState::Stopping { .. }) {
            // Already stopped, or a failed session was acknowledged.
            self.paused = None;
            return Ok(self.status());
        }

        let session_id = self.run.as_ref().map(|r| r.session_id).or(self.paused.map(|p| p.session_id));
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
        let paused = PausedRun {
            session_id: run.session_id,
            target: run.target,
            backend: run.backend,
        };
        let outcome = run.worker.stop(STOP_TIMEOUT);
        let now = now_unix();
        self.live = None;

        if !outcome.is_confirmed() {
            let msg = format!("{outcome}. End it in Task Manager.");
            let _ = self.session.apply(SessionEvent::Stop(StopReason::UserRequested), now);
            let _ = self.session.apply(SessionEvent::StopFailed(msg.clone()), now);
            let _ = db::close_session(conn, paused.session_id, now, "failed", &msg);
            audit(conn, Actor::System, AuditAction::SessionFailed, msg.clone());
            self.notice = Some(msg.clone());
            self.smart = None;
            return Err(msg);
        }

        let actor = if reason.is_guard() { Actor::System } else { Actor::User };
        let why = match &reason {
            PauseReason::User => "by user".to_string(),
            PauseReason::Guard(r) => format!("automatically: {r}"),
        };
        let _ = self.session.apply(SessionEvent::Pause(reason), now);
        let _ = db::set_session_worker(conn, paused.session_id, None);
        self.paused = Some(paused);
        audit(
            conn,
            actor,
            AuditAction::SessionPaused,
            format!("session #{} paused {why}; {outcome}", paused.session_id),
        );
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
        let Some(paused) = self.paused else {
            return Err("there is no paused session".into());
        };
        let now = now_unix();
        self.session
            .apply(SessionEvent::Resume, now)
            .map_err(|e| e.to_string())?;
        match self.launch(conn, settings, hardware, readings, paused.target) {
            Ok(launched) => {
                let pid = launched.worker.pid();
                let _ = db::set_session_worker(conn, paused.session_id, Some(pid));
                self.install(paused.session_id, paused.target, launched, now);
                let _ = self.session.apply(SessionEvent::ValidationPassed { now }, now);
                audit(
                    conn,
                    Actor::User,
                    AuditAction::SessionStarted,
                    format!("session #{} resumed, worker PID {pid}", paused.session_id),
                );
                Ok(self.status())
            }
            Err(problem) => {
                self.paused = None;
                self.smart = None;
                let _ = db::close_session(conn, paused.session_id, now, "failed", &problem);
                self.reject(conn, problem)
            }
        }
    }

    /// Read live statistics from whichever backend is running.
    fn read_stats(run: &mut ActiveRun, now: UnixSeconds) -> Result<LiveStats, String> {
        let algo = algorithm_registry::algorithm(algorithm_registry::coin(run.target.coin).algorithm).name;
        let mut gpu = match &run.api {
            StatsApi::Xmrig { port, token } => return live_stats::fetch_xmrig(*port, token),
            StatsApi::Trex { port } => miner_stats::fetch_trex(*port, STATS_TIMEOUT)?,
            StatsApi::Teamredminer { port } => miner_stats::fetch_teamredminer(*port, STATS_TIMEOUT)?,
        };
        // NVIDIA: fill missing temperature or power from nvidia-smi.
        let incomplete = gpu.devices.is_empty()
            || gpu.devices.iter().any(|d| d.temperature_c.is_none() || d.power_w.is_none());
        if run.backend == BackendKind::Trex && incomplete {
            if now >= run.telemetry_at + TELEMETRY_EVERY_SECS {
                run.telemetry_at = now;
                if let Ok(readings) = hardware_manager::read_nvidia_telemetry(Duration::from_secs(2)) {
                    run.telemetry = readings;
                }
            }
            gpu.merge_telemetry(&run.telemetry);
        }
        Ok(live_stats::from_gpu(&gpu, algo))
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
                let backend = run.backend;
                let early = run.worker.uptime() < EARLY_EXIT;
                self.run = None;
                self.live = None;
                self.smart = None;
                let msg = format!("{backend} {description}");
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
                let is_gpu = run.backend.compute() == ComputeClass::Gpu;
                if let Ok(stats) = Self::read_stats(run, now) {
                    if now >= run.last_recorded_at + RECORD_EVERY_SECS {
                        run.last_recorded_at = now;
                        let row = MetricRow {
                            hashrate_10s: stats.hashrate_10s,
                            hashrate_60s: stats.hashrate_60s.or(stats.hashrate_10s),
                            hashrate_15m: stats.hashrate_15m,
                            temperature_c: stats.max_temperature_c,
                            power_watts: stats.power_watts,
                        };
                        let _ = db::record_metrics(conn, run.session_id, now, &row);
                        let _ = db::record_shares(conn, run.session_id, now, stats.shares_accepted, stats.shares_rejected);
                    }
                    if !run.pool_confirmed && stats.shares_accepted > 0 {
                        run.pool_confirmed = true;
                        let _ = db::record_pool_success(conn, run.target.pool_id);
                    }
                    self.live = Some(stats);
                }

                // Thermal and power safeguards. GPU backends report both;
                // CPU temperature needs a driver Windows does not ship, so
                // CPU sessions rely on the resource guards instead.
                let sample = Sample {
                    at: now,
                    hashrate: self.live.as_ref().and_then(|l| l.hashrate_60s.or(l.hashrate_10s)),
                    temperature_c: self.live.as_ref().and_then(|l| l.max_temperature_c),
                    power_watts: self.live.as_ref().and_then(|l| l.power_watts),
                };
                let limits = ResourceLimits {
                    max_temperature_c: settings.max_temperature_c,
                    max_power_watts: if is_gpu { settings.max_gpu_power_watts } else { None },
                    ..ResourceLimits::default()
                };
                if let LimitVerdict::Breach(msg) = self.limits.observe(&sample, &limits) {
                    audit(conn, Actor::System, AuditAction::LimitBreached, msg.clone());
                    if self.stop(conn, StopReason::LimitExceeded(msg.clone()), Actor::System).is_ok() {
                        self.notice = Some(format!("Stopped automatically: {msg}."));
                    }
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
        let g = settings.guard_settings_for(self.active_backend().unwrap_or(BackendKind::Xmrig));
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

    /// Act on live market data while mining:
    /// * a Smart session is re-evaluated and may switch coins or stop;
    /// * a manual session with auto-stop on stops when its coin loses money
    ///   (or breaks the electricity limit). Never starts anything.
    pub fn apply_market(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        report: &MarketReport,
        hardware: &DetectionReport,
        readings: &SystemReadings,
    ) {
        let Some(coin) = self.current_coin() else { return };
        let now = now_unix();
        let fresh = now.saturating_sub(report.fetched_at) <= MARKET_MAX_AGE_SECS && report.currency == settings.currency;
        if self.smart.is_some() {
            self.apply_smart(conn, settings, report, hardware, readings, coin, fresh);
            return;
        }
        if !settings.auto_stop_unprofitable || !fresh {
            return;
        }
        let Some(snapshot) = report.snapshot(coin) else { return };
        // Only act on a hashrate measured on this machine.
        let Some(hashrate) = self.live.as_ref().and_then(LiveStats::steady_hashrate) else {
            return;
        };
        let backend = self.active_backend().unwrap_or(BackendKind::Xmrig);
        let fee = db::get_pool(conn, self.run.as_ref().map_or(0, |r| r.target.pool_id))
            .ok()
            .flatten()
            .map_or(1.0, |p| p.pool_fee_percent);
        let hw = HardwareProfile {
            hashrate,
            power_watts: settings.power_watts_for(backend),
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
            if let Some((reason, text)) = stop_text(&cause, Some(coin), &settings.currency, &snapshot.source) {
                if self.stop(conn, reason, Actor::System).is_ok() {
                    self.notice = Some(text);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_smart(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        report: &MarketReport,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        coin: CoinId,
        fresh: bool,
    ) {
        let now = now_unix();
        let Some(smart) = self.smart.as_ref() else { return };
        if now < smart.last_eval_at + SMART_EVAL_SECS {
            return;
        }
        let coins = smart.coins.clone();
        let last_switch_at = smart.last_switch_at;
        if !fresh {
            if let Some(s) = self.smart.as_mut() {
                s.view.decision = Some("waiting for fresh live data".into());
            }
            return;
        }

        let (setups, mut missing) = self.smart_setups(conn, settings, hardware, &coins);
        let prefs = smart_prefs(settings, &coins);
        let policy = switch_policy(settings);
        let ctx = MiningContext {
            current: Some(coin),
            last_switch_at,
            ..MiningContext::default()
        };
        let result = plan(&PlanInputs {
            setups: &setups,
            snapshots: &report.snapshots,
            electricity_price_per_kwh: settings.electricity_price_per_kwh,
            prefs: &prefs,
            ctx: &ctx,
            policy: &policy,
            now,
        });
        missing.extend(result.missing.iter().cloned());
        let mut view = smart_view(&coins, &result, &missing, &setups, settings, now);
        view.last_switch_at = last_switch_at;
        if let Some(s) = self.smart.as_mut() {
            s.last_eval_at = now;
            s.view = view;
        }

        match result.decision {
            Decision::Switch { to, gain_per_day, .. } => {
                if let Some(target) = coins.iter().find(|c| c.coin == to).copied() {
                    self.switch_to(conn, settings, hardware, readings, target, gain_per_day);
                }
            }
            Decision::Stop { cause } => {
                let source = report.snapshot(coin).map_or("live data", |s| s.source.as_str());
                if let Some((reason, text)) = stop_text(&cause, Some(coin), &settings.currency, source) {
                    if self.stop(conn, reason, Actor::System).is_ok() {
                        self.notice = Some(text);
                    }
                }
            }
            _ => {}
        }
    }

    /// Move a running Smart session to another coin: stop the worker,
    /// close its session record, run every start check for the new coin
    /// and start it under a new record.
    fn switch_to(
        &mut self,
        conn: &Connection,
        settings: &Settings,
        hardware: &DetectionReport,
        readings: &SystemReadings,
        target: StartInput,
        gain_per_day: Option<f64>,
    ) {
        let now = now_unix();
        let Some(from) = self.current_coin() else { return };
        if self.session.apply(SessionEvent::BeginSwitch { to: target.coin }, now).is_err() {
            return;
        }
        let gain = gain_per_day
            .map(|g| format!(" (about {g:.2} {} a day more)", settings.currency))
            .unwrap_or_default();
        let fail = |this: &mut Controller, msg: String| {
            let _ = this.session.apply(SessionEvent::SwitchFailed(msg.clone()), now_unix());
            audit(conn, Actor::System, AuditAction::SessionFailed, msg.clone());
            this.notice = Some(msg);
            this.smart = None;
        };
        let Some(run) = self.run.take() else {
            fail(self, "Smart Mining could not switch: no miner was running.".into());
            return;
        };
        let old_id = run.session_id;
        let outcome = run.worker.stop(STOP_TIMEOUT);
        self.live = None;
        if !outcome.is_confirmed() {
            let msg = format!("Smart Mining could not switch: {outcome}. End it in Task Manager.");
            let _ = db::close_session(conn, old_id, now, "failed", &msg);
            fail(self, msg);
            return;
        }
        let _ = db::close_session(
            conn,
            old_id,
            now,
            "stopped",
            &format!("switched to {} by Smart Mining{gain}; {outcome}", target.coin),
        );

        let launched = match self.launch(conn, settings, hardware, readings, target) {
            Ok(l) => l,
            Err(problem) => {
                fail(
                    self,
                    format!("Smart Mining tried to switch from {from} to {} but could not start it: {problem}. Mining has stopped.", target.coin),
                );
                return;
            }
        };
        let pid = launched.worker.pid();
        let backend = launched.backend;
        match db::insert_session(
            conn,
            target.coin,
            "smart",
            target.pool_id,
            target.wallet_id,
            &launched.pool_url,
            backend.id(),
            &launched.backend_sha256,
            pid,
            now,
        ) {
            Ok(new_id) => {
                self.install(new_id, target, launched, now);
                let _ = self.session.apply(SessionEvent::SwitchCompleted { now }, now);
                audit(
                    conn,
                    Actor::System,
                    AuditAction::SessionSwitched,
                    format!("session #{old_id} {from} → session #{new_id} {} with {backend}{gain}", target.coin),
                );
                if let Some(s) = self.smart.as_mut() {
                    s.last_switch_at = Some(now);
                    s.view.last_switch_at = Some(now);
                }
                self.notice = Some(format!("Smart Mining switched from {from} to {}{gain}.", target.coin));
            }
            Err(e) => {
                let outcome = launched.worker.stop(STOP_TIMEOUT);
                fail(self, format!("Smart Mining could not record the switch ({e}); {outcome}"));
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

fn exclusion_text(reason: &smart_mining::ExclusionReason, currency: &str) -> String {
    use smart_mining::ExclusionReason as X;
    match reason {
        X::NotEnabled => "not picked".into(),
        X::NotImplemented => "not integrated yet".into(),
        X::HardwareIncompatible => "this computer cannot mine it".into(),
        X::ExperimentalNotAllowed => "experimental: allow experimental integrations in Settings".into(),
        X::DataExpired => "live data too old".into(),
        X::PoolCoolingDown { .. } => "its pool failed recently and is cooling down".into(),
        X::ElectricityLimit { cost_per_day, limit_per_day } => {
            format!("electricity {cost_per_day:.2} {currency} a day is over your {limit_per_day:.2} limit")
        }
    }
}

fn smart_prefs(settings: &Settings, coins: &[StartInput]) -> Preferences {
    Preferences {
        enabled_coins: coins.iter().map(|c| c.coin).collect(),
        allow_experimental: settings.allow_experimental,
        max_electricity_cost_per_day: settings.max_electricity_cost_per_day,
        stop_when_unprofitable: settings.stop_when_unprofitable,
    }
}

fn switch_policy(settings: &Settings) -> SwitchPolicy {
    SwitchPolicy {
        min_improvement_fraction: settings.min_improvement_percent / 100.0,
        min_improvement_per_day: 0.0,
        min_secs_between_switches: settings.min_minutes_between_switches.saturating_mul(60),
    }
}

fn smart_view(
    coins: &[StartInput],
    result: &smart_mining::Plan,
    missing: &[(CoinId, String)],
    setups: &[CoinSetup],
    settings: &Settings,
    now: UnixSeconds,
) -> SmartView {
    SmartView {
        coins: coins.iter().map(|c| c.coin).collect(),
        evaluated_at: Some(now),
        next_evaluation_at: Some(now + SMART_EVAL_SECS),
        last_switch_at: None,
        decision: Some(describe_decision(&result.decision, &settings.currency)),
        ranking: result
            .ranking
            .eligible
            .iter()
            .map(|e| SmartRow {
                coin: e.coin,
                gross_per_day: e.gross_revenue_per_day,
                electricity_per_day: e.electricity_cost_per_day,
                net_per_day: e.net_profit_per_day,
                hashrate_measured: setups
                    .iter()
                    .any(|s| s.coin == e.coin && s.hashrate_source == HashrateSource::Measured),
            })
            .collect(),
        missing: missing
            .iter()
            .map(|(coin, reason)| SmartMissing { coin: *coin, reason: reason.clone() })
            .chain(result.ranking.excluded.iter().map(|x| SmartMissing {
                coin: x.coin,
                reason: exclusion_text(&x.reason, &settings.currency),
            }))
            .collect(),
    }
}

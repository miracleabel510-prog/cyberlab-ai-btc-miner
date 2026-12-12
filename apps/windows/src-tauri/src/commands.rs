//! Tauri commands: the only API the UI can call.
//!
//! Commands that may block (process control, hashing, hardware queries)
//! are `async` so they run off the UI thread.

use crate::controller::{SmartStartInput, StartInput, StatusView};
use crate::db::{self, AuditRow, PoolRecord, SessionRecord, WalletRecord};
use crate::settings::Settings;
use crate::state::{lock, AppState};
use algorithm_registry::{CoinProfile, SupportStatus};
use hardware_manager::DetectionReport;
use mining_core::{now_unix, BackendKind, CoinId};
use pool_manager::{PoolEndpoint, ValidationOptions};
use profitability_engine::{
    break_even_hashrate, estimate, CostInputs, FreshnessPolicy, HardwareProfile, HashrateSource, MarketSnapshot,
    ProfitEstimate,
};
use security_manager::{Actor, AuditAction, AuditEvent};
use serde::{Deserialize, Serialize};
use performance_monitor::guards;
use session_manager::{PauseReason, StopReason};
use smart_mining::{decide, rank, Candidate, Decision, MiningContext, Preferences, Ranking, SwitchPolicy};
use std::path::PathBuf;
use tauri::State;

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn audit(conn: &rusqlite::Connection, action: AuditAction, detail: impl Into<String>) {
    let _ = db::audit(conn, &AuditEvent::new(now_unix(), Actor::User, action, detail));
}

// ---------------------------------------------------------------- overview

#[derive(Serialize)]
pub struct Overview {
    app_version: &'static str,
    settings: Settings,
    hardware: Option<DetectionReport>,
    status: StatusView,
    log_path: String,
    update: Option<crate::updates::UpdateInfo>,
}

#[tauri::command]
pub fn get_overview(state: State<'_, AppState>) -> CmdResult<Overview> {
    let controller = lock(&state.controller);
    let conn = lock(&state.db);
    let settings = db::load_settings(&conn).map_err(err)?;
    let hardware = lock(&state.hardware).clone();
    Ok(Overview {
        app_version: env!("CARGO_PKG_VERSION"),
        settings,
        hardware,
        status: controller.status(),
        log_path: state.log.path().display().to_string(),
        update: lock(&state.update).clone(),
    })
}

// ---------------------------------------------------------- coins/hardware

#[derive(Serialize)]
pub struct CoinView {
    #[serde(flatten)]
    profile: CoinProfile,
    algorithm_name: &'static str,
    hashrate_unit: &'static str,
    status_here: SupportStatus,
    status_label: &'static str,
    runnable: bool,
    /// The backend that would mine it on this computer.
    backend_here: Option<BackendKind>,
    dev_fee_percent: Option<f64>,
}

#[tauri::command]
pub async fn list_coins(state: State<'_, AppState>) -> CmdResult<Vec<CoinView>> {
    let settings = db::load_settings(&lock(&state.db)).map_err(err)?;
    let hardware = state.hardware_report();
    let classes = hardware.compute_classes();
    Ok(algorithm_registry::coins()
        .iter()
        .map(|p| {
            let status = p.best_support_on(&classes);
            let algo = algorithm_registry::algorithm(p.algorithm);
            let backend_here = crate::controller::preferred_backend(&hardware, p.coin);
            CoinView {
                backend_here,
                dev_fee_percent: backend_here.map(|b| b.dev_fee_percent(p.algorithm)),
                profile: *p,
                algorithm_name: algo.name,
                hashrate_unit: algo.hashrate_unit,
                status_here: status,
                status_label: status.label(),
                runnable: status.is_runnable(settings.allow_experimental),
            }
        })
        .collect())
}

#[tauri::command]
pub async fn detect_hardware(state: State<'_, AppState>) -> CmdResult<DetectionReport> {
    let report = tauri::async_runtime::spawn_blocking(hardware_manager::detect)
        .await
        .map_err(err)?;
    *lock(&state.hardware) = Some(report.clone());
    let conn = lock(&state.db);
    let _ = db::record_hardware(&conn, &report, now_unix());
    let _ = db::audit(
        &conn,
        &AuditEvent::new(
            now_unix(),
            Actor::System,
            AuditAction::HardwareScanned,
            format!("{} device(s)", report.devices.len()),
        ),
    );
    Ok(report)
}

// ---------------------------------------------------------------- settings

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    db::load_settings(&lock(&state.db)).map_err(err)
}

#[tauri::command]
pub fn save_settings(state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    settings.validate()?;
    let conn = lock(&state.db);
    let current = db::load_settings(&conn).map_err(err)?;
    // Backend paths change only through the inspect-and-trust flow.
    let settings = Settings {
        xmrig_path: current.xmrig_path.clone(),
        trex_path: current.trex_path.clone(),
        teamredminer_path: current.teamredminer_path.clone(),
        ..settings
    };
    db::save_settings(&conn, &settings, now_unix()).map_err(err)?;
    audit(
        &conn,
        AuditAction::SettingsChanged,
        format!(
            "electricity {} {}/kWh, CPU {}%, GPU {} W, experimental {}",
            settings.electricity_price_per_kwh,
            settings.currency,
            settings.cpu_threads_percent,
            settings.gpu_power_watts,
            settings.allow_experimental
        ),
    );
    Ok(settings)
}

// ------------------------------------------------------------------- pools

#[derive(Deserialize)]
pub struct PoolInput {
    id: Option<i64>,
    coin: CoinId,
    label: String,
    url: String,
    worker_name: String,
    priority: i64,
    pool_fee_percent: f64,
    allow_private_host: bool,
    /// None keeps the stored password, "" removes it, anything else is
    /// encrypted with Windows DPAPI and stored.
    #[serde(default)]
    password: Option<String>,
}

fn check_pool_password(pw: &str) -> CmdResult<()> {
    if pw.chars().count() > 128 {
        return Err("the pool password can be at most 128 characters".into());
    }
    if pw.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("the pool password cannot contain spaces or control characters".into());
    }
    Ok(())
}

#[tauri::command]
pub fn list_pools(state: State<'_, AppState>) -> CmdResult<Vec<PoolRecord>> {
    db::list_pools(&lock(&state.db)).map_err(err)
}

#[tauri::command]
pub fn save_pool(state: State<'_, AppState>, input: PoolInput) -> CmdResult<Vec<PoolRecord>> {
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > 60 {
        return Err("give the pool a name of up to 60 characters".into());
    }
    let endpoint = PoolEndpoint::parse(
        &input.url,
        &ValidationOptions {
            allow_private_hosts: input.allow_private_host,
        },
    )
    .map_err(err)?;
    let worker = input.worker_name.trim();
    pool_manager::validate_worker_name(worker)?;
    if !(input.pool_fee_percent.is_finite() && (0.0..100.0).contains(&input.pool_fee_percent)) {
        return Err("pool fee must be between 0% and 100%".into());
    }
    // Encrypt before touching the database, so a failure stores nothing.
    let encrypted = match input.password.as_deref() {
        None => None,
        Some("") => Some(None),
        Some(pw) => {
            check_pool_password(pw)?;
            Some(Some(security_manager::dpapi::protect_str(pw).map_err(err)?))
        }
    };
    let conn = lock(&state.db);
    let id = db::save_pool(
        &conn,
        input.id,
        input.coin,
        label,
        &endpoint.to_url(),
        worker,
        input.priority,
        input.pool_fee_percent,
        input.allow_private_host,
        now_unix(),
    )
    .map_err(err)?;
    let password_note = match &encrypted {
        Some(Some(blob)) => {
            db::set_pool_password(&conn, id, Some(blob)).map_err(err)?;
            ", password stored encrypted"
        }
        Some(None) => {
            db::set_pool_password(&conn, id, None).map_err(err)?;
            ", password removed"
        }
        None => "",
    };
    audit(
        &conn,
        AuditAction::PoolSaved,
        format!("pool #{id} {} {}{password_note}", input.coin, endpoint.to_url()),
    );
    db::list_pools(&conn).map_err(err)
}

#[tauri::command]
pub fn delete_pool(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<PoolRecord>> {
    let conn = lock(&state.db);
    db::delete_pool(&conn, id).map_err(err)?;
    audit(&conn, AuditAction::PoolDeleted, format!("pool #{id}"));
    db::list_pools(&conn).map_err(err)
}

// ----------------------------------------------------------------- wallets

#[derive(Deserialize)]
pub struct WalletInput {
    coin: CoinId,
    label: String,
    address: String,
}

#[tauri::command]
pub fn list_wallets(state: State<'_, AppState>) -> CmdResult<Vec<WalletRecord>> {
    db::list_wallets(&lock(&state.db)).map_err(err)
}

#[tauri::command]
pub fn save_wallet(state: State<'_, AppState>, input: WalletInput) -> CmdResult<Vec<WalletRecord>> {
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > 60 {
        return Err("give the address a name of up to 60 characters".into());
    }
    // Refuses seed phrases and private keys before anything is stored.
    let kind = wallet_manager::validate_payout_address(input.coin, &input.address).map_err(err)?;
    let address = input.address.trim();
    let conn = lock(&state.db);
    let id = db::insert_wallet(&conn, input.coin, label, address, kind.label(), now_unix()).map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            "this payout address is already saved".to_string()
        } else {
            e.to_string()
        }
    })?;
    audit(&conn, AuditAction::WalletSaved, format!("payout #{id} {} {address}", input.coin));
    db::list_wallets(&conn).map_err(err)
}

#[tauri::command]
pub fn delete_wallet(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<WalletRecord>> {
    let conn = lock(&state.db);
    db::delete_wallet(&conn, id).map_err(err)?;
    audit(&conn, AuditAction::WalletDeleted, format!("payout #{id}"));
    db::list_wallets(&conn).map_err(err)
}

// ---------------------------------------------------------------- backends

#[derive(Serialize)]
pub struct BackendInspection {
    backend: BackendKind,
    path: String,
    file_name: String,
    sha256: String,
    size_bytes: u64,
    trusted: bool,
    /// The file name looks like the backend chosen (a hint, not a check).
    looks_like_expected: bool,
}

fn checked_backend_path(path: &str) -> CmdResult<(PathBuf, u64)> {
    let p = PathBuf::from(path.trim());
    if !p.is_absolute() {
        return Err("enter the full path to the miner executable".into());
    }
    let meta = std::fs::metadata(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("that path is not a program file".into());
    }
    if cfg!(windows)
        && !p
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Err("the miner must be an .exe file".into());
    }
    Ok((p, meta.len()))
}

fn name_matches(backend: BackendKind, file_name: &str) -> bool {
    let n = file_name.to_ascii_lowercase();
    match backend {
        BackendKind::Xmrig => n.starts_with("xmrig"),
        BackendKind::Trex => n.starts_with("t-rex") || n.starts_with("trex"),
        BackendKind::Teamredminer => n.starts_with("teamredminer"),
    }
}

#[tauri::command]
pub async fn inspect_backend(
    state: State<'_, AppState>,
    path: String,
    backend: Option<BackendKind>,
) -> CmdResult<BackendInspection> {
    let backend = backend.unwrap_or(BackendKind::Xmrig);
    let (p, size) = checked_backend_path(&path)?;
    let sha256 = mining_orchestrator::sha256_file(&p).map_err(err)?;
    let path_str = p.display().to_string();
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let trusted = db::find_trusted_backend(&lock(&state.db), backend.id(), &path_str)
        .map_err(err)?
        .is_some_and(|r| r.sha256 == sha256);
    Ok(BackendInspection {
        backend,
        looks_like_expected: name_matches(backend, &file_name),
        path: path_str,
        file_name,
        sha256,
        size_bytes: size,
        trusted,
    })
}

/// Trust exactly the file the user inspected: the hash they confirmed
/// must still match.
#[tauri::command]
pub async fn trust_backend(
    state: State<'_, AppState>,
    path: String,
    sha256: String,
    backend: Option<BackendKind>,
) -> CmdResult<Settings> {
    let backend = backend.unwrap_or(BackendKind::Xmrig);
    let (p, size) = checked_backend_path(&path)?;
    let actual = mining_orchestrator::sha256_file(&p).map_err(err)?;
    if actual != sha256.trim().to_ascii_lowercase() {
        return Err("the file changed after you inspected it; inspect it again".into());
    }
    let path_str = p.display().to_string();
    let conn = lock(&state.db);
    db::trust_backend(&conn, backend.id(), &path_str, &actual, size, now_unix()).map_err(err)?;
    let mut settings = db::load_settings(&conn).map_err(err)?;
    settings.set_backend_path(backend, Some(path_str.clone()));
    db::save_settings(&conn, &settings, now_unix()).map_err(err)?;
    audit(&conn, AuditAction::BackendTrusted, format!("{backend} {path_str} sha256 {actual}"));
    Ok(settings)
}

/// Stop using a backend. The trust record stays in the audit history.
#[tauri::command]
pub fn forget_backend(state: State<'_, AppState>, backend: BackendKind) -> CmdResult<Settings> {
    let conn = lock(&state.db);
    let mut settings = db::load_settings(&conn).map_err(err)?;
    settings.set_backend_path(backend, None);
    db::save_settings(&conn, &settings, now_unix()).map_err(err)?;
    audit(&conn, AuditAction::SettingsChanged, format!("{backend} executable removed from Settings"));
    Ok(settings)
}

// ---------------------------------------------------------------- sessions

#[tauri::command]
pub async fn start_session(state: State<'_, AppState>, input: StartInput) -> CmdResult<StatusView> {
    let readings = hardware_manager::read_system();
    let mut controller = lock(&state.controller);
    let conn = lock(&state.db);
    let settings = db::load_settings(&conn).map_err(err)?;
    let hardware = state.hardware_report();
    let result = controller.start(&conn, &settings, &hardware, &readings, input);
    match &result {
        Ok(s) => state.log.info(&format!("session started: {}", s.label)),
        Err(e) => state.log.warn(&format!("start rejected: {e}")),
    }
    result
}

/// Start Smart Mining over the coins the user picked. Fetches live data
/// first if the cached figures are older than 15 minutes.
#[tauri::command]
pub async fn start_smart_session(state: State<'_, AppState>, input: SmartStartInput) -> CmdResult<StatusView> {
    let currency = db::load_settings(&lock(&state.db)).map_err(err)?.currency;
    let stale = lock(&state.market)
        .0
        .as_ref()
        .map_or(true, |r| r.currency != currency || now_unix().saturating_sub(r.fetched_at) > 15 * 60);
    if stale {
        let state_ref: &AppState = &state;
        state_ref.refresh_market(&currency);
    }
    let report = lock(&state.market).0.clone();
    let readings = hardware_manager::read_system();
    let mut controller = lock(&state.controller);
    let conn = lock(&state.db);
    let settings = db::load_settings(&conn).map_err(err)?;
    let hardware = state.hardware_report();
    let result = controller.start_smart(&conn, &settings, &hardware, &readings, report.as_ref(), input);
    match &result {
        Ok(s) => state.log.info(&format!("smart session started: {}", s.label)),
        Err(e) => state.log.warn(&format!("smart start rejected: {e}")),
    }
    result
}

#[derive(Serialize)]
pub struct MeasuredHashrate {
    coin: CoinId,
    hashrate: f64,
    samples: i64,
}

/// Average hashrate this computer has achieved per coin over 30 days.
#[tauri::command]
pub fn measured_hashrates(state: State<'_, AppState>) -> CmdResult<Vec<MeasuredHashrate>> {
    let conn = lock(&state.db);
    let since = now_unix().saturating_sub(30 * 24 * 3600);
    let mut out = Vec::new();
    for coin in CoinId::ALL {
        if let Some((hashrate, samples)) = db::measured_hashrate(&conn, coin, since).map_err(err)? {
            out.push(MeasuredHashrate { coin, hashrate, samples });
        }
    }
    Ok(out)
}

/// Ask GitHub whether a newer release exists. Never downloads anything.
#[tauri::command]
pub async fn check_for_updates(state: State<'_, AppState>) -> CmdResult<crate::updates::UpdateInfo> {
    let info = tauri::async_runtime::spawn_blocking(|| crate::updates::check(now_unix()))
        .await
        .map_err(err)?;
    *lock(&state.update) = Some(info.clone());
    Ok(info)
}

#[tauri::command]
pub fn open_release_page(url: String) -> CmdResult<()> {
    crate::updates::open_release_page(&url)
}

#[tauri::command]
pub async fn pause_session(state: State<'_, AppState>) -> CmdResult<StatusView> {
    let mut controller = lock(&state.controller);
    let conn = lock(&state.db);
    controller.pause(&conn, PauseReason::User)
}

#[tauri::command]
pub async fn resume_session(state: State<'_, AppState>) -> CmdResult<StatusView> {
    let readings = hardware_manager::read_system();
    let mut controller = lock(&state.controller);
    let conn = lock(&state.db);
    let settings = db::load_settings(&conn).map_err(err)?;
    let hardware = state.hardware_report();
    controller.resume(&conn, &settings, &hardware, &readings)
}

#[tauri::command]
pub async fn stop_session(state: State<'_, AppState>) -> CmdResult<StatusView> {
    let mut controller = lock(&state.controller);
    let conn = lock(&state.db);
    let result = controller.stop(&conn, StopReason::UserRequested, Actor::User);
    if let Err(e) = &result {
        state.log.error(e);
    }
    result
}

/// The background monitor keeps the status current; this only reads it.
#[tauri::command]
pub fn get_status(state: State<'_, AppState>) -> CmdResult<StatusView> {
    Ok(lock(&state.controller).status())
}

// ------------------------------------------------------- system and market

#[derive(Serialize)]
pub struct SystemView {
    readings: hardware_manager::SystemReadings,
    required_free_mb: u64,
    /// Free memory a GPU miner needs (its data set lives on the card).
    gpu_required_free_mb: u64,
    randomx_mode: guards::RandomxMode,
    blockers: Vec<String>,
}

#[tauri::command]
pub fn get_system(state: State<'_, AppState>) -> CmdResult<SystemView> {
    let readings = hardware_manager::read_system();
    let settings = db::load_settings(&lock(&state.db)).map_err(err)?;
    let g = settings.guard_settings();
    Ok(SystemView {
        blockers: guards::start_blockers(&readings, &g),
        readings,
        required_free_mb: g.required_free_mb,
        gpu_required_free_mb: crate::settings::GPU_REQUIRED_FREE_MB,
        randomx_mode: settings.randomx_mode,
    })
}

/// Live prices and network data. Served from a cache younger than five
/// minutes (one minute with `force`) to respect the sources' rate limits.
#[tauri::command]
pub async fn fetch_market_data(state: State<'_, AppState>, force: bool) -> CmdResult<market_data::MarketReport> {
    let currency = db::load_settings(&lock(&state.db)).map_err(err)?.currency;
    let max_age = if force { 60 } else { 5 * 60 };
    let cached = lock(&state.market)
        .0
        .clone()
        .filter(|r| r.currency == currency && now_unix().saturating_sub(r.fetched_at) < max_age);
    if let Some(report) = cached {
        return Ok(report);
    }
    let state_ref: &AppState = &state;
    // Blocking HTTP on a runtime worker is acceptable here: a handful of
    // requests with a 12-second timeout, started by a button press.
    Ok(state_ref.refresh_market(&currency))
}

#[tauri::command]
pub fn dismiss_notice(state: State<'_, AppState>) -> CmdResult<StatusView> {
    let mut controller = lock(&state.controller);
    controller.dismiss_notice();
    Ok(controller.status())
}

#[tauri::command]
pub fn list_sessions(state: State<'_, AppState>, limit: u32) -> CmdResult<Vec<SessionRecord>> {
    db::list_sessions(&lock(&state.db), limit.min(500)).map_err(err)
}

#[tauri::command]
pub fn list_audit(state: State<'_, AppState>, limit: u32) -> CmdResult<Vec<AuditRow>> {
    db::list_audit(&lock(&state.db), limit.min(1000)).map_err(err)
}

// ----------------------------------------------------------- profitability

#[derive(Deserialize)]
pub struct CalcInput {
    coin: CoinId,
    hashrate: f64,
    power_watts: f64,
    hashrate_measured: bool,
    network_hashrate: f64,
    block_reward: f64,
    block_time_secs: f64,
    price: f64,
    pool_fee_percent: f64,
    data_age_minutes: f64,
    source: String,
}

#[derive(Serialize)]
pub struct CalcRow {
    coin: CoinId,
    status: SupportStatus,
    estimate: Option<ProfitEstimate>,
    break_even_hashrate: Option<f64>,
    error: Option<String>,
}

#[derive(Serialize)]
pub struct CalcResult {
    currency: String,
    rows: Vec<CalcRow>,
    ranking: Ranking,
    decision: Decision,
    policy: SwitchPolicy,
}

#[tauri::command]
pub async fn estimate_profitability(state: State<'_, AppState>, inputs: Vec<CalcInput>) -> CmdResult<CalcResult> {
    if inputs.len() > 16 {
        return Err("too many rows".into());
    }
    let controller = lock(&state.controller);
    let conn = lock(&state.db);
    let settings = db::load_settings(&conn).map_err(err)?;
    let classes = state.hardware_report().compute_classes();
    let now = now_unix();

    let mut rows = Vec::new();
    let mut candidates = Vec::new();
    for input in &inputs {
        let age_secs = (input.data_age_minutes.clamp(0.0, 10_000.0) * 60.0) as u64;
        let source: String = input.source.trim().chars().take(60).collect();
        let snapshot = MarketSnapshot {
            coin: input.coin,
            network_hashrate: input.network_hashrate,
            block_reward: input.block_reward,
            block_time_secs: input.block_time_secs,
            price: input.price,
            fetched_at: now.saturating_sub(age_secs),
            source: if source.is_empty() { "manual entry".into() } else { source },
        };
        let hardware = HardwareProfile {
            hashrate: input.hashrate,
            power_watts: input.power_watts,
            hashrate_source: if input.hashrate_measured {
                HashrateSource::Measured
            } else {
                HashrateSource::Estimated
            },
        };
        let costs = CostInputs {
            electricity_price_per_kwh: settings.electricity_price_per_kwh,
            pool_fee_fraction: input.pool_fee_percent / 100.0,
            other_costs_per_day: 0.0,
        };
        let status = algorithm_registry::coin(input.coin).best_support_on(&classes);
        match estimate(&snapshot, &hardware, &costs, &FreshnessPolicy::default(), now) {
            Ok(e) => {
                let _ = db::record_profitability(&conn, &snapshot, &hardware, &costs, &e, &settings.currency, now);
                candidates.push(Candidate {
                    estimate: e.clone(),
                    status,
                    pool_cooldown_until: None,
                });
                rows.push(CalcRow {
                    coin: input.coin,
                    status,
                    estimate: Some(e),
                    break_even_hashrate: break_even_hashrate(&snapshot, hardware.power_watts, &costs),
                    error: None,
                });
            }
            Err(e) => rows.push(CalcRow {
                coin: input.coin,
                status,
                estimate: None,
                break_even_hashrate: None,
                error: Some(e.to_string()),
            }),
        }
    }

    let prefs = Preferences {
        enabled_coins: CoinId::ALL.to_vec(),
        allow_experimental: settings.allow_experimental,
        max_electricity_cost_per_day: settings.max_electricity_cost_per_day,
        stop_when_unprofitable: settings.stop_when_unprofitable,
    };
    let policy = SwitchPolicy {
        min_improvement_fraction: settings.min_improvement_percent / 100.0,
        min_improvement_per_day: 0.0,
        min_secs_between_switches: settings.min_minutes_between_switches.saturating_mul(60),
    };
    let ranking = rank(&candidates, &prefs, now);
    let context = MiningContext {
        current: controller.current_coin(),
        ..MiningContext::default()
    };
    let decision = decide(&ranking, &context, &policy, &prefs, now);

    Ok(CalcResult {
        currency: settings.currency,
        rows,
        ranking,
        decision,
        policy,
    })
}

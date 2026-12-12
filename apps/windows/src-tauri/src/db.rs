//! SQLite persistence. All SQL lives here.

use crate::settings::Settings;
use algorithm_registry::SupportStatus;
use hardware_manager::DetectionReport;
use mining_core::{CoinId, ComputeClass, UnixSeconds};
use profitability_engine::{CostInputs, HardwareProfile, MarketSnapshot, ProfitEstimate};
use rusqlite::{params, Connection, OptionalExtension};
use security_manager::AuditEvent;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

/// Migrations in order. `PRAGMA user_version` records how many ran.
const MIGRATIONS: &[&str] = &[
    include_str!("../../../../database/migrations/0001_init.sql"),
    include_str!("../../../../database/migrations/0002_asics.sql"),
    include_str!("../../../../database/migrations/0003_gpu_and_secrets.sql"),
];

pub type DbResult<T> = rusqlite::Result<T>;

fn ts(t: UnixSeconds) -> i64 {
    i64::try_from(t).unwrap_or(i64::MAX)
}

fn conversion_error(message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, message.into())
}

fn coin_from(ticker: String) -> DbResult<CoinId> {
    CoinId::from_ticker(&ticker).ok_or_else(|| conversion_error(format!("unknown coin {ticker}")))
}

pub fn open(path: &Path) -> DbResult<Connection> {
    let conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    conn.execute_batch("PRAGMA foreign_keys = ON;")?;
    let _mode: String = conn.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> DbResult<()> {
    let applied: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = index as i64 + 1;
        if applied < version {
            let tx = conn.unchecked_transaction()?;
            tx.execute_batch(sql)?;
            tx.execute_batch(&format!("PRAGMA user_version = {version};"))?;
            tx.commit()?;
        }
    }
    Ok(())
}

pub fn status_str(status: SupportStatus) -> &'static str {
    match status {
        SupportStatus::SupportedTested => "supported_tested",
        SupportStatus::SupportedExperimental => "supported_experimental",
        SupportStatus::HardwareIncompatible => "hardware_incompatible",
        SupportStatus::NotYetImplemented => "not_yet_implemented",
    }
}

/// Copy the in-code registry into the database. Keeps the user's
/// `enabled` flag.
pub fn sync_registry(conn: &Connection, now: UnixSeconds) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for a in algorithm_registry::algorithms() {
        tx.execute(
            "INSERT INTO algorithms (id, name, hashrate_unit) VALUES (?1, ?2, ?3)
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, hashrate_unit = excluded.hashrate_unit",
            params![a.algorithm.id(), a.name, a.hashrate_unit],
        )?;
    }
    for c in algorithm_registry::coins() {
        tx.execute(
            "INSERT INTO coins (ticker, name, algorithm_id, target_block_time_secs, integration_status, synced_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(ticker) DO UPDATE SET
                name = excluded.name,
                algorithm_id = excluded.algorithm_id,
                target_block_time_secs = excluded.target_block_time_secs,
                integration_status = excluded.integration_status,
                synced_at = excluded.synced_at",
            params![
                c.coin.ticker(),
                c.name,
                c.algorithm.id(),
                c.target_block_time_secs,
                status_str(c.integration),
                ts(now)
            ],
        )?;
    }
    tx.commit()
}

/// A session left open by a crash or power loss.
#[derive(Debug, Clone, Serialize)]
pub struct RecoveredSession {
    pub id: i64,
    pub worker_pid: Option<i64>,
}

/// Close sessions that were still open when the app last exited.
pub fn recover_dangling_sessions(conn: &Connection, now: UnixSeconds) -> DbResult<Vec<RecoveredSession>> {
    let mut stmt = conn.prepare("SELECT id, worker_pid FROM mining_sessions WHERE ended_at IS NULL")?;
    let open: Vec<RecoveredSession> = stmt
        .query_map([], |r| {
            Ok(RecoveredSession {
                id: r.get(0)?,
                worker_pid: r.get(1)?,
            })
        })?
        .collect::<DbResult<_>>()?;
    conn.execute(
        "UPDATE mining_sessions
            SET ended_at = MAX(started_at, ?1), end_state = 'failed',
                end_reason = 'application exited unexpectedly'
          WHERE ended_at IS NULL",
        params![ts(now)],
    )?;
    Ok(open)
}

// ---------------------------------------------------------------- settings

pub fn load_settings(conn: &Connection) -> DbResult<Settings> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM app_settings WHERE key = 'settings'", [], |r| r.get(0))
        .optional()?;
    Ok(raw
        .and_then(|json| serde_json::from_str::<Settings>(&json).ok())
        .filter(|s| s.validate().is_ok())
        .unwrap_or_default())
}

pub fn save_settings(conn: &Connection, settings: &Settings, now: UnixSeconds) -> DbResult<()> {
    let json = serde_json::to_string(settings).map_err(|e| conversion_error(e.to_string()))?;
    conn.execute(
        "INSERT INTO app_settings (key, value, updated_at) VALUES ('settings', ?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        params![json, ts(now)],
    )?;
    Ok(())
}

// ------------------------------------------------------------------- audit

pub fn audit(conn: &Connection, event: &AuditEvent) -> DbResult<()> {
    conn.execute(
        "INSERT INTO audit_logs (at, actor, action, detail) VALUES (?1, ?2, ?3, ?4)",
        params![ts(event.at), event.actor.as_str(), event.action.as_str(), event.detail],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct AuditRow {
    pub at: i64,
    pub actor: String,
    pub action: String,
    pub detail: String,
}

pub fn list_audit(conn: &Connection, limit: u32) -> DbResult<Vec<AuditRow>> {
    let mut stmt = conn.prepare("SELECT at, actor, action, detail FROM audit_logs ORDER BY id DESC LIMIT ?1")?;
    let rows = stmt.query_map(params![limit], |r| {
        Ok(AuditRow {
            at: r.get(0)?,
            actor: r.get(1)?,
            action: r.get(2)?,
            detail: r.get(3)?,
        })
    })?;
    rows.collect()
}

// ---------------------------------------------------------------- hardware

pub fn record_hardware(conn: &Connection, report: &DetectionReport, now: UnixSeconds) -> DbResult<()> {
    let tx = conn.unchecked_transaction()?;
    for d in &report.devices {
        let class = match d.compute {
            ComputeClass::Cpu => "cpu",
            ComputeClass::Gpu => "gpu",
            ComputeClass::Asic => "asic",
        };
        tx.execute(
            "INSERT INTO hardware_devices
                (device_key, compute_class, vendor, name, threads, memory_mb, driver, first_seen_at, last_seen_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
             ON CONFLICT(device_key, name) DO UPDATE SET
                threads = excluded.threads, memory_mb = excluded.memory_mb,
                driver = excluded.driver, last_seen_at = excluded.last_seen_at",
            params![
                d.id,
                class,
                d.vendor,
                d.name,
                d.threads,
                d.memory_mb.map(|m| m as i64),
                d.driver,
                ts(now)
            ],
        )?;
    }
    tx.commit()
}

// ------------------------------------------------------------------- pools

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PoolRecord {
    pub id: i64,
    pub coin: CoinId,
    pub label: String,
    pub url: String,
    pub worker_name: String,
    pub priority: i64,
    pub pool_fee_percent: f64,
    pub allow_private_host: bool,
    pub consecutive_failures: i64,
    pub cooldown_until: Option<i64>,
    /// A DPAPI-encrypted password is stored. The password itself is never
    /// sent to the UI.
    pub has_password: bool,
}

const POOL_COLUMNS: &str = "id, coin, label, url, worker_name, priority, pool_fee_percent, \
                            allow_private_host, consecutive_failures, cooldown_until, \
                            password_dpapi IS NOT NULL";

fn pool_from_row(r: &rusqlite::Row<'_>) -> DbResult<PoolRecord> {
    Ok(PoolRecord {
        id: r.get(0)?,
        coin: coin_from(r.get(1)?)?,
        label: r.get(2)?,
        url: r.get(3)?,
        worker_name: r.get(4)?,
        priority: r.get(5)?,
        pool_fee_percent: r.get(6)?,
        allow_private_host: r.get(7)?,
        consecutive_failures: r.get(8)?,
        cooldown_until: r.get(9)?,
        has_password: r.get(10)?,
    })
}

pub fn list_pools(conn: &Connection) -> DbResult<Vec<PoolRecord>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {POOL_COLUMNS} FROM mining_pools ORDER BY coin, priority, id"
    ))?;
    let rows = stmt.query_map([], pool_from_row)?;
    rows.collect()
}

pub fn get_pool(conn: &Connection, id: i64) -> DbResult<Option<PoolRecord>> {
    conn.query_row(
        &format!("SELECT {POOL_COLUMNS} FROM mining_pools WHERE id = ?1"),
        params![id],
        pool_from_row,
    )
    .optional()
}

/// Insert (id = None) or update a validated pool. Returns its id.
#[allow(clippy::too_many_arguments)]
pub fn save_pool(
    conn: &Connection,
    id: Option<i64>,
    coin: CoinId,
    label: &str,
    url: &str,
    worker: &str,
    priority: i64,
    fee_percent: f64,
    allow_private_host: bool,
    now: UnixSeconds,
) -> DbResult<i64> {
    match id {
        Some(id) => {
            conn.execute(
                "UPDATE mining_pools SET coin = ?1, label = ?2, url = ?3, worker_name = ?4, priority = ?5,
                        pool_fee_percent = ?6, allow_private_host = ?7, updated_at = ?8,
                        consecutive_failures = 0, cooldown_until = NULL
                  WHERE id = ?9",
                params![coin.ticker(), label, url, worker, priority, fee_percent, allow_private_host, ts(now), id],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO mining_pools
                    (coin, label, url, worker_name, priority, pool_fee_percent, allow_private_host, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                params![coin.ticker(), label, url, worker, priority, fee_percent, allow_private_host, ts(now)],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// Store (Some) or clear (None) a pool's DPAPI-encrypted password.
pub fn set_pool_password(conn: &Connection, id: i64, encrypted: Option<&[u8]>) -> DbResult<()> {
    conn.execute(
        "UPDATE mining_pools SET password_dpapi = ?1 WHERE id = ?2",
        params![encrypted, id],
    )?;
    Ok(())
}

/// The encrypted password, if one is stored.
pub fn pool_password(conn: &Connection, id: i64) -> DbResult<Option<Vec<u8>>> {
    conn.query_row(
        "SELECT password_dpapi FROM mining_pools WHERE id = ?1",
        params![id],
        |r| -> DbResult<Option<Vec<u8>>> { r.get(0) },
    )
    .optional()
    .map(Option::flatten)
}

pub fn delete_pool(conn: &Connection, id: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM mining_pools WHERE id = ?1", params![id])
}

pub fn record_pool_failure(conn: &Connection, id: i64, failures: i64, cooldown_until: UnixSeconds) -> DbResult<()> {
    conn.execute(
        "UPDATE mining_pools SET consecutive_failures = ?1, cooldown_until = ?2 WHERE id = ?3",
        params![failures, ts(cooldown_until), id],
    )?;
    Ok(())
}

pub fn record_pool_success(conn: &Connection, id: i64) -> DbResult<()> {
    conn.execute(
        "UPDATE mining_pools SET consecutive_failures = 0, cooldown_until = NULL WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

// ----------------------------------------------------------------- wallets

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalletRecord {
    pub id: i64,
    pub coin: CoinId,
    pub label: String,
    pub address: String,
    pub address_kind: String,
    pub created_at: i64,
}

fn wallet_from_row(r: &rusqlite::Row<'_>) -> DbResult<WalletRecord> {
    Ok(WalletRecord {
        id: r.get(0)?,
        coin: coin_from(r.get(1)?)?,
        label: r.get(2)?,
        address: r.get(3)?,
        address_kind: r.get(4)?,
        created_at: r.get(5)?,
    })
}

pub fn list_wallets(conn: &Connection) -> DbResult<Vec<WalletRecord>> {
    let mut stmt = conn.prepare(
        "SELECT id, coin, label, address, address_kind, created_at FROM wallet_profiles ORDER BY coin, id",
    )?;
    let rows = stmt.query_map([], wallet_from_row)?;
    rows.collect()
}

pub fn get_wallet(conn: &Connection, id: i64) -> DbResult<Option<WalletRecord>> {
    conn.query_row(
        "SELECT id, coin, label, address, address_kind, created_at FROM wallet_profiles WHERE id = ?1",
        params![id],
        wallet_from_row,
    )
    .optional()
}

pub fn insert_wallet(
    conn: &Connection,
    coin: CoinId,
    label: &str,
    address: &str,
    kind: &str,
    now: UnixSeconds,
) -> DbResult<i64> {
    conn.execute(
        "INSERT INTO wallet_profiles (coin, label, address, address_kind, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![coin.ticker(), label, address, kind, ts(now)],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_wallet(conn: &Connection, id: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM wallet_profiles WHERE id = ?1", params![id])
}

// ---------------------------------------------------------------- backends

#[derive(Debug, Clone, Serialize)]
pub struct BackendRecord {
    pub backend: String,
    pub path: String,
    pub sha256: String,
    pub size_bytes: i64,
    pub trusted_at: i64,
}

pub fn find_trusted_backend(conn: &Connection, backend: &str, path: &str) -> DbResult<Option<BackendRecord>> {
    conn.query_row(
        "SELECT backend, path, sha256, size_bytes, trusted_at FROM backend_binaries WHERE backend = ?1 AND path = ?2",
        params![backend, path],
        |r| {
            Ok(BackendRecord {
                backend: r.get(0)?,
                path: r.get(1)?,
                sha256: r.get(2)?,
                size_bytes: r.get(3)?,
                trusted_at: r.get(4)?,
            })
        },
    )
    .optional()
}

pub fn trust_backend(
    conn: &Connection,
    backend: &str,
    path: &str,
    sha256: &str,
    size_bytes: u64,
    now: UnixSeconds,
) -> DbResult<()> {
    conn.execute(
        "INSERT INTO backend_binaries (backend, path, sha256, size_bytes, trusted_at) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(backend, path) DO UPDATE SET
            sha256 = excluded.sha256, size_bytes = excluded.size_bytes, trusted_at = excluded.trusted_at",
        params![backend, path, sha256, size_bytes as i64, ts(now)],
    )?;
    Ok(())
}

// ---------------------------------------------------------------- sessions

#[allow(clippy::too_many_arguments)]
pub fn insert_session(
    conn: &Connection,
    coin: CoinId,
    mode: &str,
    pool_id: i64,
    wallet_id: i64,
    pool_url: &str,
    backend: &str,
    backend_sha256: &str,
    worker_pid: u32,
    now: UnixSeconds,
) -> DbResult<i64> {
    conn.execute(
        "INSERT INTO mining_sessions
            (coin, mode, pool_id, wallet_id, pool_url, backend, backend_sha256, worker_pid, started_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![coin.ticker(), mode, pool_id, wallet_id, pool_url, backend, backend_sha256, worker_pid, ts(now)],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn set_session_worker(conn: &Connection, id: i64, pid: Option<u32>) -> DbResult<()> {
    conn.execute(
        "UPDATE mining_sessions SET worker_pid = ?1 WHERE id = ?2",
        params![pid, id],
    )?;
    Ok(())
}

pub fn close_session(conn: &Connection, id: i64, now: UnixSeconds, state: &str, reason: &str) -> DbResult<()> {
    conn.execute(
        "UPDATE mining_sessions SET ended_at = MAX(started_at, ?1), end_state = ?2, end_reason = ?3
          WHERE id = ?4 AND ended_at IS NULL",
        params![ts(now), state, reason, id],
    )?;
    Ok(())
}

pub fn record_shares(conn: &Connection, id: i64, now: UnixSeconds, accepted: u64, rejected: u64) -> DbResult<()> {
    let (a, r) = (accepted as i64, rejected as i64);
    conn.execute(
        "UPDATE mining_sessions SET shares_accepted = ?1, shares_rejected = ?2 WHERE id = ?3",
        params![a, r, id],
    )?;
    conn.execute(
        "INSERT INTO share_records (session_id, recorded_at, accepted_total, rejected_total) VALUES (?1, ?2, ?3, ?4)",
        params![id, ts(now), a, r],
    )?;
    Ok(())
}

/// One row of live readings for a session.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MetricRow {
    pub hashrate_10s: Option<f64>,
    pub hashrate_60s: Option<f64>,
    pub hashrate_15m: Option<f64>,
    pub temperature_c: Option<f64>,
    pub power_watts: Option<f64>,
}

pub fn record_metrics(conn: &Connection, id: i64, now: UnixSeconds, m: &MetricRow) -> DbResult<()> {
    conn.execute(
        "INSERT INTO performance_metrics
            (session_id, recorded_at, hashrate_10s, hashrate_60s, hashrate_15m, temperature_c, power_watts)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, ts(now), m.hashrate_10s, m.hashrate_60s, m.hashrate_15m, m.temperature_c, m.power_watts],
    )?;
    Ok(())
}

/// Average one-minute hashrate this machine achieved on a coin since
/// `since`, with the number of samples behind it.
pub fn measured_hashrate(conn: &Connection, coin: CoinId, since: UnixSeconds) -> DbResult<Option<(f64, i64)>> {
    let (avg, n): (Option<f64>, i64) = conn.query_row(
        "SELECT AVG(m.hashrate_60s), COUNT(m.hashrate_60s)
           FROM performance_metrics m JOIN mining_sessions s ON s.id = m.session_id
          WHERE s.coin = ?1 AND m.recorded_at >= ?2 AND m.hashrate_60s > 0",
        params![coin.ticker(), ts(since)],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    Ok(avg.filter(|a| a.is_finite() && *a > 0.0).map(|a| (a, n)))
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionRecord {
    pub id: i64,
    pub coin: String,
    pub mode: String,
    pub pool_url: String,
    pub backend: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub end_state: Option<String>,
    pub end_reason: Option<String>,
    pub shares_accepted: i64,
    pub shares_rejected: i64,
    pub avg_hashrate_60s: Option<f64>,
}

pub fn list_sessions(conn: &Connection, limit: u32) -> DbResult<Vec<SessionRecord>> {
    let mut stmt = conn.prepare(
        "SELECT s.id, s.coin, s.mode, s.pool_url, s.backend, s.started_at, s.ended_at, s.end_state,
                s.end_reason, s.shares_accepted, s.shares_rejected,
                (SELECT AVG(m.hashrate_60s) FROM performance_metrics m WHERE m.session_id = s.id)
           FROM mining_sessions s
          ORDER BY s.started_at DESC, s.id DESC
          LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit], |r| {
        Ok(SessionRecord {
            id: r.get(0)?,
            coin: r.get(1)?,
            mode: r.get(2)?,
            pool_url: r.get(3)?,
            backend: r.get(4)?,
            started_at: r.get(5)?,
            ended_at: r.get(6)?,
            end_state: r.get(7)?,
            end_reason: r.get(8)?,
            shares_accepted: r.get(9)?,
            shares_rejected: r.get(10)?,
            avg_hashrate_60s: r.get(11)?,
        })
    })?;
    rows.collect()
}

// -------------------------------------------------------------------- ASICs

#[derive(Debug, Clone, Serialize)]
pub struct AsicRecord {
    pub id: i64,
    pub label: String,
    pub host: String,
    pub port: u16,
    pub coin: Option<CoinId>,
    pub power_watts: Option<f64>,
    pub added_at: i64,
    pub last_seen_at: Option<i64>,
    pub last_miner: Option<String>,
}

fn asic_from_row(r: &rusqlite::Row<'_>) -> DbResult<AsicRecord> {
    let coin: Option<String> = r.get(4)?;
    let port: i64 = r.get(3)?;
    Ok(AsicRecord {
        id: r.get(0)?,
        label: r.get(1)?,
        host: r.get(2)?,
        port: u16::try_from(port).map_err(|_| conversion_error(format!("bad port {port}")))?,
        coin: coin.map(coin_from).transpose()?,
        power_watts: r.get(5)?,
        added_at: r.get(6)?,
        last_seen_at: r.get(7)?,
        last_miner: r.get(8)?,
    })
}

const ASIC_COLUMNS: &str = "id, label, host, port, coin, power_watts, added_at, last_seen_at, last_miner";

pub fn list_asics(conn: &Connection) -> DbResult<Vec<AsicRecord>> {
    let mut stmt = conn.prepare(&format!("SELECT {ASIC_COLUMNS} FROM asic_devices ORDER BY label, id"))?;
    let rows = stmt.query_map([], asic_from_row)?;
    rows.collect()
}

pub fn get_asic(conn: &Connection, id: i64) -> DbResult<Option<AsicRecord>> {
    conn.query_row(
        &format!("SELECT {ASIC_COLUMNS} FROM asic_devices WHERE id = ?1"),
        params![id],
        asic_from_row,
    )
    .optional()
}

#[allow(clippy::too_many_arguments)]
pub fn insert_asic(
    conn: &Connection,
    label: &str,
    host: &str,
    port: u16,
    coin: Option<CoinId>,
    power_watts: Option<f64>,
    miner: Option<&str>,
    now: UnixSeconds,
) -> DbResult<i64> {
    conn.execute(
        "INSERT INTO asic_devices (label, host, port, coin, power_watts, added_at, last_seen_at, last_miner)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6, ?7)",
        params![label, host, i64::from(port), coin.map(|c| c.ticker()), power_watts, ts(now), miner],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_asic(conn: &Connection, id: i64) -> DbResult<usize> {
    conn.execute("DELETE FROM asic_devices WHERE id = ?1", params![id])
}

pub fn record_asic_seen(conn: &Connection, id: i64, now: UnixSeconds, miner: Option<&str>) -> DbResult<()> {
    conn.execute(
        "UPDATE asic_devices SET last_seen_at = ?1, last_miner = COALESCE(?2, last_miner) WHERE id = ?3",
        params![ts(now), miner, id],
    )?;
    Ok(())
}

pub fn record_asic_sample(conn: &Connection, id: i64, now: UnixSeconds, s: &asic_manager::AsicStatus) -> DbResult<()> {
    conn.execute(
        "INSERT INTO asic_samples (asic_id, recorded_at, hashrate, accepted, rejected, hardware_errors, max_temp_c)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            ts(now),
            s.hashrate_now,
            s.accepted.map(|v| v as i64),
            s.rejected.map(|v| v as i64),
            s.hardware_errors.map(|v| v as i64),
            s.max_temp_c
        ],
    )?;
    Ok(())
}

// ----------------------------------------------------------- profitability

pub fn record_profitability(
    conn: &Connection,
    snapshot: &MarketSnapshot,
    hardware: &HardwareProfile,
    costs: &CostInputs,
    estimate: &ProfitEstimate,
    currency: &str,
    now: UnixSeconds,
) -> DbResult<()> {
    let freshness = match estimate.freshness {
        profitability_engine::Freshness::Fresh => "fresh",
        profitability_engine::Freshness::Stale => "stale",
        profitability_engine::Freshness::Expired => "expired",
    };
    let confidence = match estimate.confidence {
        profitability_engine::Confidence::High => "high",
        profitability_engine::Confidence::Medium => "medium",
        profitability_engine::Confidence::Low => "low",
    };
    conn.execute(
        "INSERT INTO profitability_snapshots
            (coin, recorded_at, source, currency, network_hashrate, block_reward, block_time_secs, price,
             hashrate, power_watts, electricity_price_per_kwh, pool_fee_fraction,
             coins_per_day, gross_revenue_per_day, pool_fees_per_day, electricity_cost_per_day,
             net_profit_per_day, freshness, confidence)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            snapshot.coin.ticker(),
            ts(now),
            snapshot.source,
            currency,
            snapshot.network_hashrate,
            snapshot.block_reward,
            snapshot.block_time_secs,
            snapshot.price,
            hardware.hashrate,
            hardware.power_watts,
            costs.electricity_price_per_kwh,
            costs.pool_fee_fraction,
            estimate.coins_per_day,
            estimate.gross_revenue_per_day,
            estimate.pool_fees_per_day,
            estimate.electricity_cost_per_day,
            estimate.net_profit_per_day,
            freshness,
            confidence
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap();
        migrate(&conn).unwrap();
        sync_registry(&conn, 1).unwrap();
        conn
    }

    #[test]
    fn migrations_are_idempotent() {
        let conn = memory_db();
        migrate(&conn).unwrap();
        let v: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, MIGRATIONS.len() as i64);
        let coins: i64 = conn.query_row("SELECT COUNT(*) FROM coins", [], |r| r.get(0)).unwrap();
        assert_eq!(coins, 8);
    }

    #[test]
    fn settings_round_trip() {
        let conn = memory_db();
        assert_eq!(load_settings(&conn).unwrap(), Settings::default());
        let s = Settings { currency: "NGN".into(), ..Settings::default() };
        save_settings(&conn, &s, 5).unwrap();
        assert_eq!(load_settings(&conn).unwrap(), s);
    }

    #[test]
    fn sessions_open_close_and_recover() {
        let conn = memory_db();
        let pool = save_pool(&conn, None, CoinId::Xmr, "p", "stratum+tcp://pool.example.com:3333", "rig1", 0, 1.0, false, 1).unwrap();
        let wallet = insert_wallet(&conn, CoinId::Xmr, "w", "4abc", "monero_standard", 1).unwrap();
        let id = insert_session(&conn, CoinId::Xmr, "manual", pool, wallet, "u", "xmrig", &"a".repeat(64), 42, 10).unwrap();
        record_shares(&conn, id, 20, 5, 1).unwrap();
        record_metrics(&conn, id, 20, &MetricRow { hashrate_10s: Some(1.0), hashrate_60s: Some(2.0), ..MetricRow::default() }).unwrap();

        let recovered = recover_dangling_sessions(&conn, 30).unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].worker_pid, Some(42));

        let list = list_sessions(&conn, 10).unwrap();
        assert_eq!(list[0].end_state.as_deref(), Some("failed"));
        assert_eq!(list[0].shares_accepted, 5);
        assert_eq!(list[0].avg_hashrate_60s, Some(2.0));
        assert_eq!(get_pool(&conn, pool).unwrap().unwrap().coin, CoinId::Xmr);
    }

    #[test]
    fn asics_round_trip() {
        let conn = memory_db();
        let id = insert_asic(&conn, "s9", "192.168.1.50", 4028, Some(CoinId::Btc), Some(1350.0), Some("Antminer S9"), 5).unwrap();
        record_asic_seen(&conn, id, 9, None).unwrap();
        let a = get_asic(&conn, id).unwrap().unwrap();
        assert_eq!((a.coin, a.port, a.last_seen_at), (Some(CoinId::Btc), 4028, Some(9)));
        assert_eq!(a.last_miner.as_deref(), Some("Antminer S9"));
        assert!(insert_asic(&conn, "dup", "192.168.1.50", 4028, None, None, None, 6).is_err());
        record_asic_sample(&conn, id, 10, &asic_manager::AsicStatus::default()).unwrap();
        assert_eq!(delete_asic(&conn, id).unwrap(), 1);
        assert!(list_asics(&conn).unwrap().is_empty());
    }

    #[test]
    fn pool_passwords_are_stored_encrypted_only() {
        let conn = memory_db();
        let pool = save_pool(&conn, None, CoinId::Rvn, "p", "stratum+tcp://rvn.example.com:6060", "rig1", 0, 1.0, false, 1).unwrap();
        assert!(!get_pool(&conn, pool).unwrap().unwrap().has_password);
        assert_eq!(pool_password(&conn, pool).unwrap(), None);
        set_pool_password(&conn, pool, Some(&[9, 8, 7])).unwrap();
        assert!(get_pool(&conn, pool).unwrap().unwrap().has_password);
        assert_eq!(pool_password(&conn, pool).unwrap(), Some(vec![9, 8, 7]));
        // Editing the pool keeps the password.
        save_pool(&conn, Some(pool), CoinId::Rvn, "p2", "stratum+tcp://rvn.example.com:6060", "rig1", 0, 1.0, false, 2).unwrap();
        assert!(get_pool(&conn, pool).unwrap().unwrap().has_password);
        set_pool_password(&conn, pool, None).unwrap();
        assert!(!get_pool(&conn, pool).unwrap().unwrap().has_password);
        assert_eq!(pool_password(&conn, 999).unwrap(), None);
    }

    #[test]
    fn gpu_backends_can_be_trusted() {
        let conn = memory_db();
        trust_backend(&conn, "trex", "C:/m/t-rex.exe", &"d".repeat(64), 10, 1).unwrap();
        trust_backend(&conn, "teamredminer", "C:/m/teamredminer.exe", &"e".repeat(64), 10, 1).unwrap();
        assert!(trust_backend(&conn, "lolminer", "C:/m/lolminer.exe", &"f".repeat(64), 10, 1).is_err());
        assert_eq!(find_trusted_backend(&conn, "trex", "C:/m/t-rex.exe").unwrap().unwrap().size_bytes, 10);
    }

    #[test]
    fn measured_hashrate_averages_recent_samples() {
        let conn = memory_db();
        let pool = save_pool(&conn, None, CoinId::Etc, "p", "stratum+tcp://etc.example.com:1010", "rig1", 0, 1.0, false, 1).unwrap();
        let wallet = insert_wallet(&conn, CoinId::Etc, "w", "0xabc", "evm", 1).unwrap();
        let id = insert_session(&conn, CoinId::Etc, "smart", pool, wallet, "u", "trex", &"a".repeat(64), 7, 10).unwrap();
        for (at, h) in [(5, 10.0), (20, 60.0e6), (30, 62.0e6)] {
            let row = MetricRow { hashrate_60s: Some(h), temperature_c: Some(70.0), power_watts: Some(120.0), ..MetricRow::default() };
            record_metrics(&conn, id, at, &row).unwrap();
        }
        let (avg, n) = measured_hashrate(&conn, CoinId::Etc, 15).unwrap().unwrap();
        assert_eq!((avg, n), (61.0e6, 2));
        assert_eq!(measured_hashrate(&conn, CoinId::Rvn, 0).unwrap(), None);
    }
}

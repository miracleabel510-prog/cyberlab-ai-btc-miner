//! ASIC commands (Phase 2). ASICs mine on their own firmware; these
//! commands add them, read their status over the cgminer-compatible API,
//! scan a local /24 when the user asks, and switch pools where the
//! firmware allows it.
//!
//! Network calls never run while a lock is held.

use crate::db::{self, AsicRecord};
use crate::state::{lock, AppState};
use asic_manager::{AsicStatus, Found, PoolAction};
use mining_core::{now_unix, CoinId, ComputeClass};
use security_manager::{Actor, AuditAction, AuditEvent};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::State;

type CmdResult<T> = Result<T, String>;

const QUERY_TIMEOUT: Duration = Duration::from_secs(3);
const SCAN_TIMEOUT: Duration = Duration::from_millis(400);
const SAMPLE_EVERY_SECS: u64 = 300;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn audit(conn: &rusqlite::Connection, action: AuditAction, detail: impl Into<String>) {
    let _ = db::audit(conn, &AuditEvent::new(now_unix(), Actor::User, action, detail));
}

#[derive(Serialize)]
pub struct AsicView {
    #[serde(flatten)]
    record: AsicRecord,
    online: bool,
    status: Option<AsicStatus>,
    error: Option<String>,
}

#[derive(Deserialize)]
pub struct AsicInput {
    label: String,
    host: String,
    port: Option<u16>,
    coin: Option<CoinId>,
    power_watts: Option<f64>,
}

#[tauri::command]
pub fn list_asics(state: State<'_, AppState>) -> CmdResult<Vec<AsicRecord>> {
    db::list_asics(&lock(&state.db)).map_err(err)
}

/// Add an ASIC after confirming a miner API answers at that address.
#[tauri::command]
pub async fn add_asic(state: State<'_, AppState>, input: AsicInput) -> CmdResult<Vec<AsicRecord>> {
    let label = input.label.trim().to_string();
    if label.is_empty() || label.chars().count() > 60 {
        return Err("give the miner a name of up to 60 characters".into());
    }
    if let Some(coin) = input.coin {
        if !algorithm_registry::coin(coin).viable_compute.contains(&ComputeClass::Asic) {
            return Err(format!("{coin} is not mined by ASICs"));
        }
    }
    if let Some(w) = input.power_watts {
        if !(w.is_finite() && (0.0..=20_000.0).contains(&w)) {
            return Err("power must be between 0 and 20,000 W".into());
        }
    }
    let host = input.host.trim().to_string();
    let port = input.port.unwrap_or(asic_manager::DEFAULT_PORT);
    if port == 0 {
        return Err("port must be between 1 and 65535".into());
    }

    let probe_host = host.clone();
    let status = tauri::async_runtime::spawn_blocking(move || -> Result<AsicStatus, String> {
        let addr = asic_manager::resolve_local(&probe_host, port, false)?;
        asic_manager::read_status(addr, QUERY_TIMEOUT).map_err(|e| {
            format!("no miner answered at {probe_host}:{port} ({e}). Check the address and that the miner's API is on.")
        })
    })
    .await
    .map_err(err)??;

    let conn = lock(&state.db);
    let id = db::insert_asic(
        &conn,
        &label,
        &host,
        port,
        input.coin,
        input.power_watts,
        status.miner.as_deref(),
        now_unix(),
    )
    .map_err(|e| {
        if e.to_string().contains("UNIQUE") {
            "that miner is already added".to_string()
        } else {
            e.to_string()
        }
    })?;
    audit(&conn, AuditAction::AsicAdded, format!("ASIC #{id} {label} at {host}:{port}"));
    db::list_asics(&conn).map_err(err)
}

#[tauri::command]
pub fn remove_asic(state: State<'_, AppState>, id: i64) -> CmdResult<Vec<AsicRecord>> {
    let conn = lock(&state.db);
    db::delete_asic(&conn, id).map_err(err)?;
    audit(&conn, AuditAction::AsicRemoved, format!("ASIC #{id}"));
    lock(&state.asic_sampled).remove(&id);
    db::list_asics(&conn).map_err(err)
}

/// Read every ASIC's status in parallel.
#[tauri::command]
pub async fn asic_statuses(state: State<'_, AppState>) -> CmdResult<Vec<AsicView>> {
    let records = db::list_asics(&lock(&state.db)).map_err(err)?;
    let to_query = records.clone();
    let results: Vec<Result<AsicStatus, String>> = tauri::async_runtime::spawn_blocking(move || {
        std::thread::scope(|scope| {
            let handles: Vec<_> = to_query
                .iter()
                .map(|r| {
                    scope.spawn(move || {
                        let addr = asic_manager::resolve_local(&r.host, r.port, false)?;
                        asic_manager::read_status(addr, QUERY_TIMEOUT).map_err(|e| e.to_string())
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().unwrap_or_else(|_| Err("status check failed".into())))
                .collect()
        })
    })
    .await
    .map_err(err)?;

    let now = now_unix();
    let conn = lock(&state.db);
    let mut sampled = lock(&state.asic_sampled);
    let views = records
        .into_iter()
        .zip(results)
        .map(|(record, result)| match result {
            Ok(status) => {
                let _ = db::record_asic_seen(&conn, record.id, now, status.miner.as_deref());
                let last = sampled.get(&record.id).copied().unwrap_or(0);
                if now >= last + SAMPLE_EVERY_SECS {
                    let _ = db::record_asic_sample(&conn, record.id, now, &status);
                    sampled.insert(record.id, now);
                }
                AsicView {
                    record,
                    online: true,
                    status: Some(status),
                    error: None,
                }
            }
            Err(e) => AsicView {
                record,
                online: false,
                status: None,
                error: Some(e),
            },
        })
        .collect();
    Ok(views)
}

/// Scan one private /24 for miner APIs. Only runs when the user asks.
#[tauri::command]
pub async fn scan_network(state: State<'_, AppState>, subnet: String, port: Option<u16>) -> CmdResult<Vec<Found>> {
    let base = asic_manager::parse_subnet(&subnet, false)?;
    let port = port.filter(|p| *p != 0).unwrap_or(asic_manager::DEFAULT_PORT);
    let found = tauri::async_runtime::spawn_blocking(move || asic_manager::scan(base, port, SCAN_TIMEOUT, 32))
        .await
        .map_err(err)?;
    audit(
        &lock(&state.db),
        AuditAction::NetworkScanned,
        format!("{base}/24 port {port}: {} miner(s) found", found.len()),
    );
    Ok(found)
}

/// Ask the miner to make pool `pool` its primary. Most stock firmware
/// allows this only to privileged API clients; the error explains.
#[tauri::command]
pub async fn switch_asic_pool(state: State<'_, AppState>, id: i64, pool: u32) -> CmdResult<String> {
    let record = db::get_asic(&lock(&state.db), id)
        .map_err(err)?
        .ok_or("that miner no longer exists")?;
    let (host, port) = (record.host.clone(), record.port);
    let result = tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let addr = asic_manager::resolve_local(&host, port, false)?;
        asic_manager::api::pool_action(addr, PoolAction::SwitchTo(pool), QUERY_TIMEOUT).map_err(|e| e.to_string())
    })
    .await
    .map_err(err)?;
    let conn = lock(&state.db);
    match &result {
        Ok(msg) => audit(&conn, AuditAction::AsicPoolChanged, format!("ASIC #{id}: pool {pool} made primary ({msg})")),
        Err(e) => audit(&conn, AuditAction::AsicPoolChanged, format!("ASIC #{id}: switch to pool {pool} refused ({e})")),
    }
    result
}

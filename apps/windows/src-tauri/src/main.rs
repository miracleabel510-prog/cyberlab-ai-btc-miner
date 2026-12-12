// Hide the console window in release builds on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod asics;
mod commands;
mod controller;
mod db;
mod live_stats;
mod logging;
mod market_http;
mod settings;
mod state;
mod updates;

use security_manager::{Actor, AuditAction, AuditEvent};
use tauri::Manager;

fn main() {
    let app = tauri::Builder::default()
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let log_dir = app.path().app_log_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            std::fs::create_dir_all(&log_dir)?;

            let log = logging::Logger::open(&log_dir.join("cyberlab-miner.log"));
            log.info(&format!("starting v{}", env!("CARGO_PKG_VERSION")));

            let conn = db::open(&data_dir.join("cyberlab-miner.sqlite3"))?;
            let now = mining_core::now_unix();
            db::sync_registry(&conn, now)?;

            // Mining never resumes on launch. A session left open by a crash
            // is closed and reported instead.
            let recovered = db::recover_dangling_sessions(&conn, now)?;
            let notice = recovered.first().map(|s| {
                let pid = s
                    .worker_pid
                    .map(|p| format!(" Its miner (PID {p}) may still be running; check Task Manager."))
                    .unwrap_or_default();
                format!("The previous session #{} ended when the app closed unexpectedly.{pid}", s.id)
            });
            if let Some(n) = &notice {
                log.warn(n);
            }
            let _ = db::audit(
                &conn,
                &AuditEvent::new(now, Actor::System, AuditAction::AppStarted, format!("v{}", env!("CARGO_PKG_VERSION"))),
            );

            let check_updates = db::load_settings(&conn).map(|s| s.check_updates_on_start).unwrap_or(false);
            app.manage(state::AppState::new(conn, log, notice));

            // Optional, off by default: ask GitHub whether a newer release
            // exists. Notify only; nothing is downloaded.
            if check_updates {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let info = updates::check(mining_core::now_unix());
                    if let Some(state) = handle.try_state::<state::AppState>() {
                        if info.newer {
                            state.log.info(&format!("update available: {:?}", info.latest));
                        }
                        *state::lock(&state.update) = Some(info);
                    }
                });
            }

            // Background monitor: miner health, stats, resource guards and
            // auto-stop. It never starts a session; it only acts on one the
            // user started.
            let handle = app.handle().clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                let Some(state) = handle.try_state::<state::AppState>() else {
                    continue;
                };
                if state.is_shut_down() {
                    break;
                }
                state.tick();
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                if let Some(state) = window.try_state::<state::AppState>() {
                    state.shutdown("window closed");
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_overview,
            commands::list_coins,
            commands::detect_hardware,
            commands::get_settings,
            commands::save_settings,
            commands::list_pools,
            commands::save_pool,
            commands::delete_pool,
            commands::list_wallets,
            commands::save_wallet,
            commands::delete_wallet,
            commands::inspect_backend,
            commands::trust_backend,
            commands::forget_backend,
            commands::start_smart_session,
            commands::measured_hashrates,
            commands::check_for_updates,
            commands::open_release_page,
            commands::start_session,
            commands::pause_session,
            commands::resume_session,
            commands::stop_session,
            commands::get_status,
            commands::dismiss_notice,
            commands::list_sessions,
            commands::list_audit,
            commands::estimate_profitability,
            commands::get_system,
            commands::fetch_market_data,
            asics::list_asics,
            asics::add_asic,
            asics::remove_asic,
            asics::asic_statuses,
            asics::scan_network,
            asics::switch_asic_pool,
        ])
        .build(tauri::generate_context!())
        .expect("failed to build CyberLab AI BTC Miner");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            if let Some(state) = handle.try_state::<state::AppState>() {
                state.shutdown("application exit");
            }
        }
    });
}

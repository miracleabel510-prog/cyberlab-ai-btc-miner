//! Shared application state.
//!
//! Lock order, always: controller → db → hardware → asic_sampled.

use crate::controller::Controller;
use crate::logging::Logger;
use hardware_manager::DetectionReport;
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

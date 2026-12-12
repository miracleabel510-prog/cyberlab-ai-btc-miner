//! Security helpers.
//!
//! * [`AuditEvent`]: what the audit log records. Every session start,
//!   stop, failure, settings change and backend trust decision is logged.
//! * [`random_token`]: per-session bearer token for the backend's local
//!   API, drawn from the operating system's random source.
//! * [`redact`]: shortens addresses and removes tokens before anything is
//!   written to a log file.
//!
//! * [`dpapi`]: Windows DPAPI encryption for the one stored secret, an
//!   optional pool password. Payout addresses are public, API tokens live
//!   for one session, and seed phrases and private keys are never
//!   accepted at all.

pub mod dpapi;

use mining_core::UnixSeconds;
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum Actor {
    User,
    System,
}

impl Actor {
    pub fn as_str(self) -> &'static str {
        match self {
            Actor::User => "user",
            Actor::System => "system",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum AuditAction {
    AppStarted,
    AppClosing,
    SessionStartRequested,
    SessionStarted,
    SessionStartRejected,
    SessionPaused,
    SessionStopped,
    SessionFailed,
    LimitBreached,
    SettingsChanged,
    PoolSaved,
    PoolDeleted,
    WalletSaved,
    WalletDeleted,
    BackendTrusted,
    BackendRejected,
    HardwareScanned,
    AsicAdded,
    AsicRemoved,
    AsicPoolChanged,
    NetworkScanned,
    /// Smart Mining moved a running session to another coin.
    SessionSwitched,
}

impl AuditAction {
    pub fn as_str(self) -> &'static str {
        match self {
            AuditAction::AppStarted => "app_started",
            AuditAction::AppClosing => "app_closing",
            AuditAction::SessionStartRequested => "session_start_requested",
            AuditAction::SessionStarted => "session_started",
            AuditAction::SessionStartRejected => "session_start_rejected",
            AuditAction::SessionPaused => "session_paused",
            AuditAction::SessionStopped => "session_stopped",
            AuditAction::SessionFailed => "session_failed",
            AuditAction::LimitBreached => "limit_breached",
            AuditAction::SettingsChanged => "settings_changed",
            AuditAction::PoolSaved => "pool_saved",
            AuditAction::PoolDeleted => "pool_deleted",
            AuditAction::WalletSaved => "wallet_saved",
            AuditAction::WalletDeleted => "wallet_deleted",
            AuditAction::BackendTrusted => "backend_trusted",
            AuditAction::BackendRejected => "backend_rejected",
            AuditAction::HardwareScanned => "hardware_scanned",
            AuditAction::AsicAdded => "asic_added",
            AuditAction::AsicRemoved => "asic_removed",
            AuditAction::AsicPoolChanged => "asic_pool_changed",
            AuditAction::NetworkScanned => "network_scanned",
            AuditAction::SessionSwitched => "session_switched",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct AuditEvent {
    pub at: UnixSeconds,
    pub actor: Actor,
    pub action: AuditAction,
    pub detail: String,
}

impl AuditEvent {
    pub fn new(at: UnixSeconds, actor: Actor, action: AuditAction, detail: impl Into<String>) -> Self {
        AuditEvent {
            at,
            actor,
            action,
            detail: redact(&detail.into()),
        }
    }
}

/// 256-bit random token as 64 hex characters.
///
/// `RandomState` seeds each hasher from the OS random source (on Windows,
/// `ProcessPrng`/`BCryptGenRandom`), so this needs no extra dependency.
pub fn random_token() -> String {
    let mut out = String::with_capacity(64);
    for i in 0u64..4 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

/// Shorten long address-like tokens to `first6…last4` and hide bearer
/// tokens, so logs do not collect full identifiers.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut hide_next = false;
    for (i, word) in text.split(' ').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let lower = word.to_ascii_lowercase();
        if hide_next {
            out.push_str("[redacted]");
            hide_next = false;
            continue;
        }
        if lower == "bearer" {
            out.push_str(word);
            hide_next = true;
            continue;
        }
        if let Some((key, _)) = word.split_once('=') {
            let k = key.to_ascii_lowercase();
            if k.contains("token") || k.contains("pass") || k.contains("secret") {
                out.push_str(key);
                out.push_str("=[redacted]");
                continue;
            }
        }
        let is_long_identifier = word.len() >= 40 && word.chars().all(|c| c.is_ascii_alphanumeric());
        if is_long_identifier {
            out.push_str(&word[..6]);
            out.push('…');
            out.push_str(&word[word.len() - 4..]);
        } else {
            out.push_str(word);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_are_random_and_well_formed() {
        let a = random_token();
        let b = random_token();
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn redacts_secrets_and_long_identifiers() {
        let addr = "44AFFq5kSiGBoZ4NMDwYtN18obc8AemS33DBLWs3H7otXft3XjrpDtQGv7SqSsaBYBb98uNbr2VBBEt7f2wfn3RVGQBEP3A";
        let r = redact(&format!("wallet {addr} saved"));
        assert_eq!(r, "wallet 44AFFq…EP3A saved");
        assert_eq!(redact("Authorization: Bearer abc123"), "Authorization: Bearer [redacted]");
        assert_eq!(redact("--http-access-token=abc --pass=rig1"), "--http-access-token=[redacted] --pass=[redacted]");
        assert_eq!(redact("short words stay"), "short words stay");
    }

    #[test]
    fn audit_events_are_redacted() {
        let e = AuditEvent::new(1, Actor::User, AuditAction::BackendTrusted, "token=xyz");
        assert_eq!(e.detail, "token=[redacted]");
        assert_eq!(e.action.as_str(), "backend_trusted");
    }
}

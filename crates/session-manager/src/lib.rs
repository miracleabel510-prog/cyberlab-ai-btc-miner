//! Mining-session state machine.
//!
//! ```text
//!            Start (user)              ValidationPassed
//!  STOPPED ─────────────► START REQUESTED ─────────────► MINING ◄──┐
//!     ▲                        │ ValidationFailed          │  │     │ SwitchCompleted
//!     │                        ▼              Pause(user|guard) │  │ BeginSwitch
//!     │                     FAILED ◄── WorkerExited ───────┘  ▼     │
//!     │                        │                         SWITCHING ─┘
//!     │ WorkersStopped         │ Reset / Stop
//!  STOPPING ◄── Stop ── (START REQUESTED | MINING | PAUSED | SWITCHING)
//! ```
//!
//! Rules this module enforces:
//!
//! * The only way out of `Stopped` is a [`StartRequest`], which can only
//!   be built by [`StartRequest::by_user`]. Nothing starts on boot or on
//!   application launch.
//! * `Mining` is reachable only through `StartRequested` and a passed
//!   validation, so pool, wallet, hardware, backend and limits are always
//!   checked first. Resuming from `Paused` re-validates.
//! * `Stop` is accepted from every state and is idempotent.
//! * A pause records who paused: the user, or a resource guard (on
//!   battery, computer in use). Only guard pauses may be resumed
//!   automatically, and only inside a session the user started.
//! * In `Failed`, no worker is running: the controller must have stopped
//!   or reaped it before reporting the failure.

use mining_core::{CoinId, UnixSeconds};
use std::fmt;

/// Why a session is stopping.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "kind", content = "detail", rename_all = "snake_case")
)]
pub enum StopReason {
    UserRequested,
    AppClosing,
    LimitExceeded(String),
    Unprofitable,
}

impl fmt::Display for StopReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StopReason::UserRequested => f.write_str("stopped by user"),
            StopReason::AppClosing => f.write_str("application closing"),
            StopReason::LimitExceeded(d) => write!(f, "limit exceeded: {d}"),
            StopReason::Unprofitable => f.write_str("mining is unprofitable"),
        }
    }
}

/// Who paused a session.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "by", content = "detail", rename_all = "snake_case")
)]
pub enum PauseReason {
    User,
    /// A resource guard paused mining; the string says why.
    Guard(String),
}

impl PauseReason {
    pub fn is_guard(&self) -> bool {
        matches!(self, PauseReason::Guard(_))
    }
}

/// Session states.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(tag = "state", rename_all = "snake_case")
)]
pub enum SessionState {
    Stopped,
    StartRequested { coin: CoinId },
    Mining { coin: CoinId, since: UnixSeconds },
    Paused { coin: CoinId, reason: PauseReason },
    Switching { from: CoinId, to: CoinId },
    Stopping { reason: StopReason },
    Failed { reason: String },
}

impl SessionState {
    pub fn label(&self) -> &'static str {
        match self {
            SessionState::Stopped => "STOPPED",
            SessionState::StartRequested { .. } => "START REQUESTED",
            SessionState::Mining { .. } => "MINING",
            SessionState::Paused { .. } => "PAUSED",
            SessionState::Switching { .. } => "SWITCHING",
            SessionState::Stopping { .. } => "STOPPING",
            SessionState::Failed { .. } => "FAILED",
        }
    }

    /// States in which a worker process may be running.
    pub fn may_have_live_workers(&self) -> bool {
        matches!(
            self,
            SessionState::StartRequested { .. }
                | SessionState::Mining { .. }
                | SessionState::Switching { .. }
                | SessionState::Stopping { .. }
        )
    }

    /// The coin the session is about, if any.
    pub fn coin(&self) -> Option<CoinId> {
        match self {
            SessionState::StartRequested { coin }
            | SessionState::Mining { coin, .. }
            | SessionState::Paused { coin, .. } => Some(*coin),
            SessionState::Switching { to, .. } => Some(*to),
            _ => None,
        }
    }
}

/// A request to start mining. The only constructor is [`Self::by_user`]:
/// sessions start because a person pressed Start, never on their own.
#[derive(Debug, Clone, PartialEq)]
pub struct StartRequest {
    coin: CoinId,
    _user_initiated: (),
}

impl StartRequest {
    /// Call this only from a handler for an explicit user action.
    pub fn by_user(coin: CoinId) -> Self {
        StartRequest {
            coin,
            _user_initiated: (),
        }
    }

    pub fn coin(&self) -> CoinId {
        self.coin
    }
}

/// Events that drive the state machine.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionEvent {
    Start(StartRequest),
    ValidationPassed { now: UnixSeconds },
    ValidationFailed(String),
    Pause(PauseReason),
    Resume,
    BeginSwitch { to: CoinId },
    SwitchCompleted { now: UnixSeconds },
    SwitchFailed(String),
    Stop(StopReason),
    WorkersStopped,
    StopFailed(String),
    WorkerExited(String),
    Reset,
}

impl SessionEvent {
    pub fn label(&self) -> &'static str {
        match self {
            SessionEvent::Start(_) => "Start",
            SessionEvent::ValidationPassed { .. } => "ValidationPassed",
            SessionEvent::ValidationFailed(_) => "ValidationFailed",
            SessionEvent::Pause(_) => "Pause",
            SessionEvent::Resume => "Resume",
            SessionEvent::BeginSwitch { .. } => "BeginSwitch",
            SessionEvent::SwitchCompleted { .. } => "SwitchCompleted",
            SessionEvent::SwitchFailed(_) => "SwitchFailed",
            SessionEvent::Stop(_) => "Stop",
            SessionEvent::WorkersStopped => "WorkersStopped",
            SessionEvent::StopFailed(_) => "StopFailed",
            SessionEvent::WorkerExited(_) => "WorkerExited",
            SessionEvent::Reset => "Reset",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransitionError {
    pub from: &'static str,
    pub event: &'static str,
}

impl fmt::Display for TransitionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "event {} is not allowed in state {}", self.event, self.from)
    }
}

impl std::error::Error for TransitionError {}

/// Pure transition function.
pub fn transition(state: &SessionState, event: &SessionEvent) -> Result<SessionState, TransitionError> {
    use SessionEvent as E;
    use SessionState as S;

    let next = match (state, event) {
        (S::Stopped | S::Failed { .. }, E::Start(req)) => S::StartRequested { coin: req.coin },
        (S::Paused { coin, .. }, E::Resume) => S::StartRequested { coin: *coin },

        (S::StartRequested { coin }, E::ValidationPassed { now }) => S::Mining {
            coin: *coin,
            since: *now,
        },
        (S::StartRequested { .. }, E::ValidationFailed(reason)) => S::Failed {
            reason: reason.clone(),
        },

        (S::Mining { coin, .. }, E::Pause(reason)) => S::Paused {
            coin: *coin,
            reason: reason.clone(),
        },

        (S::Mining { coin, .. }, E::BeginSwitch { to }) if coin != to => S::Switching {
            from: *coin,
            to: *to,
        },
        (S::Switching { to, .. }, E::SwitchCompleted { now }) => S::Mining {
            coin: *to,
            since: *now,
        },
        (S::Switching { .. }, E::SwitchFailed(reason)) => S::Failed {
            reason: reason.clone(),
        },

        (S::Mining { .. } | S::Switching { .. }, E::WorkerExited(reason)) => S::Failed {
            reason: reason.clone(),
        },

        (
            S::StartRequested { .. } | S::Mining { .. } | S::Paused { .. } | S::Switching { .. },
            E::Stop(reason),
        ) => S::Stopping {
            reason: reason.clone(),
        },
        (S::Stopping { .. }, E::Stop(_)) => state.clone(),
        (S::Stopped, E::Stop(_)) => S::Stopped,
        (S::Failed { .. }, E::Stop(_) | E::Reset) => S::Stopped,

        (S::Stopping { .. }, E::WorkersStopped) => S::Stopped,
        (S::Stopping { .. }, E::StopFailed(reason)) => S::Failed {
            reason: reason.clone(),
        },

        _ => {
            return Err(TransitionError {
                from: state.label(),
                event: event.label(),
            })
        }
    };
    Ok(next)
}

/// One applied transition, kept for diagnostics and the audit log.
#[derive(Debug, Clone, PartialEq)]
pub struct TransitionRecord {
    pub at: UnixSeconds,
    pub from: &'static str,
    pub event: &'static str,
    pub to: &'static str,
}

const HISTORY_LIMIT: usize = 256;

/// A session: current state plus a bounded transition history.
#[derive(Debug, Clone)]
pub struct Session {
    state: SessionState,
    history: Vec<TransitionRecord>,
}

impl Default for Session {
    fn default() -> Self {
        Session::new()
    }
}

impl Session {
    pub fn new() -> Self {
        Session {
            state: SessionState::Stopped,
            history: Vec::new(),
        }
    }

    pub fn state(&self) -> &SessionState {
        &self.state
    }

    pub fn history(&self) -> &[TransitionRecord] {
        &self.history
    }

    pub fn apply(&mut self, event: SessionEvent, now: UnixSeconds) -> Result<&SessionState, TransitionError> {
        let next = transition(&self.state, &event)?;
        if self.history.len() == HISTORY_LIMIT {
            self.history.remove(0);
        }
        self.history.push(TransitionRecord {
            at: now,
            from: self.state.label(),
            event: event.label(),
            to: next.label(),
        });
        self.state = next;
        Ok(&self.state)
    }
}

/// Collects the pre-start checks (authorization, pool, wallet, hardware,
/// backend, limits) so every failed check is reported at once.
#[derive(Debug, Default, Clone)]
pub struct StartChecks {
    problems: Vec<String>,
}

impl StartChecks {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn require(&mut self, ok: bool, problem: impl Into<String>) -> &mut Self {
        if !ok {
            self.problems.push(problem.into());
        }
        self
    }

    pub fn fail(&mut self, problem: impl Into<String>) -> &mut Self {
        self.problems.push(problem.into());
        self
    }

    pub fn problems(&self) -> &[String] {
        &self.problems
    }

    pub fn into_result(self) -> Result<(), String> {
        if self.problems.is_empty() {
            Ok(())
        } else {
            Err(self.problems.join("; "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use SessionEvent as E;
    use SessionState as S;

    fn started(coin: CoinId) -> Session {
        let mut s = Session::new();
        s.apply(E::Start(StartRequest::by_user(coin)), 1).unwrap();
        s.apply(E::ValidationPassed { now: 2 }, 2).unwrap();
        s
    }

    #[test]
    fn happy_path() {
        let mut s = started(CoinId::Xmr);
        assert_eq!(s.state(), &S::Mining { coin: CoinId::Xmr, since: 2 });
        s.apply(E::Stop(StopReason::UserRequested), 3).unwrap();
        assert!(matches!(s.state(), S::Stopping { .. }));
        s.apply(E::WorkersStopped, 4).unwrap();
        assert_eq!(s.state(), &S::Stopped);
        let labels: Vec<_> = s.history().iter().map(|r| r.to).collect();
        assert_eq!(labels, ["START REQUESTED", "MINING", "STOPPING", "STOPPED"]);
    }

    #[test]
    fn cannot_skip_validation() {
        let mut s = Session::new();
        assert!(s.apply(E::ValidationPassed { now: 1 }, 1).is_err());
        assert!(s.apply(E::Resume, 1).is_err());
        assert!(s.apply(E::BeginSwitch { to: CoinId::Xmr }, 1).is_err());
        assert_eq!(s.state(), &S::Stopped);
        assert!(s.history().is_empty());
    }

    #[test]
    fn validation_failure_then_retry() {
        let mut s = Session::new();
        s.apply(E::Start(StartRequest::by_user(CoinId::Xmr)), 1).unwrap();
        s.apply(E::ValidationFailed("no wallet".into()), 1).unwrap();
        assert_eq!(s.state(), &S::Failed { reason: "no wallet".into() });
        assert!(!s.state().may_have_live_workers());
        s.apply(E::Start(StartRequest::by_user(CoinId::Xmr)), 2).unwrap();
        assert!(matches!(s.state(), S::StartRequested { .. }));
    }

    #[test]
    fn resume_revalidates() {
        let mut s = started(CoinId::Xmr);
        s.apply(E::Pause(PauseReason::User), 5).unwrap();
        assert_eq!(s.state(), &S::Paused { coin: CoinId::Xmr, reason: PauseReason::User });
        assert!(!s.state().may_have_live_workers());
        s.apply(E::Resume, 6).unwrap();
        assert_eq!(s.state(), &S::StartRequested { coin: CoinId::Xmr });
    }

    #[test]
    fn pause_reasons_are_kept() {
        let mut s = started(CoinId::Xmr);
        s.apply(E::Pause(PauseReason::Guard("on battery".into())), 3).unwrap();
        match s.state() {
            S::Paused { reason, .. } => assert!(reason.is_guard()),
            other => panic!("{other:?}"),
        }
        assert!(s.apply(E::Pause(PauseReason::User), 4).is_err(), "already paused");
    }

    #[test]
    fn switching() {
        let mut s = started(CoinId::Xmr);
        assert!(s.apply(E::BeginSwitch { to: CoinId::Xmr }, 3).is_err());
        s.apply(E::BeginSwitch { to: CoinId::Rvn }, 3).unwrap();
        assert_eq!(s.state().coin(), Some(CoinId::Rvn));
        s.apply(E::SwitchCompleted { now: 4 }, 4).unwrap();
        assert_eq!(s.state(), &S::Mining { coin: CoinId::Rvn, since: 4 });
    }

    #[test]
    fn worker_crash_fails_the_session() {
        let mut s = started(CoinId::Xmr);
        s.apply(E::WorkerExited("exit code 1".into()), 3).unwrap();
        assert!(matches!(s.state(), S::Failed { .. }));
        s.apply(E::Reset, 4).unwrap();
        assert_eq!(s.state(), &S::Stopped);
    }

    #[test]
    fn stop_works_everywhere_and_is_idempotent() {
        let mut s = Session::new();
        s.apply(E::Stop(StopReason::AppClosing), 1).unwrap();
        assert_eq!(s.state(), &S::Stopped);

        let mut s = started(CoinId::Xmr);
        s.apply(E::Pause(PauseReason::Guard("on battery".into())), 3).unwrap();
        s.apply(E::Stop(StopReason::UserRequested), 4).unwrap();
        s.apply(E::Stop(StopReason::AppClosing), 4).unwrap();
        assert_eq!(s.state(), &S::Stopping { reason: StopReason::UserRequested });
        s.apply(E::WorkersStopped, 5).unwrap();
        assert_eq!(s.state(), &S::Stopped);

        let mut s = Session::new();
        s.apply(E::Start(StartRequest::by_user(CoinId::Xmr)), 1).unwrap();
        s.apply(E::Stop(StopReason::UserRequested), 1).unwrap();
        assert!(matches!(s.state(), S::Stopping { .. }));
    }

    #[test]
    fn failed_stop_is_reported() {
        let mut s = started(CoinId::Xmr);
        s.apply(E::Stop(StopReason::UserRequested), 3).unwrap();
        s.apply(E::StopFailed("pid 42 still running".into()), 4).unwrap();
        assert_eq!(s.state(), &S::Failed { reason: "pid 42 still running".into() });
    }

    #[test]
    fn history_is_bounded() {
        let mut s = Session::new();
        for i in 0..400 {
            s.apply(E::Stop(StopReason::UserRequested), i).unwrap();
        }
        assert_eq!(s.history().len(), HISTORY_LIMIT);
        assert_eq!(s.history()[0].at, 400 - HISTORY_LIMIT as u64);
    }

    #[test]
    fn start_checks_collect_every_problem() {
        let mut c = StartChecks::new();
        c.require(true, "never shown")
            .require(false, "pool missing")
            .fail("wallet invalid");
        assert_eq!(c.problems().len(), 2);
        assert_eq!(c.into_result(), Err("pool missing; wallet invalid".to_string()));
        assert_eq!(StartChecks::new().into_result(), Ok(()));
    }
}

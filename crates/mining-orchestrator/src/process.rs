//! Worker processes.
//!
//! Workers are ordinary, visible child processes: they appear in Task
//! Manager and keep their own console window, so the user can always see
//! exactly what is running. Stopping terminates the process and then
//! waits for the operating system to confirm it has exited.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub struct WorkerSpec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub working_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum StopOutcome {
    /// The process had already exited before we asked it to stop.
    AlreadyExited { code: Option<i32> },
    /// Terminated and confirmed gone.
    Terminated { after: Duration },
    /// Could not confirm the exit. The PID is included so the user can
    /// end it from Task Manager.
    NotConfirmed { pid: u32, error: String },
}

impl StopOutcome {
    pub fn is_confirmed(&self) -> bool {
        !matches!(self, StopOutcome::NotConfirmed { .. })
    }
}

impl fmt::Display for StopOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StopOutcome::AlreadyExited { code: Some(c) } => write!(f, "worker had already exited (code {c})"),
            StopOutcome::AlreadyExited { code: None } => f.write_str("worker had already exited"),
            StopOutcome::Terminated { after } => write!(f, "worker stopped in {} ms", after.as_millis()),
            StopOutcome::NotConfirmed { pid, error } => {
                write!(f, "could not confirm worker (PID {pid}) exited: {error}")
            }
        }
    }
}

/// A running worker. Dropping it terminates the process.
#[derive(Debug)]
pub struct ManagedWorker {
    child: Option<Child>,
    pid: u32,
    started_at: Instant,
}

fn exit_description(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exited with code {code}"),
        None => "was terminated by a signal".to_string(),
    }
}

impl ManagedWorker {
    pub fn spawn(spec: &WorkerSpec) -> io::Result<Self> {
        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args).stdin(Stdio::null());
        if let Some(dir) = &spec.working_dir {
            cmd.current_dir(dir);
        }
        let child = cmd.spawn()?;
        Ok(ManagedWorker {
            pid: child.id(),
            child: Some(child),
            started_at: Instant::now(),
        })
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    pub fn uptime(&self) -> Duration {
        self.started_at.elapsed()
    }

    /// `Ok(Some(description))` if the process has exited on its own.
    pub fn poll_exit(&mut self) -> io::Result<Option<String>> {
        match self.child.as_mut() {
            None => Ok(Some("worker was stopped".into())),
            Some(child) => Ok(child.try_wait()?.map(exit_description)),
        }
    }

    /// Terminate the process and wait up to `timeout` for confirmation.
    pub fn stop(mut self, timeout: Duration) -> StopOutcome {
        let Some(mut child) = self.child.take() else {
            return StopOutcome::AlreadyExited { code: None };
        };
        match child.try_wait() {
            Ok(Some(status)) => return StopOutcome::AlreadyExited { code: status.code() },
            Ok(None) => {}
            Err(e) => {
                return StopOutcome::NotConfirmed {
                    pid: self.pid,
                    error: e.to_string(),
                }
            }
        }

        let started = Instant::now();
        // On Windows this is TerminateProcess; on Unix, SIGKILL. Miners
        // submit shares atomically, so at most in-flight work is lost.
        if let Err(e) = child.kill() {
            // The process may have exited between try_wait and kill.
            if let Ok(Some(status)) = child.try_wait() {
                return StopOutcome::AlreadyExited { code: status.code() };
            }
            return StopOutcome::NotConfirmed {
                pid: self.pid,
                error: e.to_string(),
            };
        }
        loop {
            match child.try_wait() {
                Ok(Some(_)) => {
                    return StopOutcome::Terminated {
                        after: started.elapsed(),
                    }
                }
                Ok(None) if started.elapsed() >= timeout => {
                    return StopOutcome::NotConfirmed {
                        pid: self.pid,
                        error: format!("still running after {} ms", timeout.as_millis()),
                    }
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    return StopOutcome::NotConfirmed {
                        pid: self.pid,
                        error: e.to_string(),
                    }
                }
            }
        }
    }
}

impl Drop for ManagedWorker {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            if let Ok(None) = child.try_wait() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sleeper(secs: &str) -> WorkerSpec {
        WorkerSpec {
            program: "sleep".into(),
            args: vec![secs.into()],
            working_dir: None,
        }
    }

    fn is_alive(pid: u32) -> bool {
        // A zombie still has a /proc entry; check its state too.
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => !stat.contains(") Z "),
            Err(_) => false,
        }
    }

    #[test]
    fn stop_terminates_and_confirms() {
        let w = ManagedWorker::spawn(&sleeper("30")).unwrap();
        let pid = w.pid();
        assert!(is_alive(pid));
        let outcome = w.stop(Duration::from_secs(5));
        assert!(matches!(outcome, StopOutcome::Terminated { .. }), "{outcome}");
        assert!(!is_alive(pid));
    }

    #[test]
    fn detects_a_worker_that_exited_on_its_own() {
        let mut w = ManagedWorker::spawn(&WorkerSpec {
            program: "sh".into(),
            args: vec!["-c".into(), "exit 3".into()],
            working_dir: None,
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let exit = loop {
            if let Some(desc) = w.poll_exit().unwrap() {
                break desc;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(exit, "exited with code 3");
        assert_eq!(w.stop(Duration::from_secs(1)), StopOutcome::AlreadyExited { code: Some(3) });
    }

    #[test]
    fn dropping_a_worker_kills_it() {
        let w = ManagedWorker::spawn(&sleeper("30")).unwrap();
        let pid = w.pid();
        drop(w);
        assert!(!is_alive(pid));
    }

    #[test]
    fn spawn_errors_are_reported() {
        let r = ManagedWorker::spawn(&WorkerSpec {
            program: "/nonexistent/xmrig".into(),
            args: vec![],
            working_dir: None,
        });
        assert!(r.is_err());
    }
}

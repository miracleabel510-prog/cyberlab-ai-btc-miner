//! Worker processes.
//!
//! Workers are ordinary, visible child processes: they appear in Task
//! Manager and keep their own console window, so the user can always see
//! exactly what is running. Stopping terminates the process and then
//! waits for the operating system to confirm it has exited.
//!
//! On Windows every worker is placed in a Job Object created with
//! `KILL_ON_JOB_CLOSE`. The app holds the only handle, so if the app
//! crashes or is ended from Task Manager, Windows closes the handle and
//! ends the miner and anything it started. A miner cannot outlive the app.

use crate::integrity::{IntegrityError, LockedFile};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod job {
    //! A Job Object that kills its processes when its last handle closes.

    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    #[derive(Debug)]
    pub struct Job(HANDLE);

    // The handle is only used through &self/&mut self and closed once.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn new() -> io::Result<Job> {
            // SAFETY: plain Win32 calls; the handle is checked and owned by Job.
            unsafe {
                let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if handle.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = Job(handle);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let ok = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION as *const core::ffi::c_void,
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(job)
            }
        }

        pub fn assign(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are valid for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }

        /// End every process in the job.
        pub fn terminate(&self) -> io::Result<()> {
            // SAFETY: valid job handle.
            let ok = unsafe { TerminateJobObject(self.0, 1) };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: we own the handle. Closing it kills the job's processes.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
type Supervision = job::Job;

/// Off Windows there is no Job Object; the worker is still killed on stop
/// and on drop.
#[cfg(not(windows))]
#[derive(Debug)]
struct Supervision;

#[cfg(windows)]
fn supervise(child: &Child) -> io::Result<Supervision> {
    let job = job::Job::new()?;
    job.assign(child)?;
    Ok(job)
}

#[cfg(not(windows))]
fn supervise(_child: &Child) -> io::Result<Supervision> {
    Ok(Supervision)
}

#[cfg(windows)]
fn terminate_tree(job: &Supervision) {
    let _ = job.terminate();
}

#[cfg(not(windows))]
fn terminate_tree(_job: &Supervision) {}

/// Why a verified launch did not happen.
#[derive(Debug)]
pub enum LaunchError {
    /// The file is not the one the user trusted, or cannot be read.
    Integrity(IntegrityError),
    Spawn(io::Error),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LaunchError::Integrity(e) => e.fmt(f),
            LaunchError::Spawn(e) => write!(f, "could not start the miner: {e}"),
        }
    }
}

impl std::error::Error for LaunchError {}

/// Lock the backend file, check its hash through the lock, start it, and
/// only then release the lock. Nothing can swap the file between the
/// check and the start.
pub fn spawn_verified(spec: &WorkerSpec, expected_sha256: &str) -> Result<ManagedWorker, LaunchError> {
    let mut locked = LockedFile::open(&spec.program).map_err(|e| LaunchError::Integrity(IntegrityError::Io(e)))?;
    locked.verify(expected_sha256).map_err(LaunchError::Integrity)?;
    let worker = ManagedWorker::spawn(spec).map_err(LaunchError::Spawn)?;
    drop(locked);
    Ok(worker)
}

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
    // Declared last so it is dropped after `child` has been handled.
    supervision: Supervision,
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
        let mut child = cmd.spawn()?;
        // Fail closed: a miner we cannot supervise is not left running.
        let supervision = match supervise(&child) {
            Ok(s) => s,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::Error::new(e.kind(), format!("could not place the miner under supervision: {e}")));
            }
        };
        Ok(ManagedWorker {
            pid: child.id(),
            child: Some(child),
            started_at: Instant::now(),
            supervision,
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
        // End anything the miner started, then the miner itself. On
        // Windows this is TerminateJobObject plus TerminateProcess; on Unix,
        // SIGKILL. Miners submit shares atomically, so at most in-flight
        // work is lost.
        terminate_tree(&self.supervision);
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
                terminate_tree(&self.supervision);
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

#[cfg(all(test, unix))]
mod verified_tests {
    use super::*;
    use crate::integrity::sha256_file;

    #[test]
    fn spawn_verified_checks_the_hash() {
        let sh = std::path::Path::new("/bin/sh");
        let good = sha256_file(sh).unwrap();
        let spec = WorkerSpec {
            program: sh.into(),
            args: vec!["-c".into(), "exit 0".into()],
            working_dir: None,
        };
        let w = spawn_verified(&spec, &good).unwrap();
        let _ = w.stop(Duration::from_secs(2));
        let bad = "0".repeat(64);
        assert!(matches!(
            spawn_verified(&spec, &bad),
            Err(LaunchError::Integrity(IntegrityError::Mismatch { .. }))
        ));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;
    use crate::integrity::sha256_file;

    fn cmd_exe() -> PathBuf {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        PathBuf::from(root).join("System32").join("cmd.exe")
    }

    fn wait_exit(w: &mut ManagedWorker) -> String {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(desc) = w.poll_exit().unwrap() {
                return desc;
            }
            assert!(Instant::now() < deadline, "worker did not exit");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn verified_spawn_runs_the_trusted_file() {
        let exe = cmd_exe();
        let good = sha256_file(&exe).unwrap();
        let spec = WorkerSpec {
            program: exe,
            args: vec!["/c".into(), "exit 3".into()],
            working_dir: None,
        };
        let mut w = spawn_verified(&spec, &good).unwrap();
        assert_eq!(wait_exit(&mut w), "exited with code 3");
        assert!(matches!(
            spawn_verified(&spec, &"0".repeat(64)),
            Err(LaunchError::Integrity(IntegrityError::Mismatch { .. }))
        ));
    }

    #[test]
    fn stop_ends_the_worker_and_its_children() {
        // cmd starts ping as a child; ending the job ends both.
        let spec = WorkerSpec {
            program: cmd_exe(),
            args: vec!["/c".into(), "ping -n 60 127.0.0.1 > nul".into()],
            working_dir: None,
        };
        let w = ManagedWorker::spawn(&spec).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        let outcome = w.stop(Duration::from_secs(5));
        assert!(outcome.is_confirmed(), "{outcome}");
    }

    #[test]
    fn dropping_the_worker_kills_it() {
        let spec = WorkerSpec {
            program: cmd_exe(),
            args: vec!["/c".into(), "ping -n 60 127.0.0.1 > nul".into()],
            working_dir: None,
        };
        let w = ManagedWorker::spawn(&spec).unwrap();
        let pid = w.pid();
        drop(w);
        let out = Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH"]).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(!text.contains(&pid.to_string()), "process {pid} still listed: {text}");
    }
}

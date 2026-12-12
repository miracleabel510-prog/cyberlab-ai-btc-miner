//! Mining orchestrator.
//!
//! The hashing itself is done by external, independently maintained
//! backends (XMRig first). This crate:
//!
//! * verifies a backend binary against a SHA-256 the user trusted before
//!   running it ([`integrity`]); nothing is ever downloaded;
//! * builds its command line with resource limits ([`xmrig`]);
//! * runs it as a visible child process and stops it, verifying that it
//!   has exited ([`process`]). A worker is also killed when its handle is
//!   dropped, so a panic cannot leave a miner running.

pub mod integrity;
pub mod process;
pub mod xmrig;

pub use integrity::{sha256_file, sha256_hex, verify_file, IntegrityError};
pub use process::{ManagedWorker, StopOutcome, WorkerSpec};

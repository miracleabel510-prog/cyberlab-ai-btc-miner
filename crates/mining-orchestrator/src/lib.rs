//! Mining orchestrator.
//!
//! The hashing itself is done by external, independently maintained
//! backends: XMRig for CPUs, T-Rex for NVIDIA and TeamRedMiner for AMD
//! GPUs. This crate:
//!
//! * verifies a backend binary against a SHA-256 the user trusted before
//!   running it ([`integrity`]); nothing is ever downloaded;
//! * builds its command line with resource limits ([`xmrig`], [`gpu`]);
//! * runs it as a visible child process and stops it, verifying that it
//!   has exited ([`process`]). A worker is also killed when its handle is
//!   dropped, so a panic cannot leave a miner running, and on Windows it
//!   runs inside a kill-on-close Job Object, so not even a crash of the
//!   app can.
//! * hashes the binary through a handle that denies writes and keeps it
//!   until the process exists ([`spawn_verified`]).

pub mod gpu;
pub mod integrity;
pub mod process;
pub mod xmrig;

pub use gpu::{GpuConfigError, GpuMinerConfig};
pub use integrity::{sha256_file, sha256_hex, verify_file, IntegrityError, LockedFile};
pub use process::{spawn_verified, LaunchError, ManagedWorker, StopOutcome, WorkerSpec};

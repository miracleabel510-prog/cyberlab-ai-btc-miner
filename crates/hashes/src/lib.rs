//! Hash functions used across the workspace, with no dependencies.
//!
//! * SHA-256: backend binary pinning and Bitcoin-family address checksums.
//! * Keccak-256 (original padding): Monero address checksums.

mod keccak;
mod sha256;

pub use keccak::keccak256;
pub use sha256::{sha256, sha256_hex, sha256d, to_hex, Sha256};

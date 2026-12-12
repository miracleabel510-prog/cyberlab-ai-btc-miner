//! Pinning backend binaries by SHA-256.
//!
//! The app never downloads executables. The user points it at a backend
//! they obtained themselves, confirms its hash once, and every later
//! launch re-hashes the file and refuses to run it if it changed.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

pub use hashes::{sha256_hex, to_hex, Sha256};

/// SHA-256 of a file, as lowercase hex.
pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(to_hex(&hasher.finalize()))
}

#[derive(Debug)]
pub enum IntegrityError {
    Io(io::Error),
    Mismatch { expected: String, actual: String },
}

impl fmt::Display for IntegrityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            IntegrityError::Io(e) => write!(f, "cannot read backend: {e}"),
            IntegrityError::Mismatch { expected, actual } => write!(
                f,
                "backend file changed since you trusted it (expected {}…, found {}…); re-check it before trusting it again",
                &expected[..expected.len().min(12)],
                &actual[..actual.len().min(12)]
            ),
        }
    }
}

impl std::error::Error for IntegrityError {}

/// Check a file against a pinned hash (case-insensitive hex).
pub fn verify_file(path: &Path, expected_hex: &str) -> Result<(), IntegrityError> {
    let actual = sha256_file(path).map_err(IntegrityError::Io)?;
    let expected = expected_hex.trim().to_ascii_lowercase();
    if actual == expected {
        Ok(())
    } else {
        Err(IntegrityError::Mismatch { expected, actual })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_files() {
        let dir = std::env::temp_dir().join(format!("cl-integrity-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("backend.bin");
        std::fs::write(&path, b"abc").unwrap();
        let good = "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD";
        assert!(verify_file(&path, good).is_ok());
        std::fs::write(&path, b"abd").unwrap();
        assert!(matches!(verify_file(&path, good), Err(IntegrityError::Mismatch { .. })));
        assert!(matches!(verify_file(&dir.join("missing"), good), Err(IntegrityError::Io(_))));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

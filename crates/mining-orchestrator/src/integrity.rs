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
    sha256_reader(&mut File::open(path)?)
}

/// SHA-256 of everything a reader yields, as lowercase hex.
pub fn sha256_reader(file: &mut impl Read) -> io::Result<String> {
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
    compare(actual, expected_hex)
}

fn compare(actual: String, expected_hex: &str) -> Result<(), IntegrityError> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    if actual == expected {
        Ok(())
    } else {
        Err(IntegrityError::Mismatch { expected, actual })
    }
}

/// A backend file held open so nobody can change or replace it.
///
/// On Windows the handle is opened with read-only sharing: any attempt to
/// open the file for writing, rename it or delete it fails while this
/// value lives. [`crate::process::spawn_verified`] hashes through this
/// handle and keeps it until the process has been created, which closes
/// the gap between "the file we checked" and "the file we ran".
#[derive(Debug)]
pub struct LockedFile {
    file: File,
}

impl LockedFile {
    pub fn open(path: &Path) -> io::Result<LockedFile> {
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            /// FILE_SHARE_READ: others may read and execute, never write or delete.
            const FILE_SHARE_READ: u32 = 0x0000_0001;
            options.share_mode(FILE_SHARE_READ);
        }
        Ok(LockedFile { file: options.open(path)? })
    }

    /// Hash the locked file and compare it with the pinned value.
    pub fn verify(&mut self, expected_hex: &str) -> Result<(), IntegrityError> {
        use std::io::Seek;
        self.file.rewind().map_err(IntegrityError::Io)?;
        let actual = sha256_reader(&mut self.file).map_err(IntegrityError::Io)?;
        compare(actual, expected_hex)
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

        std::fs::write(&path, b"abc").unwrap();
        let mut locked = LockedFile::open(&path).unwrap();
        assert!(locked.verify(good).is_ok());
        assert!(locked.verify(good).is_ok(), "verifying twice rewinds");
        drop(locked);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The point of the lock: while it is held, the file cannot be
    /// modified, replaced or deleted.
    #[cfg(windows)]
    #[test]
    fn locked_file_cannot_be_changed() {
        let dir = std::env::temp_dir().join(format!("cl-lock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("backend.exe");
        std::fs::write(&path, b"original").unwrap();

        let lock = LockedFile::open(&path).unwrap();
        assert!(std::fs::OpenOptions::new().write(true).open(&path).is_err(), "write must be refused");
        assert!(std::fs::remove_file(&path).is_err(), "delete must be refused");
        assert!(std::fs::rename(&path, dir.join("moved.exe")).is_err(), "rename must be refused");
        assert_eq!(std::fs::read(&path).unwrap(), b"original", "reading is still allowed");
        drop(lock);

        std::fs::write(&path, b"changed").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

//! Windows DPAPI: encrypt small secrets so that only the same Windows user
//! on the same computer can decrypt them.
//!
//! Used for optional pool passwords. The ciphertext is stored in the
//! database; the key never leaves Windows. Copying the database to another
//! machine or user account makes the secret unreadable, which is the point.
//! A fixed application-specific entropy value keeps other programs running
//! as the same user from decrypting the blob by accident.

use std::fmt;

/// Mixed into every encryption so the blob is bound to this application.
#[cfg_attr(not(windows), allow(dead_code))]
const ENTROPY: &[u8] = b"CyberLab AI Miner / pool password / v1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DpapiError {
    Unavailable,
    Failed(String),
}

impl fmt::Display for DpapiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DpapiError::Unavailable => f.write_str("secure storage (Windows DPAPI) is only available on Windows"),
            DpapiError::Failed(e) => write!(f, "secure storage failed: {e}"),
        }
    }
}

impl std::error::Error for DpapiError {}

#[cfg(windows)]
mod imp {
    use super::{DpapiError, ENTROPY};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr() as *mut u8,
        }
    }

    /// Copy the output blob and free it with LocalFree, as DPAPI requires.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as *mut core::ffi::c_void);
        bytes
    }

    pub fn protect(plain: &[u8]) -> Result<Vec<u8>, DpapiError> {
        let input = blob(plain);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: input and entropy point to live slices for the call;
        // DPAPI allocates `out`, which `take` copies and frees.
        unsafe {
            let ok = CryptProtectData(
                &input,
                std::ptr::null(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err(DpapiError::Failed(std::io::Error::last_os_error().to_string()));
            }
            Ok(take(out))
        }
    }

    pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, DpapiError> {
        let input = blob(cipher);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB {
            cbData: 0,
            pbData: std::ptr::null_mut(),
        };
        // SAFETY: as in `protect`.
        unsafe {
            let ok = CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                &entropy,
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            );
            if ok == 0 {
                return Err(DpapiError::Failed(std::io::Error::last_os_error().to_string()));
            }
            Ok(take(out))
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::DpapiError;

    pub fn protect(_plain: &[u8]) -> Result<Vec<u8>, DpapiError> {
        Err(DpapiError::Unavailable)
    }

    pub fn unprotect(_cipher: &[u8]) -> Result<Vec<u8>, DpapiError> {
        Err(DpapiError::Unavailable)
    }
}

/// Encrypt for the current Windows user.
pub fn protect(plain: &[u8]) -> Result<Vec<u8>, DpapiError> {
    imp::protect(plain)
}

/// Decrypt a blob made by [`protect`] for the current Windows user.
pub fn unprotect(cipher: &[u8]) -> Result<Vec<u8>, DpapiError> {
    imp::unprotect(cipher)
}

/// Encrypt a string.
pub fn protect_str(plain: &str) -> Result<Vec<u8>, DpapiError> {
    protect(plain.as_bytes())
}

/// Decrypt to a string.
pub fn unprotect_str(cipher: &[u8]) -> Result<String, DpapiError> {
    let bytes = unprotect(cipher)?;
    String::from_utf8(bytes).map_err(|_| DpapiError::Failed("stored secret is not text".into()))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let secret = "pool-password-ü-123";
        let blob = protect_str(secret).unwrap();
        assert!(!blob.windows(secret.len()).any(|w| w == secret.as_bytes()), "ciphertext must not contain the secret");
        assert_eq!(unprotect_str(&blob).unwrap(), secret);
        let empty = protect(b"").unwrap();
        assert_eq!(unprotect(&empty).unwrap(), b"");
    }

    #[test]
    fn tampering_is_detected() {
        let mut blob = protect_str("secret").unwrap();
        let last = blob.len() - 1;
        blob[last] ^= 0xff;
        assert!(unprotect(&blob).is_err());
        assert!(unprotect(b"not a dpapi blob").is_err());
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn unavailable_elsewhere() {
        assert_eq!(protect(b"x"), Err(DpapiError::Unavailable));
        assert_eq!(unprotect_str(b"x"), Err(DpapiError::Unavailable));
    }
}

//! Ethereum Classic addresses: `0x` + 40 hex digits, with the EIP-55
//! mixed-case checksum (Keccak-256 of the lowercase hex).
//!
//! An address written all in lowercase (or all in uppercase) carries no
//! checksum. It is accepted, because exchanges often show addresses that
//! way, but reported as [`AddressKind::EvmUnchecksummed`] so the app can ask
//! the user to double-check it.

use crate::{AddressError, AddressKind};
use hashes::keccak256;

pub fn validate(addr: &str) -> Result<AddressKind, AddressError> {
    let hex = addr.strip_prefix("0x").ok_or(AddressError::UnknownPrefix)?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(AddressError::InvalidCharacters);
    }
    if hex.len() != 40 {
        return Err(AddressError::WrongLength);
    }
    if hex.bytes().all(|b| b == b'0') {
        return Err(AddressError::BurnAddress);
    }

    let has_lower = hex.bytes().any(|b| b.is_ascii_lowercase());
    let has_upper = hex.bytes().any(|b| b.is_ascii_uppercase());
    if !(has_lower && has_upper) {
        return Ok(AddressKind::EvmUnchecksummed);
    }
    if checksum_case(hex) == hex {
        Ok(AddressKind::EvmChecksummed)
    } else {
        Err(AddressError::BadChecksum)
    }
}

/// The EIP-55 spelling of a 40-digit hex address (without `0x`).
fn checksum_case(hex: &str) -> String {
    let lower = hex.to_ascii_lowercase();
    let hash = keccak256(lower.as_bytes());
    lower
        .chars()
        .enumerate()
        .map(|(i, c)| {
            let nibble = if i % 2 == 0 { hash[i / 2] >> 4 } else { hash[i / 2] & 0x0f };
            if c.is_ascii_alphabetic() && nibble >= 8 {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Test vectors from EIP-55.
    const EIP55: [&str; 4] = [
        "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed",
        "0xfB6916095ca1df60bB79Ce92cE3Ea74c37c5d359",
        "0xdbF03B407c01E7cD3CBea99509d93f8DDDC8C6FB",
        "0xD1220A0cf47c7B9Be7A2E6BA89F429762e7b9aDb",
    ];

    #[test]
    fn eip55_vectors() {
        for a in EIP55 {
            assert_eq!(validate(a), Ok(AddressKind::EvmChecksummed), "{a}");
            assert_eq!(validate(&a.to_ascii_lowercase()), Ok(AddressKind::EvmUnchecksummed));
        }
    }

    #[test]
    fn wrong_case_is_a_typo() {
        // Flip the case of one letter.
        let bad = "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeD";
        assert_eq!(validate(bad), Err(AddressError::BadChecksum));
    }

    #[test]
    fn shape_errors() {
        assert_eq!(validate("5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed"), Err(AddressError::UnknownPrefix));
        assert_eq!(validate("0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAe"), Err(AddressError::WrongLength));
        assert_eq!(validate("0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAeg"), Err(AddressError::InvalidCharacters));
        assert_eq!(validate("0x0000000000000000000000000000000000000000"), Err(AddressError::BurnAddress));
    }
}

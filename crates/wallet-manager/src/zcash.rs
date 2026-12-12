//! Zcash transparent addresses: base58check with a two-byte version.
//!
//! * `t1…` P2PKH: 0x1C 0xB8
//! * `t3…` P2SH:  0x1C 0xBD
//! * testnet: `tm…` 0x1D 0x25, `t2…` 0x1C 0xBA
//!
//! Mining pools pay out to transparent addresses. Shielded (`zs1…`),
//! unified (`u1…`) and TEX (`tex1…`) addresses are refused with a message
//! asking for a transparent address.

use crate::base58check::{self, Base58Error};
use crate::{AddressError, AddressKind};

const P2PKH: [u8; 2] = [0x1c, 0xb8];
const P2SH: [u8; 2] = [0x1c, 0xbd];
const TEST_P2PKH: [u8; 2] = [0x1d, 0x25];
const TEST_P2SH: [u8; 2] = [0x1c, 0xba];

pub fn validate(addr: &str) -> Result<AddressKind, AddressError> {
    let lower = addr.to_ascii_lowercase();
    if ["zs1", "u1", "zc", "tex1"].iter().any(|p| lower.starts_with(p)) {
        return Err(AddressError::NeedsTransparentAddress);
    }
    if !(30..=40).contains(&addr.len()) {
        return Err(AddressError::WrongLength);
    }
    let payload = base58check::decode_check(addr).map_err(|e| match e {
        Base58Error::InvalidCharacter => AddressError::InvalidCharacters,
        Base58Error::TooShort => AddressError::WrongLength,
        Base58Error::BadChecksum => AddressError::BadChecksum,
    })?;
    if payload.len() != 22 {
        return Err(AddressError::WrongLength);
    }
    match [payload[0], payload[1]] {
        P2PKH => Ok(AddressKind::LegacyKeyHash),
        P2SH => Ok(AddressKind::ScriptHash),
        TEST_P2PKH | TEST_P2SH => Err(AddressError::WrongNetwork("testnet")),
        _ => Err(AddressError::UnknownPrefix),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(version: [u8; 2]) -> String {
        base58check::encode_check(&[&version[..], &[0u8; 20]].concat())
    }

    #[test]
    fn transparent_kinds() {
        // Same strings as an independent Python base58check encoder.
        assert_eq!(make(P2PKH), "t1Hsc1LR8yKnbbe3twRp88p6vFfC5t7DLbs");
        assert_eq!(make(P2SH), "t3JZcvsuaXE6ygokL4XUiZSTrQBUoPYFnXJ");
        assert_eq!(validate(&make(P2PKH)), Ok(AddressKind::LegacyKeyHash));
        assert_eq!(validate(&make(P2SH)), Ok(AddressKind::ScriptHash));
        assert_eq!(validate("tm9iMLAuYMzJ6jtFLcA7rzUmfreGuKvr7Ma"), Err(AddressError::WrongNetwork("testnet")));
        assert_eq!(validate("t26YoyZ1iPgiMEWL4zGUm74eVWfhyDMXzY2"), Err(AddressError::WrongNetwork("testnet")));
    }

    #[test]
    fn shielded_is_refused() {
        assert_eq!(validate("zs1z7rejlpsa98s2rrrfkwmaxu53e4ue0ulcrw0h4x5g8jl04tak0d3mm47vdtahatqrlkngh9sly"), Err(AddressError::NeedsTransparentAddress));
        assert_eq!(validate("u1qwerty"), Err(AddressError::NeedsTransparentAddress));
    }

    #[test]
    fn typo() {
        assert_eq!(validate("t1Hsc1LR8yKnbbe3twRp88p6vFfC5t7DLbt"), Err(AddressError::BadChecksum));
    }
}

//! Ergo addresses: Bitcoin-alphabet base58 of
//! `prefix ‖ content ‖ checksum`, where the prefix byte is
//! `network + address type` and the checksum is the first 4 bytes of
//! BLAKE2b-256 over `prefix ‖ content`.
//!
//! * network: 0x00 mainnet, 0x10 testnet
//! * type: 1 = pay-to-public-key (P2PK, 33-byte compressed key; wallet
//!   addresses starting with "9"), 2 = pay-to-script-hash (24 bytes),
//!   3 = pay-to-script (a contract; refused for payouts).

use crate::base58check::{self, Base58Error};
use crate::{AddressError, AddressKind};
use hashes::blake2b256;

const MAINNET: u8 = 0x00;
const TESTNET: u8 = 0x10;
const P2PK: u8 = 0x01;
const P2SH: u8 = 0x02;
const P2S: u8 = 0x03;

pub fn validate(addr: &str) -> Result<AddressKind, AddressError> {
    let data = base58check::decode(addr).map_err(|e| match e {
        Base58Error::InvalidCharacter => AddressError::InvalidCharacters,
        _ => AddressError::WrongLength,
    })?;
    if data.len() < 1 + 4 + 1 {
        return Err(AddressError::WrongLength);
    }
    let (body, checksum) = data.split_at(data.len() - 4);
    if blake2b256(body)[..4] != *checksum {
        return Err(AddressError::BadChecksum);
    }

    let prefix = body[0];
    let content = &body[1..];
    match prefix & 0xf0 {
        MAINNET => {}
        TESTNET => return Err(AddressError::WrongNetwork("testnet")),
        _ => return Err(AddressError::UnknownPrefix),
    }
    match prefix & 0x0f {
        P2PK if content.len() == 33 && matches!(content[0], 0x02 | 0x03) => Ok(AddressKind::ErgoP2pk),
        P2SH if content.len() == 24 => Ok(AddressKind::ErgoP2sh),
        P2PK | P2SH => Err(AddressError::WrongLength),
        P2S => Err(AddressError::UnsupportedAddressType),
        _ => Err(AddressError::UnknownPrefix),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(prefix: u8, content: &[u8]) -> String {
        let mut data = vec![prefix];
        data.extend_from_slice(content);
        let checksum = blake2b256(&data);
        data.extend_from_slice(&checksum[..4]);
        base58check::encode(&data)
    }

    fn key() -> Vec<u8> {
        let mut k = vec![0x02];
        k.extend((0..32u8).map(|i| i.wrapping_mul(37).wrapping_add(11)));
        k
    }

    #[test]
    fn published_address() {
        // Example wallet address from a public Ergo explorer API document.
        assert_eq!(validate("9gqhrGQN3eQmTFAW9J6KNX8ffUhe8BmTesE45b9nBmL7VJohhtY"), Ok(AddressKind::ErgoP2pk));
    }

    #[test]
    fn kinds_and_networks() {
        let p2pk = make(MAINNET | P2PK, &key());
        assert!(p2pk.starts_with('9'));
        assert_eq!(validate(&p2pk), Ok(AddressKind::ErgoP2pk));
        assert_eq!(validate(&make(MAINNET | P2SH, &[7u8; 24])), Ok(AddressKind::ErgoP2sh));
        assert_eq!(validate(&make(MAINNET | P2S, &[1u8; 60])), Err(AddressError::UnsupportedAddressType));
        assert_eq!(validate(&make(TESTNET | P2PK, &key())), Err(AddressError::WrongNetwork("testnet")));
        assert_eq!(validate(&make(MAINNET | P2PK, &key()[..20])), Err(AddressError::WrongLength));
    }

    #[test]
    fn typos() {
        let a = "9gqhrGQN3eQmTFAW9J6KNX8ffUhe8BmTesE45b9nBmL7VJohhtZ";
        assert_eq!(validate(a), Err(AddressError::BadChecksum));
        assert_eq!(validate("9gqhrGQN3eQmTFAW9J6KNX8ffUhe8BmTesE45b9nBmL7VJohht0"), Err(AddressError::InvalidCharacters));
    }
}

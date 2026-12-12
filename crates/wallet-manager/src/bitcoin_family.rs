//! Bitcoin-family addresses: legacy base58check (P2PKH, P2SH) and native
//! SegWit (Bech32 v0, Bech32m v1+). Covers Bitcoin, Litecoin, Dogecoin and
//! Ravencoin, which share the format with different version bytes.

use crate::base58check::{self, Base58Error};
use crate::bech32::{self, Bech32Error};
use crate::{AddressError, AddressKind};

pub struct Network {
    pub p2pkh: &'static [u8],
    pub p2sh: &'static [u8],
    pub testnet_versions: &'static [u8],
    pub segwit_hrp: Option<&'static str>,
    pub testnet_hrps: &'static [&'static str],
    /// Published burn addresses: valid checksums, but coins sent there are
    /// destroyed, so they are refused as payout addresses.
    pub burn: &'static [&'static str],
}

pub const BITCOIN: Network = Network {
    p2pkh: &[0x00],
    p2sh: &[0x05],
    testnet_versions: &[0x6f, 0xc4],
    segwit_hrp: Some("bc"),
    testnet_hrps: &["tb", "bcrt"],
    burn: &[],
};

pub const LITECOIN: Network = Network {
    p2pkh: &[0x30],
    // 0x32 ('M') is current; 0x05 ('3') is the legacy P2SH prefix.
    p2sh: &[0x32, 0x05],
    testnet_versions: &[0x6f, 0xc4, 0x3a],
    segwit_hrp: Some("ltc"),
    testnet_hrps: &["tltc", "rltc"],
    burn: &[],
};

pub const DOGECOIN: Network = Network {
    p2pkh: &[0x1e],
    p2sh: &[0x16],
    testnet_versions: &[0x71, 0xc4],
    segwit_hrp: None,
    testnet_hrps: &[],
    burn: &[],
};

pub const RAVENCOIN: Network = Network {
    p2pkh: &[0x3c],
    p2sh: &[0x7a],
    testnet_versions: &[0x6f, 0xc4],
    segwit_hrp: None,
    testnet_hrps: &[],
    // The asset-layer burn addresses defined by Ravencoin's consensus rules.
    burn: &[
        "RXissueAssetXXXXXXXXXXXXXXXXXhhZGt",
        "RXReissueAssetXXXXXXXXXXXXXXVEFAWu",
        "RXissueSubAssetXXXXXXXXXXXXXWcwhwL",
        "RXissueUniqueAssetXXXXXXXXXXWEAe58",
        "RXissueRestrictedXXXXXXXXXXXXzJZ1q",
        "RXaddTagBurnXXXXXXXXXXXXXXXXZQm5ya",
        "RXBurnXXXXXXXXXXXXXXXXXXXXXXWUo9FV",
    ],
};

fn starts_with_hrp(addr: &str, hrp: &str) -> bool {
    addr.len() > hrp.len() + 1
        && addr[..hrp.len()].eq_ignore_ascii_case(hrp)
        && addr.as_bytes()[hrp.len()] == b'1'
}

pub fn validate(net: &Network, addr: &str) -> Result<AddressKind, AddressError> {
    if net.testnet_hrps.iter().any(|h| starts_with_hrp(addr, h)) {
        return Err(AddressError::WrongNetwork("testnet"));
    }
    if let Some(hrp) = net.segwit_hrp {
        if starts_with_hrp(addr, hrp) {
            return validate_segwit(hrp, addr);
        }
    }
    validate_base58(net, addr)
}

fn validate_segwit(hrp: &str, addr: &str) -> Result<AddressKind, AddressError> {
    match bech32::decode_segwit(hrp, addr) {
        Ok((0, program)) if program.len() == 20 => Ok(AddressKind::SegwitKeyHash),
        Ok((0, _)) => Ok(AddressKind::SegwitScriptHash),
        Ok((1, program)) if program.len() == 32 => Ok(AddressKind::Taproot),
        // Future witness versions are valid but not yet spendable by
        // most wallets; refuse them for payouts.
        Ok(_) => Err(AddressError::UnsupportedAddressType),
        Err(Bech32Error::BadChecksum) | Err(Bech32Error::WrongVariant) => Err(AddressError::BadChecksum),
        Err(Bech32Error::TooLong) | Err(Bech32Error::InvalidProgram) => Err(AddressError::WrongLength),
        Err(_) => Err(AddressError::InvalidCharacters),
    }
}

fn validate_base58(net: &Network, addr: &str) -> Result<AddressKind, AddressError> {
    if net.burn.contains(&addr) {
        return Err(AddressError::BurnAddress);
    }
    if !(25..=35).contains(&addr.len()) {
        return Err(AddressError::WrongLength);
    }
    let payload = base58check::decode_check(addr).map_err(|e| match e {
        Base58Error::InvalidCharacter => AddressError::InvalidCharacters,
        Base58Error::TooShort => AddressError::WrongLength,
        Base58Error::BadChecksum => AddressError::BadChecksum,
    })?;
    if payload.len() != 21 {
        return Err(AddressError::WrongLength);
    }
    let version = payload[0];
    if net.p2pkh.contains(&version) {
        Ok(AddressKind::LegacyKeyHash)
    } else if net.p2sh.contains(&version) {
        Ok(AddressKind::ScriptHash)
    } else if net.testnet_versions.contains(&version) {
        Err(AddressError::WrongNetwork("testnet"))
    } else {
        Err(AddressError::UnknownPrefix)
    }
}

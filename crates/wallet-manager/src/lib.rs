//! Payout addresses.
//!
//! Mining needs only a public payout address. This crate never asks for,
//! stores or accepts seed phrases or private keys, and it refuses input
//! that looks like one so a user cannot paste a secret by mistake.
//!
//! Every coin in the registry is checked, including checksums:
//! * Monero: network prefix, length, base58 blocks, Keccak checksum.
//! * Bitcoin, Litecoin: legacy base58check (P2PKH, P2SH) and native SegWit
//!   (Bech32 v0, Bech32m Taproot).
//! * Dogecoin, Ravencoin: base58check (P2PKH, P2SH). Ravencoin's published
//!   burn addresses are refused.
//! * Ethereum Classic: EIP-55 checksum; all-lowercase addresses have no
//!   checksum and are flagged.
//! * Zcash: transparent t-addresses (pools pay out to these).
//! * Ergo: base58 with a BLAKE2b-256 checksum (P2PK and P2SH).
//!
//! A coin without a validator would return
//! [`AddressError::NotYetSupported`], which fails closed: nothing can be
//! mined to an address we cannot verify.

mod base58check;
mod bech32;
mod bitcoin_family;
mod ergo;
mod evm;
mod monero_base58;
mod zcash;

pub use hashes::keccak256;

use mining_core::CoinId;
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(rename_all = "snake_case")
)]
pub enum AddressKind {
    MoneroStandard,
    MoneroIntegrated,
    MoneroSubaddress,
    /// Base58 pay-to-public-key-hash ("1…", "L…", "D…").
    LegacyKeyHash,
    /// Base58 pay-to-script-hash ("3…", "M…", "9…"/"A…").
    ScriptHash,
    /// Native SegWit v0 key hash (P2WPKH).
    SegwitKeyHash,
    /// Native SegWit v0 script hash (P2WSH).
    SegwitScriptHash,
    /// SegWit v1 (P2TR).
    Taproot,
    /// Ethereum Classic address with a valid EIP-55 checksum.
    EvmChecksummed,
    /// Ethereum Classic address written in one case: no checksum to check.
    EvmUnchecksummed,
    /// Ergo pay-to-public-key (wallet address, "9…").
    ErgoP2pk,
    /// Ergo pay-to-script-hash.
    ErgoP2sh,
}

impl AddressKind {
    pub fn label(self) -> &'static str {
        match self {
            AddressKind::MoneroStandard => "Monero primary address",
            AddressKind::MoneroIntegrated => "Monero integrated address",
            AddressKind::MoneroSubaddress => "Monero subaddress",
            AddressKind::LegacyKeyHash => "Legacy address (P2PKH)",
            AddressKind::ScriptHash => "Script address (P2SH)",
            AddressKind::SegwitKeyHash => "Native SegWit (P2WPKH)",
            AddressKind::SegwitScriptHash => "Native SegWit script (P2WSH)",
            AddressKind::Taproot => "Taproot (P2TR)",
            AddressKind::EvmChecksummed => "Checksummed address (EIP-55)",
            AddressKind::EvmUnchecksummed => "Address without checksum: double-check every character",
            AddressKind::ErgoP2pk => "Wallet address (P2PK)",
            AddressKind::ErgoP2sh => "Script-hash address (P2SH)",
        }
    }

    /// True when the address format has no checksum, so a typo cannot be
    /// detected.
    pub fn unchecked(self) -> bool {
        matches!(self, AddressKind::EvmUnchecksummed)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    Empty,
    LooksLikeSeedPhrase,
    LooksLikePrivateKey,
    InvalidCharacters,
    WrongLength,
    BadChecksum,
    WrongNetwork(&'static str),
    UnknownPrefix,
    UnsupportedAddressType,
    NeedsTransparentAddress,
    BurnAddress,
    NotYetSupported(CoinId),
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AddressError::Empty => f.write_str("address is empty"),
            AddressError::LooksLikeSeedPhrase => f.write_str(
                "this looks like a seed phrase. Never enter it here: mining only needs a public payout address",
            ),
            AddressError::LooksLikePrivateKey => f.write_str(
                "this looks like a private key. Never enter it here: mining only needs a public payout address",
            ),
            AddressError::InvalidCharacters => f.write_str("address contains characters that are not valid"),
            AddressError::WrongLength => f.write_str("address has the wrong length"),
            AddressError::BadChecksum => f.write_str("address checksum does not match; check for a typo"),
            AddressError::WrongNetwork(net) => write!(f, "this is a {net} address; use a mainnet address"),
            AddressError::UnknownPrefix => {
                f.write_str("this address type is not recognised for this coin; check you picked the right coin")
            }
            AddressError::UnsupportedAddressType => {
                f.write_str("this address uses a newer format that payouts don't support yet")
            }
            AddressError::NeedsTransparentAddress => {
                f.write_str("mining pools pay out to transparent addresses; use a t1… or t3… address")
            }
            AddressError::BurnAddress => {
                f.write_str("this is a burn address: coins sent to it are destroyed and can never be spent")
            }
            AddressError::NotYetSupported(c) => {
                write!(f, "{c} payout addresses cannot be verified yet")
            }
        }
    }
}

impl std::error::Error for AddressError {}

/// Refuse anything that looks like a secret.
fn reject_secrets(input: &str) -> Result<(), AddressError> {
    let words: Vec<&str> = input.split_whitespace().collect();
    if words.len() >= 12 && words.iter().all(|w| w.chars().all(|c| c.is_alphabetic())) {
        return Err(AddressError::LooksLikeSeedPhrase);
    }
    let compact = input.trim();
    let hex = compact.strip_prefix("0x").unwrap_or(compact);
    if hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AddressError::LooksLikePrivateKey);
    }
    let lower = compact.to_ascii_lowercase();
    if lower.starts_with("xprv") || lower.starts_with("tprv") {
        return Err(AddressError::LooksLikePrivateKey);
    }
    Ok(())
}

/// Validate a payout address for a coin.
pub fn validate_payout_address(coin: CoinId, address: &str) -> Result<AddressKind, AddressError> {
    reject_secrets(address)?;
    let address = address.trim();
    if address.is_empty() {
        return Err(AddressError::Empty);
    }
    match coin {
        CoinId::Xmr => validate_monero(address),
        CoinId::Btc => bitcoin_family::validate(&bitcoin_family::BITCOIN, address),
        CoinId::Ltc => bitcoin_family::validate(&bitcoin_family::LITECOIN, address),
        CoinId::Doge => bitcoin_family::validate(&bitcoin_family::DOGECOIN, address),
        CoinId::Rvn => bitcoin_family::validate(&bitcoin_family::RAVENCOIN, address),
        CoinId::Etc => evm::validate(address),
        CoinId::Zec => zcash::validate(address),
        CoinId::Erg => ergo::validate(address),
    }
}

fn validate_monero(address: &str) -> Result<AddressKind, AddressError> {
    let expected_bytes = match address.len() {
        95 => 69,
        106 => 77,
        _ => return Err(AddressError::WrongLength),
    };
    let data = monero_base58::decode(address).ok_or(AddressError::InvalidCharacters)?;
    if data.len() != expected_bytes {
        return Err(AddressError::WrongLength);
    }

    let (body, checksum) = data.split_at(data.len() - 4);
    if keccak256(body)[..4] != *checksum {
        return Err(AddressError::BadChecksum);
    }

    // All Monero network prefixes are below 0x80, so the varint is one byte.
    let kind = match (data[0], expected_bytes) {
        (18, 69) => AddressKind::MoneroStandard,
        (42, 69) => AddressKind::MoneroSubaddress,
        (19, 77) => AddressKind::MoneroIntegrated,
        (53 | 54 | 63, _) => return Err(AddressError::WrongNetwork("testnet")),
        (24 | 25 | 36, _) => return Err(AddressError::WrongNetwork("stagenet")),
        _ => return Err(AddressError::UnknownPrefix),
    };
    Ok(kind)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a syntactically valid Monero address from a prefix and keys.
    fn make_address(prefix: u8, keys: &[u8]) -> String {
        let mut data = vec![prefix];
        data.extend_from_slice(keys);
        let checksum = keccak256(&data);
        data.extend_from_slice(&checksum[..4]);
        monero_base58::encode(&data)
    }

    fn keys(n: usize) -> Vec<u8> {
        (0..n).map(|i| (i * 7 + 3) as u8).collect()
    }

    #[test]
    fn monero_general_fund_address_is_valid() {
        // Published donation address of the Monero General Fund.
        let addr = "44AFFq5kSiGBoZ4NMDwYtN18obc8AemS33DBLWs3H7otXft3XjrpDtQGv7SqSsaBYBb98uNbr2VBBEt7f2wfn3RVGQBEP3A";
        assert_eq!(validate_payout_address(CoinId::Xmr, addr), Ok(AddressKind::MoneroStandard));
    }

    #[test]
    fn address_kinds() {
        let standard = make_address(18, &keys(64));
        assert_eq!(standard.len(), 95);
        assert!(standard.starts_with('4'));
        assert_eq!(validate_payout_address(CoinId::Xmr, &standard), Ok(AddressKind::MoneroStandard));

        let sub = make_address(42, &keys(64));
        assert!(sub.starts_with('8'));
        assert_eq!(validate_payout_address(CoinId::Xmr, &sub), Ok(AddressKind::MoneroSubaddress));

        let integrated = make_address(19, &keys(72));
        assert_eq!(integrated.len(), 106);
        assert_eq!(validate_payout_address(CoinId::Xmr, &integrated), Ok(AddressKind::MoneroIntegrated));

        let testnet = make_address(53, &keys(64));
        assert_eq!(validate_payout_address(CoinId::Xmr, &testnet), Err(AddressError::WrongNetwork("testnet")));
        let stagenet = make_address(24, &keys(64));
        assert_eq!(validate_payout_address(CoinId::Xmr, &stagenet), Err(AddressError::WrongNetwork("stagenet")));
    }

    #[test]
    fn typos_are_caught() {
        let addr = make_address(18, &keys(64));
        let mut chars: Vec<char> = addr.chars().collect();
        chars[40] = if chars[40] == 'a' { 'b' } else { 'a' };
        let typo: String = chars.into_iter().collect();
        assert!(matches!(
            validate_payout_address(CoinId::Xmr, &typo),
            Err(AddressError::BadChecksum | AddressError::InvalidCharacters)
        ));

        let with_zero = format!("0{}", &addr[1..]);
        assert_eq!(validate_payout_address(CoinId::Xmr, &with_zero), Err(AddressError::InvalidCharacters));
        assert_eq!(validate_payout_address(CoinId::Xmr, &addr[..94]), Err(AddressError::WrongLength));
        assert_eq!(validate_payout_address(CoinId::Xmr, "  "), Err(AddressError::Empty));
    }

    #[test]
    fn secrets_are_refused() {
        let phrase = "abandon ability able about above absent absorb abstract absurd abuse access accident";
        assert_eq!(validate_payout_address(CoinId::Xmr, phrase), Err(AddressError::LooksLikeSeedPhrase));
        let key = "a".repeat(64);
        assert_eq!(validate_payout_address(CoinId::Xmr, &key), Err(AddressError::LooksLikePrivateKey));
        assert_eq!(
            validate_payout_address(CoinId::Btc, "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi"),
            Err(AddressError::LooksLikePrivateKey)
        );
    }

    #[test]
    fn made_up_addresses_fail() {
        assert!(validate_payout_address(CoinId::Rvn, "RAnyThingAtAll1234567890abcdefgh").is_err());
        assert!(validate_payout_address(CoinId::Etc, "0xNotAnAddress").is_err());
        assert!(validate_payout_address(CoinId::Erg, "9NotAnErgoAddress").is_err());
        assert!(validate_payout_address(CoinId::Zec, "t1NotAZcashAddress").is_err());
    }

    #[test]
    fn every_coin_has_a_validator() {
        for coin in CoinId::ALL {
            assert_ne!(
                validate_payout_address(coin, "x"),
                Err(AddressError::NotYetSupported(coin)),
                "{coin} has no address validator"
            );
        }
    }

    #[test]
    fn ravencoin() {
        use AddressKind::*;
        let addr = |version: u8| base58check::encode_check(&[&[version][..], &[0u8; 20]].concat());
        // Same strings as an independent Python base58check encoder.
        assert_eq!(addr(0x3c), "R9HC5WtHbpoa51NCUAz86XLCmGTbkf45NT");
        assert_eq!(validate_payout_address(CoinId::Rvn, &addr(0x3c)), Ok(LegacyKeyHash));
        assert_eq!(validate_payout_address(CoinId::Rvn, &addr(0x7a)), Ok(ScriptHash));
        assert_eq!(validate_payout_address(CoinId::Rvn, &addr(0x6f)), Err(AddressError::WrongNetwork("testnet")));
        // A Bitcoin address is not a Ravencoin address.
        assert_eq!(
            validate_payout_address(CoinId::Rvn, "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"),
            Err(AddressError::UnknownPrefix)
        );
        // Burn addresses have valid checksums but destroy coins.
        for burn in bitcoin_family::RAVENCOIN.burn {
            assert!(base58check::decode_check(burn).is_ok(), "{burn}");
            assert_eq!(validate_payout_address(CoinId::Rvn, burn), Err(AddressError::BurnAddress));
        }
    }

    #[test]
    fn other_coins_dispatch() {
        assert_eq!(
            validate_payout_address(CoinId::Etc, "0x5aAeb6053F3E94C9b9A09f33669435E7Ef1BeAed"),
            Ok(AddressKind::EvmChecksummed)
        );
        assert_eq!(
            validate_payout_address(CoinId::Erg, "9gqhrGQN3eQmTFAW9J6KNX8ffUhe8BmTesE45b9nBmL7VJohhtY"),
            Ok(AddressKind::ErgoP2pk)
        );
        assert_eq!(
            validate_payout_address(CoinId::Zec, "t1Hsc1LR8yKnbbe3twRp88p6vFfC5t7DLbs"),
            Ok(AddressKind::LegacyKeyHash)
        );
        // 64 hex characters are refused as a possible private key, with or
        // without a 0x prefix.
        assert_eq!(validate_payout_address(CoinId::Etc, &"b".repeat(64)), Err(AddressError::LooksLikePrivateKey));
        assert_eq!(
            validate_payout_address(CoinId::Etc, &format!("0x{}", "c".repeat(64))),
            Err(AddressError::LooksLikePrivateKey)
        );
    }

    #[test]
    fn bitcoin_published_addresses() {
        use AddressKind::*;
        let cases = [
            ("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa", LegacyKeyHash), // genesis block
            ("3J98t1WpEZ73CNmQviecrnyiWrnqRhWNLy", ScriptHash),
            ("BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4", SegwitKeyHash), // BIP 173
            ("bc1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3qccfmv3", SegwitScriptHash),
            ("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0", Taproot), // BIP 350
        ];
        for (addr, kind) in cases {
            assert_eq!(validate_payout_address(CoinId::Btc, addr), Ok(kind), "{addr}");
        }
    }

    #[test]
    fn bitcoin_rejections() {
        // One character changed in the genesis address.
        assert_eq!(
            validate_payout_address(CoinId::Btc, "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNb"),
            Err(AddressError::BadChecksum)
        );
        assert_eq!(
            validate_payout_address(CoinId::Btc, "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx"),
            Err(AddressError::WrongNetwork("testnet"))
        );
        let testnet_legacy = base58check::encode_check(&[&[0x6f][..], &[7u8; 20]].concat());
        assert_eq!(validate_payout_address(CoinId::Btc, &testnet_legacy), Err(AddressError::WrongNetwork("testnet")));
        // A future witness version is valid Bech32m but not accepted for payouts.
        let v2 = bech32::encode_segwit("bc", 2, &[1u8; 16]);
        assert_eq!(validate_payout_address(CoinId::Btc, &v2), Err(AddressError::UnsupportedAddressType));
        // A Bitcoin address is not a Dogecoin address.
        assert_eq!(
            validate_payout_address(CoinId::Doge, "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"),
            Err(AddressError::UnknownPrefix)
        );
    }

    #[test]
    fn litecoin_and_dogecoin() {
        use AddressKind::*;
        let addr = |version: u8| base58check::encode_check(&[&[version][..], &[9u8; 20]].concat());
        let l = addr(0x30);
        assert!(l.starts_with('L'));
        assert_eq!(validate_payout_address(CoinId::Ltc, &l), Ok(LegacyKeyHash));
        let m = addr(0x32);
        assert!(m.starts_with('M'));
        assert_eq!(validate_payout_address(CoinId::Ltc, &m), Ok(ScriptHash));
        let ltc_segwit = bech32::encode_segwit("ltc", 0, &[3u8; 20]);
        assert_eq!(validate_payout_address(CoinId::Ltc, &ltc_segwit), Ok(SegwitKeyHash));
        // Bitcoin SegWit is not Litecoin SegWit.
        assert!(validate_payout_address(CoinId::Ltc, "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4").is_err());

        let d = addr(0x1e);
        assert!(d.starts_with('D'));
        assert_eq!(validate_payout_address(CoinId::Doge, &d), Ok(LegacyKeyHash));
        assert_eq!(validate_payout_address(CoinId::Doge, &addr(0x16)), Ok(ScriptHash));
    }
}

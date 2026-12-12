//! Bitcoin-style base58 (whole-number encoding) with a double-SHA-256
//! checksum, used by legacy Bitcoin, Litecoin and Dogecoin addresses.

use hashes::sha256d;

const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base58Error {
    InvalidCharacter,
    TooShort,
    BadChecksum,
}

fn digit(c: u8) -> Option<u32> {
    ALPHABET.iter().position(|&a| a == c).map(|p| p as u32)
}

pub fn decode(s: &str) -> Result<Vec<u8>, Base58Error> {
    // Big-endian byte accumulator: bytes = bytes * 58 + digit.
    let mut bytes: Vec<u8> = Vec::with_capacity(s.len());
    for c in s.bytes() {
        let mut carry = digit(c).ok_or(Base58Error::InvalidCharacter)?;
        for b in bytes.iter_mut().rev() {
            carry += u32::from(*b) * 58;
            *b = (carry & 0xff) as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.insert(0, (carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    let leading_zeros = s.bytes().take_while(|&c| c == b'1').count();
    let mut out = vec![0u8; leading_zeros];
    out.extend(bytes);
    Ok(out)
}

/// Decode and verify the 4-byte checksum. Returns the payload
/// (version byte(s) + data) without the checksum.
pub fn decode_check(s: &str) -> Result<Vec<u8>, Base58Error> {
    let data = decode(s)?;
    if data.len() < 5 {
        return Err(Base58Error::TooShort);
    }
    let (payload, checksum) = data.split_at(data.len() - 4);
    if sha256d(payload)[..4] != *checksum {
        return Err(Base58Error::BadChecksum);
    }
    Ok(payload.to_vec())
}

#[cfg(test)]
pub fn encode(data: &[u8]) -> String {
    let mut digits: Vec<u8> = Vec::new(); // little-endian base-58 digits
    for &byte in data {
        let mut carry = u32::from(byte);
        for d in digits.iter_mut() {
            carry += u32::from(*d) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let zeros = data.iter().take_while(|&&b| b == 0).count();
    let mut s = "1".repeat(zeros);
    s.extend(digits.iter().rev().map(|&d| ALPHABET[d as usize] as char));
    s
}

#[cfg(test)]
pub fn encode_check(payload: &[u8]) -> String {
    let mut data = payload.to_vec();
    data.extend_from_slice(&sha256d(payload)[..4]);
    encode(&data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        for payload in [vec![], vec![0], vec![0, 0, 1], (0..=255u8).collect::<Vec<_>>()] {
            assert_eq!(decode(&encode(&payload)).unwrap(), payload);
        }
        assert_eq!(encode(b"hello world"), "StV1DL6CwTryKyV");
    }

    #[test]
    fn checksum_is_verified() {
        let good = encode_check(&[0x00; 21]);
        assert_eq!(decode_check(&good).unwrap(), vec![0x00; 21]);
        let mut bad: Vec<char> = good.chars().collect();
        let last = bad.len() - 1;
        bad[last] = if bad[last] == '2' { '3' } else { '2' };
        let bad: String = bad.into_iter().collect();
        assert_eq!(decode_check(&bad), Err(Base58Error::BadChecksum));
        assert_eq!(decode("0OIl"), Err(Base58Error::InvalidCharacter));
    }
}

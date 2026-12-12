//! Bech32 (BIP 173) and Bech32m (BIP 350) for native SegWit addresses.

const CHARSET: &[u8; 32] = b"qpzry9x8gf2tvdw0s3jn54khce6mua7l";
const GENERATOR: [u32; 5] = [0x3b6a_57b2, 0x2650_8e6d, 0x1ea1_19fa, 0x3d42_33dd, 0x2a14_62b3];
const BECH32_CONST: u32 = 1;
const BECH32M_CONST: u32 = 0x2bc8_30a3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variant {
    Bech32,
    Bech32m,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bech32Error {
    TooLong,
    MixedCase,
    NoSeparator,
    InvalidCharacter,
    BadChecksum,
    WrongHrp,
    InvalidProgram,
    WrongVariant,
}

fn polymod(values: impl IntoIterator<Item = u8>) -> u32 {
    let mut chk: u32 = 1;
    for v in values {
        let top = chk >> 25;
        chk = ((chk & 0x01ff_ffff) << 5) ^ u32::from(v);
        for (i, g) in GENERATOR.iter().enumerate() {
            if (top >> i) & 1 == 1 {
                chk ^= g;
            }
        }
    }
    chk
}

fn hrp_expand(hrp: &str) -> Vec<u8> {
    let mut v: Vec<u8> = hrp.bytes().map(|c| c >> 5).collect();
    v.push(0);
    v.extend(hrp.bytes().map(|c| c & 31));
    v
}

/// Decode to (human-readable part, 5-bit data without checksum, variant).
pub fn decode(s: &str) -> Result<(String, Vec<u8>, Variant), Bech32Error> {
    if s.len() > 90 {
        return Err(Bech32Error::TooLong);
    }
    let has_lower = s.bytes().any(|c| c.is_ascii_lowercase());
    let has_upper = s.bytes().any(|c| c.is_ascii_uppercase());
    if has_lower && has_upper {
        return Err(Bech32Error::MixedCase);
    }
    let s = s.to_ascii_lowercase();
    let pos = s.rfind('1').ok_or(Bech32Error::NoSeparator)?;
    if pos == 0 || pos + 7 > s.len() {
        return Err(Bech32Error::NoSeparator);
    }
    let (hrp, rest) = (&s[..pos], &s[pos + 1..]);
    if !hrp.bytes().all(|c| (33..=126).contains(&c)) {
        return Err(Bech32Error::InvalidCharacter);
    }
    let data: Vec<u8> = rest
        .bytes()
        .map(|c| CHARSET.iter().position(|&x| x == c).map(|p| p as u8))
        .collect::<Option<_>>()
        .ok_or(Bech32Error::InvalidCharacter)?;
    let variant = match polymod(hrp_expand(hrp).into_iter().chain(data.iter().copied())) {
        BECH32_CONST => Variant::Bech32,
        BECH32M_CONST => Variant::Bech32m,
        _ => return Err(Bech32Error::BadChecksum),
    };
    Ok((hrp.to_string(), data[..data.len() - 6].to_vec(), variant))
}

fn convert_bits(data: &[u8], from: u32, to: u32, pad: bool) -> Option<Vec<u8>> {
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let max = (1u32 << to) - 1;
    let mut out = Vec::new();
    for &v in data {
        let v = u32::from(v);
        if v >> from != 0 {
            return None;
        }
        acc = (acc << from) | v;
        bits += from;
        while bits >= to {
            bits -= to;
            out.push(((acc >> bits) & max) as u8);
        }
    }
    if pad {
        if bits > 0 {
            out.push(((acc << (to - bits)) & max) as u8);
        }
    } else if bits >= from || ((acc << (to - bits)) & max) != 0 {
        return None;
    }
    Some(out)
}

/// Decode a SegWit address for `expected_hrp`. Returns (version, program).
pub fn decode_segwit(expected_hrp: &str, addr: &str) -> Result<(u8, Vec<u8>), Bech32Error> {
    let (hrp, data, variant) = decode(addr)?;
    if hrp != expected_hrp {
        return Err(Bech32Error::WrongHrp);
    }
    let (&version, program5) = data.split_first().ok_or(Bech32Error::InvalidProgram)?;
    if version > 16 {
        return Err(Bech32Error::InvalidProgram);
    }
    let program = convert_bits(program5, 5, 8, false).ok_or(Bech32Error::InvalidProgram)?;
    if !(2..=40).contains(&program.len()) {
        return Err(Bech32Error::InvalidProgram);
    }
    if version == 0 && program.len() != 20 && program.len() != 32 {
        return Err(Bech32Error::InvalidProgram);
    }
    let expected = if version == 0 { Variant::Bech32 } else { Variant::Bech32m };
    if variant != expected {
        return Err(Bech32Error::WrongVariant);
    }
    Ok((version, program))
}

#[cfg(test)]
pub fn encode_segwit(hrp: &str, version: u8, program: &[u8]) -> String {
    let mut data = vec![version];
    data.extend(convert_bits(program, 8, 5, true).expect("8-bit input"));
    let constant = if version == 0 { BECH32_CONST } else { BECH32M_CONST };
    let mut values = hrp_expand(hrp);
    values.extend(&data);
    values.extend([0u8; 6]);
    let pm = polymod(values) ^ constant;
    let checksum = (0..6).map(|i| ((pm >> (5 * (5 - i))) & 31) as u8);
    let mut s = format!("{hrp}1");
    s.extend(data.into_iter().chain(checksum).map(|d| CHARSET[d as usize] as char));
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bip173_and_bip350_valid_vectors() {
        let (v, p) = decode_segwit("bc", "BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4").unwrap();
        assert_eq!((v, p.len()), (0, 20));
        let (v, p) = decode_segwit("bc", "bc1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3qccfmv3").unwrap();
        assert_eq!((v, p.len()), (0, 32));
        let (v, p) = decode_segwit("bc", "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0").unwrap();
        assert_eq!((v, p.len()), (1, 32));
    }

    #[test]
    fn wrong_checksum_variant_is_rejected() {
        // Version 0 must use Bech32: re-encode a v0 program with Bech32m.
        let program = [0x75u8; 20];
        let good = encode_segwit("bc", 0, &program);
        assert_eq!(decode_segwit("bc", &good).unwrap(), (0, program.to_vec()));
        let (_, data, _) = decode(&good).unwrap();
        let mut values = hrp_expand("bc");
        values.extend(&data);
        values.extend([0u8; 6]);
        let pm = polymod(values) ^ BECH32M_CONST;
        let mut forged = String::from("bc1");
        forged.extend(data.iter().copied().chain((0..6).map(|i| ((pm >> (5 * (5 - i))) & 31) as u8)).map(|d| CHARSET[d as usize] as char));
        assert_eq!(decode_segwit("bc", &forged), Err(Bech32Error::WrongVariant));
    }

    #[test]
    fn rejects_malformed_input() {
        assert_eq!(decode_segwit("bc", "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5"), Err(Bech32Error::BadChecksum));
        assert_eq!(decode_segwit("bc", "bc1QW508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"), Err(Bech32Error::MixedCase));
        assert_eq!(decode_segwit("bc", "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx"), Err(Bech32Error::WrongHrp));
        // 'b' is not in the Bech32 character set.
        assert_eq!(decode_segwit("bc", "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3tb"), Err(Bech32Error::InvalidCharacter));
    }

    #[test]
    fn round_trips() {
        for (hrp, v, len) in [("bc", 0u8, 20usize), ("bc", 0, 32), ("bc", 1, 32), ("ltc", 0, 20), ("bc", 16, 2)] {
            let program: Vec<u8> = (0..len as u8).collect();
            let addr = encode_segwit(hrp, v, &program);
            assert_eq!(decode_segwit(hrp, &addr).unwrap(), (v, program), "{addr}");
        }
    }
}

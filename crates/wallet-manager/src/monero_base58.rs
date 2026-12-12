//! Monero's block-based base58: 8-byte blocks encode to 11 characters,
//! and a final partial block of n bytes encodes to ENCODED_SIZES[n].

const ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
const FULL_BLOCK: usize = 8;
const FULL_ENCODED: usize = 11;
const ENCODED_SIZES: [usize; 9] = [0, 2, 3, 5, 6, 7, 9, 10, 11];

fn digit(c: u8) -> Option<u128> {
    ALPHABET.iter().position(|&a| a == c).map(|p| p as u128)
}

fn decode_block(chars: &[u8], out_len: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut num: u128 = 0;
    for &c in chars {
        num = num.checked_mul(58)?.checked_add(digit(c)?)?;
    }
    if num >> (8 * out_len) != 0 {
        return None; // overflows the block
    }
    let bytes = num.to_be_bytes();
    out.extend_from_slice(&bytes[16 - out_len..]);
    Some(())
}

pub fn decode(s: &str) -> Option<Vec<u8>> {
    let b = s.as_bytes();
    let full_blocks = b.len() / FULL_ENCODED;
    let rem_chars = b.len() % FULL_ENCODED;
    let rem_bytes = ENCODED_SIZES.iter().position(|&n| n == rem_chars)?;

    let mut out = Vec::with_capacity(full_blocks * FULL_BLOCK + rem_bytes);
    for i in 0..full_blocks {
        decode_block(&b[i * FULL_ENCODED..(i + 1) * FULL_ENCODED], FULL_BLOCK, &mut out)?;
    }
    if rem_chars > 0 {
        decode_block(&b[full_blocks * FULL_ENCODED..], rem_bytes, &mut out)?;
    }
    Some(out)
}

#[cfg(test)]
fn encode_block(block: &[u8], out: &mut String) {
    let mut num = block.iter().fold(0u128, |acc, &x| (acc << 8) | x as u128);
    let width = ENCODED_SIZES[block.len()];
    let mut chars = vec![ALPHABET[0]; width];
    for slot in chars.iter_mut().rev() {
        *slot = ALPHABET[(num % 58) as usize];
        num /= 58;
    }
    out.push_str(std::str::from_utf8(&chars).expect("alphabet is ASCII"));
}

#[cfg(test)]
pub fn encode(data: &[u8]) -> String {
    let mut out = String::new();
    for block in data.chunks(FULL_BLOCK) {
        encode_block(block, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_partial_block_size() {
        for len in 0..=40 {
            let data: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
            let encoded = encode(&data);
            assert_eq!(decode(&encoded).as_deref(), Some(&data[..]), "len {len}");
        }
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(decode("0"), None); // '0' is not in the alphabet
        assert_eq!(decode("1"), None); // 1 char is not a valid block size
        assert_eq!(decode("zz"), None); // 57*58+57 > 255: overflows a 1-byte block
    }
}

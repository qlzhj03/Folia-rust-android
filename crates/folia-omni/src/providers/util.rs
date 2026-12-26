// Crypto and parsing helpers shared by the platform providers.

use std::time::{SystemTime, UNIX_EPOCH};

use aes::Aes128;
use aes::cipher::{BlockCipherEncrypt, KeyInit};
use md5::{Digest, Md5};

pub(crate) fn md5_hex(text: &str) -> String {
    hex(&Md5::digest(text.as_bytes()), false)
}

pub(crate) fn hex(bytes: &[u8], upper: bool) -> String {
    let digits: &[u8; 16] = if upper { b"0123456789ABCDEF" } else { b"0123456789abcdef" };
    bytes
        .iter()
        .flat_map(|byte| [digits[usize::from(byte >> 4)], digits[usize::from(byte & 15)]])
        .map(char::from)
        .collect()
}

/// Random bytes from the standard library's per-process random hasher keys and the clock.
pub(crate) fn random_bytes(len: usize) -> Vec<u8> {
    use std::hash::{BuildHasher, Hasher};
    let mut bytes = Vec::with_capacity(len + 8);
    let mut round = 0u64;
    while bytes.len() < len {
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        hasher.write_u64(round);
        hasher.write_u128(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos());
        bytes.extend_from_slice(&hasher.finish().to_be_bytes());
        round += 1;
    }
    bytes.truncate(len);
    bytes
}

/// AES-128-CBC with PKCS#7.
pub(crate) fn cbc_encrypt(key: &[u8], iv: &[u8], plain: &[u8]) -> Vec<u8> {
    let Ok(cipher) = Aes128::new_from_slice(key) else { return Vec::new() };
    let mut message = plain.to_vec();
    let pad = 16 - message.len() % 16;
    message.extend(std::iter::repeat_n(pad as u8, pad));
    let mut previous = [0u8; 16];
    previous.copy_from_slice(iv);
    for block in message.as_chunks_mut::<16>().0 {
        for (byte, prior) in block.iter_mut().zip(previous) {
            *byte ^= prior;
        }
        cipher.encrypt_block(block.into());
        previous = *block;
    }
    message
}

/// `Date.parse` of `YYYY-MM-DD` in milliseconds since the epoch.
pub(crate) fn date_millis(text: &str) -> Option<i64> {
    let mut parts = text.get(..10)?.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    Some((era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468) * 86_400_000)
}

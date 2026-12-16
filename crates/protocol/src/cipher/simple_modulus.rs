//! The block cipher of the original: 8 bytes in clear are 11 on the wire.

use super::CipherError;
use super::keys::Key;

pub(super) const CLEAR_BLOCK: usize = 8;
pub(super) const WIRE_BLOCK: usize = 11;
const WORD_BITS: u32 = 18;
const TOTAL_BITS: u32 = 88;
const CHECKSUM_START: u8 = 0xF8;
const LENGTH_MASK: u8 = 0x3D;

fn checksum(clear: &[u8; CLEAR_BLOCK]) -> u8 {
    clear.iter().fold(CHECKSUM_START, |sum, byte| sum ^ byte)
}

fn words_of(clear: &[u8; CLEAR_BLOCK]) -> [u32; 4] {
    let (pairs, _) = clear.as_chunks::<2>();
    let mut words = [0; 4];
    for (word, pair) in words.iter_mut().zip(pairs) {
        *word = u32::from(u16::from_le_bytes(*pair));
    }
    words
}

/// `used` is how many of the 8 bytes mean something; the rest is padding.
pub(super) fn encrypt_block(key: &Key, clear: &[u8; CLEAR_BLOCK], used: u8) -> [u8; WIRE_BLOCK] {
    let mut words = words_of(clear);
    let mut carry = 0;
    for (lane, word) in words.iter_mut().enumerate() {
        let chained = key.xor[lane] ^ *word ^ carry;
        *word = chained.wrapping_mul(key.multiplier[lane]) % key.modulus[lane];
        carry = *word & 0xFFFF;
    }
    let mut low = words[3] & 0xFFFF;
    for lane in (0..3).rev() {
        let before = words[lane];
        words[lane] = before ^ key.xor[lane] ^ low;
        low = before & 0xFFFF;
    }
    let sum = checksum(clear);
    pack(words, u16::from_be_bytes([used ^ LENGTH_MASK ^ sum, sum]))
}

/// Four words of 18 bits and the 16 bits of the tail, one after the other, high bit first.
fn pack(words: [u32; 4], tail: u16) -> [u8; WIRE_BLOCK] {
    let mut bits: u128 = 0;
    for word in words {
        bits = (bits << 8) | u128::from(word & 0xFF);
        bits = (bits << 8) | u128::from((word >> 8) & 0xFF);
        bits = (bits << 2) | u128::from((word >> 16) & 0b11);
    }
    bits = (bits << 16) | u128::from(tail);
    let bytes = bits.to_be_bytes();
    let mut block = [0; WIRE_BLOCK];
    block.copy_from_slice(&bytes[bytes.len() - WIRE_BLOCK..]);
    block
}

fn unpack(block: &[u8; WIRE_BLOCK]) -> ([u32; 4], [u8; 2]) {
    let mut bytes = [0; 16];
    bytes[16 - WIRE_BLOCK..].copy_from_slice(block);
    let bits = u128::from_be_bytes(bytes);
    let take =
        |from: u32, count: u32| u32::try_from((bits >> (TOTAL_BITS - from - count)) & ((1 << count) - 1)).unwrap_or(0);
    let mut words = [0; 4];
    for (lane, word) in words.iter_mut().enumerate() {
        let from = u32::try_from(lane).unwrap_or(0) * WORD_BITS;
        *word = take(from, 8) | take(from + 8, 8) << 8 | take(from + 16, 2) << 16;
    }
    let tail = [take(72, 8), take(80, 8)].map(|byte| u8::try_from(byte).unwrap_or(0));
    (words, tail)
}

/// The 8 bytes and how many of them mean something.
pub(super) fn decrypt_block(key: &Key, block: &[u8; WIRE_BLOCK]) -> Result<([u8; CLEAR_BLOCK], u8), CipherError> {
    let (mut words, [length_byte, sum]) = unpack(block);
    let mut low = words[3] & 0xFFFF;
    for lane in (0..3).rev() {
        words[lane] ^= key.xor[lane] ^ low;
        low = words[lane] & 0xFFFF;
    }
    let mut clear = [0; CLEAR_BLOCK];
    let mut carry = 0;
    for (lane, pair) in clear.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        let word = words[lane];
        let value = word.wrapping_mul(key.multiplier[lane]) % key.modulus[lane];
        *pair = u16::try_from((value ^ key.xor[lane] ^ carry) & 0xFFFF)
            .unwrap_or(0)
            .to_le_bytes();
        carry = word & 0xFFFF;
    }
    if sum != checksum(&clear) {
        return Err(CipherError::BadChecksum);
    }
    Ok((clear, length_byte ^ sum ^ LENGTH_MASK))
}

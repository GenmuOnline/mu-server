//! The XOR that chains each byte of a client packet to the one before it.

use super::keys::XOR32;

/// Undoes it on `bytes[start..]`; the byte before `start` is the opcode and stays clear.
pub(super) fn remove(bytes: &mut [u8], start: usize) {
    for index in (start..bytes.len()).rev() {
        bytes[index] ^= XOR32[index % XOR32.len()] ^ bytes[index - 1];
    }
}

/// Does it on `bytes[start..]`.
#[cfg(feature = "client")]
pub(super) fn add(bytes: &mut [u8], start: usize) {
    for index in start..bytes.len() {
        bytes[index] ^= XOR32[index % XOR32.len()] ^ bytes[index - 1];
    }
}

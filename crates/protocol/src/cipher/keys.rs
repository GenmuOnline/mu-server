//! The constants of the original cipher, as OpenMU (MIT) publishes them for clients before season 6.

/// One lane of each of the four per block: the key of a direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Key {
    pub modulus: [u32; 4],
    pub multiplier: [u32; 4],
    pub xor: [u32; 4],
}

/// What the server reads: the client's blocks (`Dec1.dat`).
pub(super) const OPEN_CLIENT_BLOCKS: Key = Key {
    modulus: [128_079, 164_742, 70_235, 106_898],
    multiplier: [31_544, 2_047, 57_011, 10_183],
    xor: [48_413, 46_165, 15_171, 37_433],
};

/// What the server writes: the blocks the client reads (`Enc2.dat`).
pub(super) const SEAL_SERVER_BLOCKS: Key = Key {
    modulus: [73_326, 109_989, 98_843, 171_058],
    multiplier: [13_169, 19_036, 35_482, 29_587],
    xor: [62_004, 64_409, 35_374, 64_599],
};

/// Applied by the client to every packet it sends to the world.
pub(super) const XOR32: [u8; 32] = [
    0xE7, 0x6D, 0x3A, 0x89, 0xBC, 0xB2, 0x9F, 0x73, 0x23, 0xA8, 0xFE, 0xB6, 0x49, 0x5D, 0x39, 0x5D, 0x8A, 0xCB, 0x63,
    0x8D, 0xEA, 0x7D, 0x2B, 0x5F, 0xC3, 0xB1, 0xE9, 0x83, 0x29, 0x51, 0xE8, 0x56,
];

#[cfg(feature = "client")]
impl Key {
    /// The other side of the same blocks: the client's key is the inverse of the server's.
    pub fn inverse(self) -> Key {
        let mut multiplier = self.multiplier;
        for (number, modulus) in multiplier.iter_mut().zip(self.modulus) {
            *number = inverse_modulo(*number, modulus);
        }
        Key { multiplier, ..self }
    }
}

#[cfg(feature = "client")]
fn inverse_modulo(number: u32, modulus: u32) -> u32 {
    let (mut previous, mut current) = (i64::from(modulus), i64::from(number));
    let (mut previous_factor, mut factor) = (0_i64, 1_i64);
    while current != 0 {
        let quotient = previous / current;
        (previous, current) = (current, previous - quotient * current);
        (previous_factor, factor) = (factor, previous_factor - quotient * factor);
    }
    u32::try_from(previous_factor.rem_euclid(i64::from(modulus))).unwrap_or(0)
}

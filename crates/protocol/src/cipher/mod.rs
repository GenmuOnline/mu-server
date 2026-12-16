//! What the world adds to the packets of one client: SimpleModulus blocks for the C3 and C4, and the client's XOR32.

mod keys;
mod simple_modulus;
mod xor32;

use bytes::Bytes;

use crate::{Kind, Packet};
use keys::{Key, OPEN_CLIENT_BLOCKS, SEAL_SERVER_BLOCKS};
use simple_modulus::{CLEAR_BLOCK, WIRE_BLOCK, decrypt_block, encrypt_block};

const LARGEST_C3: usize = 0xFF;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CipherError {
    #[error("expected serial {expected} but the packet carries {found}")]
    WrongSerial { expected: u8, found: u8 },
    #[error("a block does not add up: it was changed, or sent with other keys")]
    BadChecksum,
    #[error("{length} bytes cannot be the blocks of one packet")]
    BadLength { length: usize },
}

/// Turns what arrives from one connection into logical packets.
struct Opener {
    key: Key,
    xor32: bool,
    next_serial: u8,
}

impl Opener {
    fn open(&mut self, packet: Packet) -> Result<Packet, CipherError> {
        match packet.kind() {
            Kind::C1 | Kind::C2 => Ok(self.without_xor32(packet.kind(), packet.as_bytes().to_vec())),
            Kind::C3 | Kind::C4 => self.decrypt(&packet),
        }
    }

    fn without_xor32(&self, kind: Kind, mut bytes: Vec<u8>) -> Packet {
        if self.xor32 {
            xor32::remove(&mut bytes, kind.code_offset() + 1);
        }
        Packet::from_checked(kind, Bytes::from(bytes))
    }

    fn decrypt(&mut self, packet: &Packet) -> Result<Packet, CipherError> {
        let kind = packet.kind();
        let clear = self.decrypt_blocks(&packet.as_bytes()[kind.code_offset()..])?;
        let (serial, content) = match clear.as_slice() {
            [serial, content @ ..] if !content.is_empty() => (*serial, content),
            _ => return Err(CipherError::BadLength { length: clear.len() }),
        };
        if serial != self.next_serial {
            return Err(CipherError::WrongSerial {
                expected: self.next_serial,
                found: serial,
            });
        }
        self.next_serial = self.next_serial.wrapping_add(1);
        let mut bytes = header_for(kind, content.len() + kind.code_offset())?;
        bytes.extend_from_slice(content);
        Ok(self.without_xor32(kind, bytes))
    }

    /// The meaningful bytes of every block; only the last one may be partly padding.
    fn decrypt_blocks(&self, payload: &[u8]) -> Result<Vec<u8>, CipherError> {
        let (blocks, rest) = payload.as_chunks::<WIRE_BLOCK>();
        let bad_length = CipherError::BadLength { length: payload.len() };
        if blocks.is_empty() || !rest.is_empty() {
            return Err(bad_length);
        }
        let mut clear = Vec::with_capacity(blocks.len() * CLEAR_BLOCK);
        for (index, block) in blocks.iter().enumerate() {
            let (bytes, used) = decrypt_block(&self.key, block)?;
            let used = usize::from(used);
            let is_last = index + 1 == blocks.len();
            if used == 0 || used > CLEAR_BLOCK || (!is_last && used != CLEAR_BLOCK) {
                return Err(bad_length);
            }
            clear.extend_from_slice(&bytes[..used]);
        }
        Ok(clear)
    }
}

/// The header of a logical packet of this kind that is `length` bytes long.
fn header_for(kind: Kind, length: usize) -> Result<Vec<u8>, CipherError> {
    let too_long = || CipherError::BadLength { length };
    let mut header = vec![kind.header_byte()];
    match kind {
        Kind::C1 | Kind::C3 => header.push(u8::try_from(length).map_err(|_| too_long())?),
        Kind::C2 | Kind::C4 => header.extend_from_slice(&u16::try_from(length).map_err(|_| too_long())?.to_be_bytes()),
    }
    Ok(header)
}

/// Turns the logical packets for one connection into what travels.
struct Sealer {
    key: Key,
    xor32: bool,
    next_serial: u8,
}

impl Sealer {
    fn seal(&mut self, packet: Packet) -> Result<Packet, CipherError> {
        let kind = packet.kind();
        let mut bytes = packet.as_bytes().to_vec();
        if self.xor32 {
            xor32::add(&mut bytes, kind.code_offset() + 1);
        }
        match kind {
            Kind::C1 | Kind::C2 => Ok(Packet::from_checked(kind, Bytes::from(bytes))),
            Kind::C3 | Kind::C4 => self.encrypt(&bytes[kind.code_offset()..]),
        }
    }

    fn encrypt(&mut self, content: &[u8]) -> Result<Packet, CipherError> {
        let mut clear = vec![self.next_serial];
        clear.extend_from_slice(content);
        let mut blocks = Vec::new();
        for chunk in clear.chunks(CLEAR_BLOCK) {
            let mut block = [0; CLEAR_BLOCK];
            block[..chunk.len()].copy_from_slice(chunk);
            let used = u8::try_from(chunk.len()).unwrap_or(0);
            blocks.extend_from_slice(&encrypt_block(&self.key, &block, used));
        }
        let kind = if blocks.len() + Kind::C3.code_offset() <= LARGEST_C3 {
            Kind::C3
        } else {
            Kind::C4
        };
        let mut bytes = header_for(kind, blocks.len() + kind.code_offset())?;
        bytes.extend_from_slice(&blocks);
        self.next_serial = self.next_serial.wrapping_add(1);
        Ok(Packet::from_checked(kind, Bytes::from(bytes)))
    }
}

/// What one client sends to the world.
pub struct Inbound(Opener);

impl Inbound {
    pub fn new() -> Inbound {
        Inbound(Opener {
            key: OPEN_CLIENT_BLOCKS,
            xor32: true,
            next_serial: 0,
        })
    }

    /// A C3 or C4 comes out as a C3 or C4 with its real length; a C1 or C2 only loses its XOR32.
    pub fn open(&mut self, packet: Packet) -> Result<Packet, CipherError> {
        self.0.open(packet)
    }
}

impl Default for Inbound {
    fn default() -> Inbound {
        Inbound::new()
    }
}

/// What the world sends to one client.
pub struct Outbound(Sealer);

impl Outbound {
    pub fn new() -> Outbound {
        Outbound(Sealer {
            key: SEAL_SERVER_BLOCKS,
            xor32: false,
            next_serial: 0,
        })
    }

    /// A C3 or C4 is encrypted with the next serial; a C1 or C2 goes as it is.
    pub fn seal(&mut self, packet: Packet) -> Result<Packet, CipherError> {
        self.0.seal(packet)
    }
}

impl Default for Outbound {
    fn default() -> Outbound {
        Outbound::new()
    }
}

/// The other end of the connection, to test the world with.
#[cfg(feature = "client")]
pub mod client {
    use super::{CipherError, Key, OPEN_CLIENT_BLOCKS, Opener, Packet, SEAL_SERVER_BLOCKS, Sealer};

    /// What the client sends.
    pub struct Outbound(Sealer);

    impl Outbound {
        pub fn new() -> Outbound {
            Outbound(Sealer {
                key: Key::inverse(OPEN_CLIENT_BLOCKS),
                xor32: true,
                next_serial: 0,
            })
        }

        pub fn seal(&mut self, packet: Packet) -> Result<Packet, CipherError> {
            self.0.seal(packet)
        }
    }

    impl Default for Outbound {
        fn default() -> Outbound {
            Outbound::new()
        }
    }

    /// What the client receives.
    pub struct Inbound(Opener);

    impl Inbound {
        pub fn new() -> Inbound {
            Inbound(Opener {
                key: Key::inverse(SEAL_SERVER_BLOCKS),
                xor32: false,
                next_serial: 0,
            })
        }

        pub fn open(&mut self, packet: Packet) -> Result<Packet, CipherError> {
            self.0.open(packet)
        }
    }

    impl Default for Inbound {
        fn default() -> Inbound {
            Inbound::new()
        }
    }
}

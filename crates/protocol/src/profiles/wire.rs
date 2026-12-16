//! What the generated code of every profile stands on: reading and writing fields by position.

use crate::{Kind, Packet, PacketError};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("{message} needs {needed} bytes but has {found}")]
    Truncated {
        message: &'static str,
        needed: usize,
        found: usize,
    },
    #[error("{message} says {count} entries in {field} but carries {bytes} bytes of them")]
    WrongCount {
        message: &'static str,
        field: &'static str,
        count: usize,
        bytes: usize,
    },
    #[error("{field} of {message} is not text")]
    NotText { message: &'static str, field: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    #[error("{field} of {message} is {length} bytes long and only {max} fit")]
    TextTooLong {
        message: &'static str,
        field: &'static str,
        length: usize,
        max: usize,
    },
    #[error("{count} entries do not fit in {field} of {message}")]
    TooMany {
        message: &'static str,
        field: &'static str,
        count: usize,
    },
    #[error(transparent)]
    Packet(#[from] PacketError),
}

/// Whether the packet is the message with this header, code and subcode; a missing subcode is left to `Reader::new`.
pub fn is(packet: &Packet, kind: Kind, code: u8, subcode: Option<u8>) -> bool {
    let same_subcode = match subcode {
        Some(expected) => packet.body().first().is_none_or(|found| *found == expected),
        None => true,
    };
    packet.kind() == kind && packet.code() == code && same_subcode
}

/// How many entries a list has, in the number the field holds.
pub fn count<T: TryFrom<usize>>(message: &'static str, field: &'static str, count: usize) -> Result<T, WriteError> {
    T::try_from(count).map_err(|_| WriteError::TooMany { message, field, count })
}

/// Fields of a packet that is long enough, read by position from its first byte.
pub struct Reader<'a> {
    message: &'static str,
    bytes: &'a [u8],
}

impl<'a> Reader<'a> {
    pub fn new(packet: &'a Packet, message: &'static str, needed: usize) -> Result<Reader<'a>, ReadError> {
        let bytes = packet.as_bytes();
        if bytes.len() < needed {
            return Err(ReadError::Truncated {
                message,
                needed,
                found: bytes.len(),
            });
        }
        Ok(Reader { message, bytes })
    }

    pub fn u8(&self, at: usize) -> u8 {
        self.bytes[at]
    }

    pub fn u16_le(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]])
    }

    pub fn u16_be(&self, at: usize) -> u16 {
        u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]])
    }

    /// Up to the first zero of the field.
    pub fn text(&self, at: usize, length: usize, field: &'static str) -> Result<String, ReadError> {
        let slot = &self.bytes[at..at + length];
        let end = slot.iter().position(|byte| *byte == 0).unwrap_or(length);
        let text = &slot[..end];
        if text.is_ascii() {
            Ok(String::from_utf8_lossy(text).into_owned())
        } else {
            Err(ReadError::NotText {
                message: self.message,
                field,
            })
        }
    }

    /// The packet ends exactly where `count` entries of `stride` bytes, from `start`, end.
    pub fn check_list(&self, field: &'static str, count: usize, start: usize, stride: usize) -> Result<(), ReadError> {
        let carried = self.bytes.len() - start;
        if count.checked_mul(stride) == Some(carried) {
            return Ok(());
        }
        Err(ReadError::WrongCount {
            message: self.message,
            field,
            count,
            bytes: carried,
        })
    }
}

/// A packet being filled in by position; what no field sets stays zero.
pub struct Writer {
    message: &'static str,
    kind: Kind,
    bytes: Vec<u8>,
}

impl Writer {
    pub fn new(message: &'static str, kind: Kind, length: usize, code: u8, subcode: Option<u8>) -> Writer {
        let mut bytes = vec![0; length];
        let code_at = match kind {
            Kind::C1 | Kind::C3 => 2,
            Kind::C2 | Kind::C4 => 3,
        };
        put(&mut bytes, code_at, &[code]);
        if let Some(subcode) = subcode {
            put(&mut bytes, code_at + 1, &[subcode]);
        }
        Writer { message, kind, bytes }
    }

    pub fn u8(&mut self, at: usize, value: u8) {
        put(&mut self.bytes, at, &[value]);
    }

    pub fn u16_le(&mut self, at: usize, value: u16) {
        put(&mut self.bytes, at, &value.to_le_bytes());
    }

    pub fn u16_be(&mut self, at: usize, value: u16) {
        put(&mut self.bytes, at, &value.to_be_bytes());
    }

    /// The field keeps its last byte for the terminating zero.
    pub fn text(&mut self, at: usize, length: usize, field: &'static str, text: &str) -> Result<(), WriteError> {
        if text.len() >= length {
            return Err(WriteError::TextTooLong {
                message: self.message,
                field,
                length: text.len(),
                max: length - 1,
            });
        }
        put(&mut self.bytes, at, text.as_bytes());
        Ok(())
    }

    pub fn finish(self) -> Result<Packet, WriteError> {
        let packet = match self.kind {
            Kind::C1 | Kind::C3 => Packet::short(self.bytes[2], &self.bytes[3..])?,
            Kind::C2 | Kind::C4 => Packet::long(self.bytes[3], &self.bytes[4..])?,
        };
        Ok(packet)
    }
}

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    if let Some(slot) = bytes.get_mut(at..at + data.len()) {
        slot.copy_from_slice(data);
    }
}

//! What the generated code of every profile stands on: reading and writing fields by position.

use std::fmt;

use crate::{Kind, Packet, PacketError, TextEncoding};

/// Each byte of an account or a password travels with this XOR, restarted at every field.
const SECRET_XOR: [u8; 3] = [0xFC, 0xCF, 0xAB];

/// A text that is never printed: not its characters, not its bytes.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(text: &str) -> Secret {
        Secret(text.to_owned())
    }

    /// The only way to the text; whoever calls it answers for not writing it down.
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(..)")
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReadError {
    #[error("{message} needs {needed} bytes but has {found}")]
    Truncated {
        message: &'static str,
        needed: usize,
        found: usize,
    },
    #[error("{message} needs exactly {expected} bytes but has {found}")]
    WrongLength {
        message: &'static str,
        expected: usize,
        found: usize,
    },
    #[error("{message} says {count} entries in {field} but carries {bytes} bytes of them")]
    WrongCount {
        message: &'static str,
        field: &'static str,
        count: usize,
        bytes: usize,
    },
    #[error("{field} of {message} holds {value}, and it can be at most {highest}")]
    OutOfRange {
        message: &'static str,
        field: &'static str,
        value: u8,
        highest: u8,
    },
    #[error("{field} of {message} is not text")]
    NotText { message: &'static str, field: &'static str },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    #[error("{field} of {message} cannot be encoded as {encoding}")]
    UnencodableText {
        message: &'static str,
        field: &'static str,
        encoding: TextEncoding,
    },
    #[error("{field} of {message} contains a NUL byte")]
    EmbeddedNul { message: &'static str, field: &'static str },
    #[error("{field} of {message} is {length} bytes long and only {max} fit")]
    TextTooLong {
        message: &'static str,
        field: &'static str,
        length: usize,
        max: usize,
    },
    #[error("{field} of {message} is {length} bytes and the field holds exactly {expected}")]
    WrongSize {
        message: &'static str,
        field: &'static str,
        length: usize,
        expected: usize,
    },
    #[error("{field} of {message} is {value}, and a half byte holds up to 15")]
    NibbleTooBig {
        message: &'static str,
        field: &'static str,
        value: u8,
    },
    #[error("{field} of {message} is {value}, and it holds up to {max}")]
    ValueTooBig {
        message: &'static str,
        field: &'static str,
        value: u8,
        max: u8,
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

    pub fn exact(packet: &'a Packet, message: &'static str, expected: usize) -> Result<Reader<'a>, ReadError> {
        let reader = Self::new(packet, message, expected)?;
        let found = reader.bytes.len();
        if found != expected {
            return Err(ReadError::WrongLength {
                message,
                expected,
                found,
            });
        }
        Ok(reader)
    }

    pub fn u8(&self, at: usize) -> u8 {
        self.bytes[at]
    }

    pub fn u32_le(&self, at: usize) -> u32 {
        u32::from_le_bytes([
            self.bytes[at],
            self.bytes[at + 1],
            self.bytes[at + 2],
            self.bytes[at + 3],
        ])
    }

    pub fn high_nibble(&self, at: usize) -> u8 {
        self.bytes[at] >> 4
    }

    pub fn bytes(&self, at: usize, length: usize) -> Vec<u8> {
        self.bytes[at..at + length].to_vec()
    }

    pub fn u16_le(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]])
    }

    pub fn u16_be(&self, at: usize) -> u16 {
        u16::from_be_bytes([self.bytes[at], self.bytes[at + 1]])
    }

    /// Up to the first zero of the field.
    pub fn text(
        &self,
        at: usize,
        length: usize,
        field: &'static str,
        encoding: TextEncoding,
    ) -> Result<String, ReadError> {
        let slot = &self.bytes[at..at + length];
        let end = slot.iter().position(|byte| *byte == 0).unwrap_or(length);
        self.decode(field, &slot[..end], encoding)
    }

    /// Text that goes through the XOR of the secrets, up to the first zero.
    pub fn secret(
        &self,
        at: usize,
        length: usize,
        field: &'static str,
        encoding: TextEncoding,
    ) -> Result<Secret, ReadError> {
        let clear: Vec<u8> = self.bytes[at..at + length]
            .iter()
            .zip(SECRET_XOR.iter().cycle())
            .map(|(byte, key)| byte ^ key)
            .take_while(|byte| *byte != 0)
            .collect();
        self.decode(field, &clear, encoding).map(Secret)
    }

    pub fn plain_secret(
        &self,
        at: usize,
        length: usize,
        field: &'static str,
        encoding: TextEncoding,
    ) -> Result<Secret, ReadError> {
        self.text(at, length, field, encoding).map(Secret)
    }

    fn decode(&self, field: &'static str, bytes: &[u8], encoding: TextEncoding) -> Result<String, ReadError> {
        encoding.decode(bytes).ok_or(ReadError::NotText {
            message: self.message,
            field,
        })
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

    pub fn u32_le(&mut self, at: usize, value: u32) {
        put(&mut self.bytes, at, &value.to_le_bytes());
    }

    pub fn high_nibble(&mut self, at: usize, field: &'static str, value: u8) -> Result<(), WriteError> {
        if value > 0x0F {
            return Err(WriteError::NibbleTooBig {
                message: self.message,
                field,
                value,
            });
        }
        put(&mut self.bytes, at, &[value << 4]);
        Ok(())
    }

    /// The field holds exactly `length` bytes.
    pub fn bytes(&mut self, at: usize, length: usize, field: &'static str, bytes: &[u8]) -> Result<(), WriteError> {
        if bytes.len() != length {
            return Err(WriteError::WrongSize {
                message: self.message,
                field,
                length: bytes.len(),
                expected: length,
            });
        }
        put(&mut self.bytes, at, bytes);
        Ok(())
    }

    pub fn encode(&self, field: &'static str, text: &str, encoding: TextEncoding) -> Result<Vec<u8>, WriteError> {
        encoding.encode(text).ok_or(WriteError::UnencodableText {
            message: self.message,
            field,
            encoding,
        })
    }

    /// Writes encoded text with a maximum that accounts for any terminating zero.
    pub fn text(&mut self, at: usize, max: usize, field: &'static str, bytes: &[u8]) -> Result<(), WriteError> {
        self.check_text_length(field, bytes.len(), max)?;
        put(&mut self.bytes, at, bytes);
        Ok(())
    }

    pub fn secret(
        &mut self,
        at: usize,
        length: usize,
        field: &'static str,
        mut bytes: Vec<u8>,
    ) -> Result<(), WriteError> {
        self.check_text_length(field, bytes.len(), length)?;
        bytes.resize(length, 0);
        for (byte, key) in bytes.iter_mut().zip(SECRET_XOR.iter().cycle()) {
            *byte ^= key;
        }
        put(&mut self.bytes, at, &bytes);
        Ok(())
    }

    fn check_text_length(&self, field: &'static str, length: usize, max: usize) -> Result<(), WriteError> {
        if length > max {
            return Err(WriteError::TextTooLong {
                message: self.message,
                field,
                length,
                max,
            });
        }
        Ok(())
    }

    pub fn u16_be(&mut self, at: usize, value: u16) {
        put(&mut self.bytes, at, &value.to_be_bytes());
    }

    pub fn finish(self) -> Result<Packet, WriteError> {
        let packet = match self.kind {
            Kind::C1 => Packet::short(self.bytes[2], &self.bytes[3..])?,
            Kind::C2 => Packet::long(self.bytes[3], &self.bytes[4..])?,
            Kind::C3 => Packet::encrypted_short(self.bytes[2], &self.bytes[3..])?,
            Kind::C4 => Packet::encrypted_long(self.bytes[3], &self.bytes[4..])?,
        };
        Ok(packet)
    }
}

fn put(bytes: &mut [u8], at: usize, data: &[u8]) {
    if let Some(slot) = bytes.get_mut(at..at + data.len()) {
        slot.copy_from_slice(data);
    }
}

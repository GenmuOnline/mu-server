use bytes::Bytes;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    C1,
    C2,
    C3,
    C4,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PacketError {
    #[error("unknown packet header {0:#04x}")]
    UnknownKind(u8),
    #[error("packet length {length} is shorter than its header")]
    TooShort { length: usize },
    #[error("packet length {length} is longer than the maximum {max}")]
    TooLong { length: usize, max: usize },
}

/// Always a whole packet whose declared length matches its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    kind: Kind,
    bytes: Bytes,
}

impl Kind {
    pub(crate) fn from_header(byte: u8) -> Result<Kind, PacketError> {
        match byte {
            0xC1 => Ok(Kind::C1),
            0xC2 => Ok(Kind::C2),
            0xC3 => Ok(Kind::C3),
            0xC4 => Ok(Kind::C4),
            other => Err(PacketError::UnknownKind(other)),
        }
    }

    pub(crate) fn header_byte(self) -> u8 {
        match self {
            Kind::C1 => 0xC1,
            Kind::C2 => 0xC2,
            Kind::C3 => 0xC3,
            Kind::C4 => 0xC4,
        }
    }

    /// Bytes before the code: the header byte plus the length field.
    pub(crate) fn code_offset(self) -> usize {
        match self {
            Kind::C1 | Kind::C3 => 2,
            Kind::C2 | Kind::C4 => 3,
        }
    }
}

impl Packet {
    /// The caller has checked that `bytes` starts with the header of `kind` and holds exactly the declared length.
    pub(crate) fn from_checked(kind: Kind, bytes: Bytes) -> Packet {
        Packet { kind, bytes }
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn code(&self) -> u8 {
        self.bytes[self.kind.code_offset()]
    }

    /// The same packet with another code.
    pub fn with_code(&self, code: u8) -> Packet {
        let mut bytes = self.bytes.to_vec();
        bytes[self.kind.code_offset()] = code;
        Packet::from_checked(self.kind, Bytes::from(bytes))
    }

    pub fn body(&self) -> &[u8] {
        &self.bytes[self.kind.code_offset() + 1..]
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// A C1 packet: it goes in clear.
    pub fn short(code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        Packet::with_short_header(Kind::C1, code, body)
    }

    /// A C2 packet: it goes in clear.
    pub fn long(code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        Packet::with_long_header(Kind::C2, code, body)
    }

    /// A C3 packet as the game sees it, with the header of a C1; the cipher decides how it travels.
    pub fn encrypted_short(code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        Packet::with_short_header(Kind::C3, code, body)
    }

    /// A C4 packet as the game sees it, with the header of a C2.
    pub fn encrypted_long(code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        Packet::with_long_header(Kind::C4, code, body)
    }

    fn with_short_header(kind: Kind, code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        let length = kind.code_offset() + 1 + body.len();
        let length_byte = u8::try_from(length).map_err(|_| PacketError::TooLong { length, max: 0xFF })?;
        let mut bytes = vec![kind.header_byte(), length_byte, code];
        bytes.extend_from_slice(body);
        Ok(Packet::from_checked(kind, Bytes::from(bytes)))
    }

    fn with_long_header(kind: Kind, code: u8, body: &[u8]) -> Result<Packet, PacketError> {
        let length = kind.code_offset() + 1 + body.len();
        let length_field = u16::try_from(length).map_err(|_| PacketError::TooLong { length, max: 0xFFFF })?;
        let mut bytes = vec![kind.header_byte()];
        bytes.extend_from_slice(&length_field.to_be_bytes());
        bytes.push(code);
        bytes.extend_from_slice(body);
        Ok(Packet::from_checked(kind, Bytes::from(bytes)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_packet_has_its_length_in_one_byte() {
        let packet = Packet::short(0xF4, &[0x02]).unwrap();
        assert_eq!(packet.as_bytes(), [0xC1, 0x04, 0xF4, 0x02]);
        assert_eq!(packet.kind(), Kind::C1);
        assert_eq!(packet.code(), 0xF4);
        assert_eq!(packet.body(), [0x02]);
    }

    #[test]
    fn a_long_packet_has_its_length_in_two_bytes_high_first() {
        let packet = Packet::long(0xF4, &[0x06, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]).unwrap();
        assert_eq!(
            packet.as_bytes(),
            [0xC2, 0x00, 0x0B, 0xF4, 0x06, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00]
        );
        assert_eq!(packet.kind(), Kind::C2);
        assert_eq!(packet.code(), 0xF4);
    }

    #[test]
    fn changing_the_code_keeps_everything_else() {
        let packet = Packet::long(0xA3, &[1, 2]).unwrap();
        assert_eq!(packet.with_code(0xD3).as_bytes(), [0xC2, 0x00, 0x06, 0xD3, 1, 2]);
    }

    #[test]
    fn a_short_packet_longer_than_255_bytes_is_refused() {
        assert!(Packet::short(0x01, &[0u8; 252]).is_ok());
        assert_eq!(
            Packet::short(0x01, &[0u8; 253]),
            Err(PacketError::TooLong { length: 256, max: 255 })
        );
    }
}

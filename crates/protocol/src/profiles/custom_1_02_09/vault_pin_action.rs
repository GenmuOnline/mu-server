use std::fmt;

use crate::profiles::wire::{ReadError, Reader, WriteError};
use crate::{Kind, Packet};

/// A PIN action for the currently open warehouse.
#[derive(Clone, PartialEq, Eq)]
pub struct VaultPinAction {
    pub action: u8,
    pub pin: u16,
    pub personal_code: Vec<u8>,
}

impl fmt::Debug for VaultPinAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VaultPinAction")
            .field("action", &self.action)
            .field("pin", &"[redacted]")
            .field("personal_code", &"[redacted]")
            .finish()
    }
}

impl VaultPinAction {
    pub fn write(&self) -> Result<Packet, WriteError> {
        let [pin_low, pin_high] = self.pin.to_le_bytes();
        if self.personal_code.len() != 10 {
            return Err(WriteError::WrongSize {
                message: "VaultPinAction",
                field: "personal_code",
                length: self.personal_code.len(),
                expected: 10,
            });
        }
        let mut body = [0; 13];
        body[0] = self.action;
        body[1] = pin_low;
        body[2] = pin_high;
        body[3..].copy_from_slice(&self.personal_code);
        Ok(Packet::encrypted_short(0x83, &body)?)
    }

    pub fn read(packet: &Packet) -> Result<Self, ReadError> {
        debug_assert_eq!(packet.kind(), Kind::C3);
        debug_assert_eq!(packet.code(), 0x83);
        let reader = Reader::exact(packet, "VaultPinAction", 16)?;
        let personal_code = reader.bytes(6, 10);
        Ok(Self {
            action: reader.u8(3),
            pin: reader.u16_le(4),
            personal_code,
        })
    }
}

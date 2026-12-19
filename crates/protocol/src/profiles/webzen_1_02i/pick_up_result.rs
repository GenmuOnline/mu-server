use crate::profiles::wire::{ReadError, Reader, WriteError};
use crate::{Kind, Packet};

/// The destination slot and item returned after a pickup attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickUpResult {
    pub result: u8,
    pub item: [u8; 7],
}

impl PickUpResult {
    pub fn write(&self) -> Result<Packet, WriteError> {
        let mut body = [0; 8];
        body[0] = self.result;
        body[1..].copy_from_slice(&self.item);
        Ok(Packet::encrypted_short(0x22, &body)?)
    }

    pub fn read(packet: &Packet) -> Result<Option<Self>, ReadError> {
        if packet.kind() != Kind::C3
            || packet.code() != 0x22
            || packet.as_bytes().len() != 11
            || packet.body().first() == Some(&0xfe)
        {
            return Ok(None);
        }
        let reader = Reader::exact(packet, "PickUpResult", 11)?;
        let mut item = [0; 7];
        item.copy_from_slice(&reader.bytes(4, 7));
        Ok(Some(Self {
            result: reader.u8(3),
            item,
        }))
    }
}

use crate::Packet;
use crate::profiles::WriteError;

/// The character's current Zen balance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZenBalance {
    pub zen: u32,
}

impl ZenBalance {
    pub fn write(&self) -> Result<Packet, WriteError> {
        let [high, upper_middle, lower_middle, low] = self.zen.to_be_bytes();
        Ok(Packet::encrypted_short(
            0x22,
            &[0xFE, high, upper_middle, lower_middle, low, 0],
        )?)
    }
}

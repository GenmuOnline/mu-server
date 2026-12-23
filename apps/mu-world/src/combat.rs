//! The combat values of a playing character, derived from one calculation.

use game::CombatAttributes;
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{Life, Mana};

#[cfg(test)]
mod tests;

// The `26` and `27` packets tell maximums and current values apart by this byte.
const MAXIMUM: u8 = 0xfe;
const CURRENT: u8 = 0xff;

/// Attributes of the worn equipment and the life, mana and AG the character has now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerCombat {
    attributes: CombatAttributes,
    life: f32,
    mana: f32,
    ag: u32,
}

impl PlayerCombat {
    /// Entry keeps the saved life and mana within the maximums and fills half of the AG.
    pub(crate) fn entering(attributes: CombatAttributes, life: f32, mana: f32) -> Self {
        Self {
            life: life.max(1.0).min(attributes.max_health),
            mana: mana.max(1.0).min(attributes.max_mana),
            ag: attributes.max_ag / 2,
            attributes,
        }
    }

    /// The values calculated from the equipment worn now.
    pub fn attributes(&self) -> &CombatAttributes {
        &self.attributes
    }

    /// Current life.
    pub fn life(&self) -> f32 {
        self.life
    }

    /// Current mana.
    pub fn mana(&self) -> f32 {
        self.mana
    }

    /// Current AG.
    pub fn ag(&self) -> u32 {
        self.ag
    }

    /// Takes a blow's damage, never below zero, and says whether no life is left.
    pub(crate) fn hurt(&mut self, damage: u32) -> bool {
        let damage = f32::from(u16::try_from(damage).unwrap_or(u16::MAX));
        self.life = (self.life - damage).max(0.0);
        self.life <= 0.0
    }

    /// The current life as the client is told it.
    pub(crate) fn life_packet(&self) -> Result<Packet, WriteError> {
        Life {
            slot: CURRENT,
            amount: resource_word(self.life),
        }
        .write()
    }

    /// Takes the attributes of new equipment and returns what the client has to be told.
    pub(crate) fn refit(&mut self, attributes: CombatAttributes) -> Result<Vec<Packet>, WriteError> {
        let before = Shown::of(self);
        self.attributes = attributes;
        self.life = self.life.min(attributes.max_health);
        self.mana = self.mana.min(attributes.max_mana);
        self.ag = self.ag.min(attributes.max_ag);
        Shown::of(self).changes_since(before)
    }
}

/// The resources in wire units.
#[derive(Clone, Copy)]
struct Shown {
    max_life: u16,
    max_mana: u16,
    max_ag: u16,
    life: u16,
    mana: u16,
    ag: u16,
}

impl Shown {
    fn of(combat: &PlayerCombat) -> Self {
        Self {
            max_life: resource_word(combat.attributes.max_health),
            max_mana: resource_word(combat.attributes.max_mana),
            max_ag: ag_word(combat.attributes.max_ag),
            life: resource_word(combat.life),
            mana: resource_word(combat.mana),
            ag: ag_word(combat.ag),
        }
    }

    fn changes_since(self, before: Self) -> Result<Vec<Packet>, WriteError> {
        let life = |slot, amount| Life { slot, amount }.write();
        let mana = |kind, mana, ag| Mana { kind, mana, ag }.write();
        let mut packets = Vec::new();
        // The GameServer trims life before announcing the maximums, and mana after.
        if self.life != before.life {
            packets.push(life(CURRENT, self.life)?);
        }
        if self.max_life != before.max_life {
            packets.push(life(MAXIMUM, self.max_life)?);
        }
        if (self.max_mana, self.max_ag) != (before.max_mana, before.max_ag) {
            packets.push(mana(MAXIMUM, self.max_mana, self.max_ag)?);
        }
        if (self.mana, self.ag) != (before.mana, before.ag) {
            packets.push(mana(CURRENT, self.mana, self.ag)?);
        }
        Ok(packets)
    }
}

pub(crate) fn ag_word(value: u32) -> u16 {
    u16::try_from(value).unwrap_or(u16::MAX)
}

pub(crate) fn resource_word(value: f32) -> u16 {
    if value < 1.0 || value.is_nan() {
        return 0;
    }
    if value >= f32::from(u16::MAX) {
        return u16::MAX;
    }
    // Restore the implicit significand bit to truncate the positive, in-range value.
    let bits = value.to_bits();
    let exponent = (bits >> 23) - 127;
    let significand = (bits & 0x7f_ffff) | 0x80_0000;
    u16::try_from(significand >> (23 - exponent)).unwrap_or(u16::MAX)
}

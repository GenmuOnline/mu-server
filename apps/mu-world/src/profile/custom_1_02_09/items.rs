//! Item representation for the `custom-1.02.09` client profile.

mod equipment;
#[cfg(test)]
mod tests;

pub use equipment::{Equipment, appearance_equipment, creation_equipment, list_equipment, shown_equipment};
use game::items::{CatalogError, ItemDefinition, ItemInstance, OptionKind};

/// An instance and the definition used by the current generation.
#[derive(Clone, Copy)]
pub struct Item<'a> {
    /// Definition providing the client identity.
    pub definition: &'a ItemDefinition,
    /// Current upgrade, options and durability.
    pub instance: &'a ItemInstance,
}

/// A value cannot be represented in this message.
#[derive(Debug, thiserror::Error)]
pub enum ItemWireError {
    /// The instance does not meet its definition's rules.
    #[error(transparent)]
    InvalidInstance(#[from] CatalogError),
    /// The group, number or level exceeds the wire range.
    #[error("item {group}:{number} at level {level} cannot be encoded")]
    Representation { group: u8, number: u8, level: u8 },
    /// The creation preview cannot represent this item type.
    #[error("item {key:?} ({group}:{number}) in slot {slot} does not fit the two-byte creation preview")]
    Creation {
        key: String,
        group: u8,
        number: u8,
        slot: usize,
    },
    /// The slot is outside the worn equipment range.
    #[error("slot {0} cannot be shown as equipment")]
    EquipmentSlot(u8),
}

/// Encode the seven bytes following the slot in an inventory entry.
pub fn inventory_bytes(item: Item<'_>) -> Result<[u8; 7], ItemWireError> {
    Ok(expand_inventory(legacy_item_bytes(item)?, LiveItemFlags::new(0)))
}

/// The floor entry of a pile of Zen: the amount takes the place of level, durability and position.
pub fn zen_floor_bytes(amount: u32) -> [u8; 7] {
    // The client reads 24 bits: a larger pile shows that much and still pays what it holds.
    let [_, high, middle, low] = amount.min(0x00ff_ffff).to_be_bytes();
    // Item 15 of group 14, in the converted entry the client reads; byte 5 carries the group.
    [0x0f, high, middle, 0, low, 0xe0, 0]
}

pub(crate) fn floor_zen_amount(bytes: &[u8]) -> Option<u32> {
    let &[0x0f, high, middle, 0, low, 0xe0, 0] = bytes else {
        return None;
    };
    Some(u32::from_be_bytes([0, high, middle, low]))
}

fn legacy_item_bytes(item: Item<'_>) -> Result<[u8; 4], ItemWireError> {
    item.definition.validate_instance(item.instance)?;
    let client = item.definition.client;
    let level = client.level.unwrap_or(item.instance.level);
    if client.group > 15 || client.number > 31 || level > 15 {
        return Err(ItemWireError::Representation {
            group: client.group,
            number: client.number,
            level,
        });
    }

    let option = |kind| item.instance.options.get(&kind).copied().unwrap_or(0);
    let additional = option(OptionKind::Additional);
    let level_and_options =
        (option(OptionKind::Skill) << 7) | (level << 3) | (option(OptionKind::Luck) << 2) | (additional & 3);
    let type_high = (client.group & 8) << 4;
    let options = type_high | ((additional & 4) << 4) | option(OptionKind::Excellent) | option(OptionKind::WingSpecial);
    Ok([
        ((client.group & 7) << 5) | client.number,
        level_and_options,
        item.instance.durability,
        options,
    ])
}

#[derive(Clone, Copy)]
struct LiveItemFlags(u8);

impl LiveItemFlags {
    const fn new(value: u8) -> Self {
        Self(value)
    }

    fn extended(self) -> u8 {
        if self.0 & 0xF0 == 0x80 { 0x20 } else { 0 }
    }

    fn ancient(self) -> u8 {
        if self.0 & 0x0F == 5 { 5 } else { 0 }
    }
}

fn expand_inventory([item_type, level_and_options, durability, options]: [u8; 4], flags: LiveItemFlags) -> [u8; 7] {
    let group = (item_type >> 5) | ((options & 0x80) >> 4);
    [
        (item_type & 0x1F) | flags.extended(),
        level_and_options,
        durability,
        options & 0x7F,
        flags.ancient(),
        group << 4,
        0,
    ]
}

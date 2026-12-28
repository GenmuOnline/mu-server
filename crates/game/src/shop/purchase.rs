//! Purchase value of one gear instance, following `CItem::Value` of the integrated 1.02i server.

use super::{PriceError, round};
use crate::items::{CatalogError, EquipKind, ItemDefinition, ItemInstance, OptionKind};

/// Why an item instance has no purchase value here.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PurchaseValueError {
    /// The instance does not fit its definition.
    #[error(transparent)]
    Instance(#[from] CatalogError),
    /// The item family is not priced by this calculation.
    #[error("item family has no supported purchase value")]
    Unsupported,
    /// The value leaves the source's integer range.
    #[error(transparent)]
    Price(#[from] PriceError),
}

#[derive(Clone, Copy)]
enum Family {
    /// Weapons, shields and armor: client groups 0 to 11.
    Gear,
    Wings,
    Ring,
}

/// Rounded Zen an NPC would ask for this instance; durability does not change it.
pub fn gear_purchase_value(definition: &ItemDefinition, instance: &ItemInstance) -> Result<u32, PurchaseValueError> {
    definition.validate_instance(instance)?;
    let value = match family(definition)? {
        Family::Gear => gear_value(definition, instance)?,
        // The repack replaces the wing formula: level and options do not count.
        Family::Wings if definition.client.number <= 3 => 30_000_000,
        Family::Wings => 60_000_000,
        Family::Ring => ring_value(definition, instance)?,
    };
    Ok(round(value))
}

fn family(definition: &ItemDefinition) -> Result<Family, PurchaseValueError> {
    let client = definition.client;
    match (client.group, client.number, definition.equip) {
        // Ammunition, and the maces that get an extra additional-damage special from the server or MyDLL.
        (_, _, Some(EquipKind::Arrow | EquipKind::Bolt)) | (4, 7 | 15, _) | (2, 8..=14, _) => {
            Err(PurchaseValueError::Unsupported)
        }
        (0..=11, _, _) => Ok(Family::Gear),
        (12, 0..=6, Some(EquipKind::Wings)) => Ok(Family::Wings),
        (13, _, Some(EquipKind::Ring)) => Ok(Family::Ring),
        _ => Err(PurchaseValueError::Unsupported),
    }
}

// Rings have no priced options in the catalog; variants carry their level in the identity.
fn ring_value(definition: &ItemDefinition, instance: &ItemInstance) -> Result<u32, PriceError> {
    let upgrade = definition.client.level.unwrap_or(instance.level);
    let level = i32::from(definition.base_level) + 3 * i32::from(upgrade);
    level
        .checked_pow(3)
        .and_then(|cube| cube.checked_add(100))
        .and_then(|value| u32::try_from(value).ok())
        .ok_or(PriceError::Overflow)
}

fn gear_value(definition: &ItemDefinition, instance: &ItemInstance) -> Result<u32, PriceError> {
    let grade = |option| instance.options.get(&option).copied().unwrap_or(0);
    let excellent = grade(OptionKind::Excellent);
    let mut value = base_value(definition, instance.level, excellent != 0)?;
    // The source applies specials in slot order, truncating after each one.
    if has_built_in_skill(definition) || (grade(OptionKind::Skill) != 0 && has_priced_skill(definition)) {
        value = add_share(value, 3, 2)?;
    }
    if grade(OptionKind::Luck) != 0 {
        value = add_share(value, 1, 4)?;
    }
    // Grades 5 to 7 have no case in the source and add nothing.
    match grade(OptionKind::Additional) {
        1 => value = add_share(value, 6, 10)?,
        2 => value = add_share(value, 14, 10)?,
        3 => value = add_share(value, 28, 10)?,
        4 => value = add_share(value, 56, 10)?,
        _ => {}
    }
    for _ in 0..excellent.count_ones() {
        value = value.checked_mul(2).ok_or(PriceError::Overflow)?;
    }
    Ok(value)
}

fn base_value(definition: &ItemDefinition, upgrade: u8, excellent: bool) -> Result<u32, PriceError> {
    // The source table stops at +11; higher upgrades get no bonus.
    let bonus = match upgrade {
        5 => 4,
        6 => 10,
        7 => 25,
        8 => 45,
        9 => 65,
        10 => 95,
        11 => 135,
        _ => 0,
    };
    let level = i32::from(definition.base_level) + 3 * i32::from(upgrade) + if excellent { 25 } else { 0 } + bonus;
    let raw = (level + 40)
        .checked_mul(level)
        .and_then(|value| value.checked_mul(level))
        .and_then(|value| u32::try_from(value / 8 + 100).ok())
        .ok_or(PriceError::Overflow)?;
    // Groups 0 to 6 are discounted unless two-handed; the item script marks as such the weapons two cells wide.
    let group = definition.client.group;
    let two_handed = group <= 5 && definition.size[0] >= 2;
    if group <= 6 && !two_handed {
        raw.checked_mul(80).map(|value| value / 100).ok_or(PriceError::Overflow)
    } else {
        Ok(raw)
    }
}

// Which items `CItem::Convert` gives one of the skills 0x12 to 0x18, by item type and allowed class.
fn has_priced_skill(definition: &ItemDefinition) -> bool {
    let allows = |key: &str| definition.classes.iter().any(|class| class.key.0 == key);
    let item = u16::from(definition.client.group) * 32 + u16::from(definition.client.number);
    (allows("magic_gladiator") && item == 0x12)
        || (allows("dark_knight")
            && matches!(item, 0x03..=0x11 | 0x13 | 0x14 | 0x22..=0x3f | 0x41 | 0x43..=0x46 | 0x60 | 0x64 | 0x67..=0x6a | 0xc4..=0xdf))
        || (allows("fairy_elf") && matches!(item, 0x80..=0x86 | 0x88..=0x8e | 0x90..=0x9f))
}

// MyDLL's weapon hook gives these two a skill whether or not the instance carries the option.
fn has_built_in_skill(definition: &ItemDefinition) -> bool {
    matches!((definition.client.group, definition.client.number), (0, 22) | (4, 21))
}

// The source truncates each added share to a signed integer.
fn add_share(value: u32, numerator: u64, denominator: u64) -> Result<u32, PriceError> {
    i32::try_from(u64::from(value) * numerator / denominator)
        .ok()
        .and_then(|share| value.checked_add_signed(share))
        .ok_or(PriceError::Overflow)
}

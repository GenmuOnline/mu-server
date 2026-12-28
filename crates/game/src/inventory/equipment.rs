//! Equipment placement and eligibility.
use thiserror::Error;

use crate::ClassKey;
use crate::items::{CatalogError, EquipKind, ItemDefinition, ItemInstance, ItemRequirements, Requirements};

/// The definition and instance of an item to equip.
#[derive(Clone, Copy, Debug)]
pub struct EquipmentItem<'a> {
    /// The catalog entry referenced by the instance.
    pub definition: &'a ItemDefinition,
    /// The current mutable attributes of the item.
    pub instance: &'a ItemInstance,
}

/// The character state used to check equipment requirements.
pub struct Wearer<'a> {
    /// The character's base class.
    pub class: &'a ClassKey,
    /// Whether the character has completed the class advancement.
    pub promoted: bool,
    /// The character's level and current attributes.
    pub stats: Requirements,
}

/// The reason an equipment layout is invalid.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum EquipmentError {
    /// The item does not fit the equipment slot.
    #[error("item does not fit equipment slot {0}")]
    WrongSlot(u8),
    /// The character cannot equip the item due to class or advancement.
    #[error("character class cannot wear the item in slot {0}")]
    WrongClass(u8),
    /// The character lacks the level or attributes to use the item.
    #[error("character does not meet the requirements for equipment slot {0}")]
    UnmetRequirements(u8),
    /// A companion has too little life to be equipped.
    #[error("companion in equipment slot {0} has no life")]
    CompanionWithoutLife(u8),
    /// The item in the other hand prevents equipping a bow.
    #[error("a bow can only share hands with arrows")]
    IncompatibleHands,
    /// The item in the other hand prevents equipping a crossbow.
    #[error("a crossbow can only share hands with bolts")]
    IncompatibleCrossbowHands,
    /// The item is invalid in its catalog.
    #[error(transparent)]
    InvalidItem(#[from] CatalogError),
}

/// Checks each piece and the compatibility of the two hands.
pub fn validate_equipment(
    equipment: &[Option<EquipmentItem<'_>>; 12],
    wearer: &Wearer<'_>,
) -> Result<(), EquipmentError> {
    validate_layout(equipment, |slot, item| validate_piece(slot, item, wearer))
}

/// Validates saved equipment for restoration, allowing level and attribute requirements to be unmet.
pub fn validate_saved_equipment(
    equipment: &[Option<EquipmentItem<'_>>; 12],
    wearer: &Wearer<'_>,
) -> Result<(), EquipmentError> {
    validate_layout(equipment, |slot, item| match validate_piece(slot, item, wearer) {
        Err(EquipmentError::UnmetRequirements(_)) => Ok(()),
        result => result,
    })
}

fn validate_layout<'a>(
    equipment: &[Option<EquipmentItem<'a>>; 12],
    check_piece: impl Fn(u8, EquipmentItem<'a>) -> Result<(), EquipmentError>,
) -> Result<(), EquipmentError> {
    for (slot, item) in (0..12).zip(equipment) {
        if let Some(item) = item {
            check_piece(slot, *item)?;
        }
    }
    validate_hands(equipment[0], equipment[1])
}

pub(super) fn validate_piece(slot: u8, item: EquipmentItem<'_>, wearer: &Wearer<'_>) -> Result<(), EquipmentError> {
    if !fits_slot(slot, item.definition.equip, wearer.class) {
        return Err(EquipmentError::WrongSlot(slot));
    }
    if !item
        .definition
        .classes
        .iter()
        .any(|class| &class.key == wearer.class && (!class.promoted || wearer.promoted))
    {
        return Err(EquipmentError::WrongClass(slot));
    }
    if item.definition.equip == Some(EquipKind::Raven) && item.instance.durability == 0 {
        return Err(EquipmentError::CompanionWithoutLife(slot));
    }
    let required = item.definition.requirements(item.instance)?;
    if !meets_requirements(wearer.stats, required) {
        return Err(EquipmentError::UnmetRequirements(slot));
    }
    Ok(())
}

fn fits_slot(slot: u8, kind: Option<EquipKind>, class: &ClassKey) -> bool {
    match (slot, kind) {
        (0, Some(EquipKind::OneHand | EquipKind::Arrow | EquipKind::Crossbow))
        | (1, Some(EquipKind::Bow | EquipKind::Bolt | EquipKind::Shield | EquipKind::Raven))
        | (7, Some(EquipKind::Wings))
        | (10 | 11, Some(EquipKind::Ring)) => true,
        (1, Some(EquipKind::OneHand)) => matches!(class.0.as_str(), "dark_knight" | "magic_gladiator"),
        _ => false,
    }
}

fn meets_requirements(stats: Requirements, required: ItemRequirements) -> bool {
    u32::from(stats.level) >= required.level
        && u32::from(stats.strength) >= required.strength
        && u32::from(stats.agility) >= required.agility
        && u32::from(stats.vitality) >= required.vitality
        && u32::from(stats.energy) >= required.energy
        && u32::from(stats.command) >= required.command
}

pub(super) fn validate_hands(
    right: Option<EquipmentItem<'_>>,
    left: Option<EquipmentItem<'_>>,
) -> Result<(), EquipmentError> {
    if left.is_some_and(|held| held.definition.equip == Some(EquipKind::Bow))
        && right.is_some_and(|held| held.definition.equip != Some(EquipKind::Arrow))
    {
        return Err(EquipmentError::IncompatibleHands);
    }
    if right.is_some_and(|held| held.definition.equip == Some(EquipKind::Crossbow))
        && left.is_some_and(|held| held.definition.equip != Some(EquipKind::Bolt))
    {
        return Err(EquipmentError::IncompatibleCrossbowHands);
    }
    Ok(())
}

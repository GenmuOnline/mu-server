//! The wear one blow adds to the equipment of whoever deals or receives it.

use super::{
    HandWear, Stroke, WearError, WearRules, WielderHands, armor_factor, armor_hit, armor_points, weapon_hit,
    weapon_points,
};
use crate::Dice;
use crate::attributes::option_bonus;
use crate::inventory::equipment::EquipmentItem;
use crate::items::{CatalogError, ClientItem, DurabilityRules, OptionKind};

const RIGHT_HAND: u8 = 0;
const LEFT_HAND: u8 = 1;
const SHIELD_GROUP: u8 = 6;
// What each rank of the additional option adds: damage and defense 4, shield blocking 5.
const DAMAGE_PER_OPTION: u32 = 4;
const DEFENSE_PER_OPTION: u32 = 4;
const BLOCKING_PER_OPTION: u32 = 5;

/// Wear to add to the meter of one equipped item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HitWear {
    /// Equipment slot of the item.
    pub slot: u8,
    /// Wear the blow adds.
    pub points: u32,
    /// Meter the item must exceed to lose a unit.
    pub limit: u32,
}

/// What a blow that dealt damage says about the swing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Blow {
    /// The attacker fights with both hands, as its combat attributes count them.
    pub both_hands: bool,
    /// Defense the blow met: the magic one for wizardry, the physical one otherwise.
    pub target_defense: u32,
    /// Whether a weapon or wizardry struck; wizardry wears only a staff.
    pub stroke: Stroke,
}

/// An equipped item that cannot be valued, or a sum that does not fit.
#[derive(Debug, thiserror::Error)]
pub enum HitWearError {
    /// The catalog refuses the item.
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    /// The wear does not fit.
    #[error(transparent)]
    Wear(#[from] WearError),
}

/// Wear of the weapon behind a blow that dealt damage.
pub fn weapon_blow_wear(
    rules: &WearRules,
    catalog: &DurabilityRules,
    equipment: &[Option<EquipmentItem<'_>>; 12],
    blow: Blow,
    dice: &mut dyn Dice,
) -> Result<Option<HitWear>, HitWearError> {
    let hands = WielderHands {
        right: client_at(equipment, RIGHT_HAND),
        left: client_at(equipment, LEFT_HAND),
        dual_wielder: blow.both_hands,
    };
    let Some(hand) = weapon_hit(hands, blow.stroke, dice) else {
        return Ok(None);
    };
    let Some(item) = item_at(equipment, hand.slot) else {
        return Ok(None);
    };
    weapon_item_wear(rules, catalog, item, hand, blow.target_defense)
}

/// Calculates wear on the identified weapon, using the hand chosen for the original blow.
pub fn weapon_item_wear(
    rules: &WearRules,
    catalog: &DurabilityRules,
    item: EquipmentItem<'_>,
    hand: HandWear,
    target_defense: u32,
) -> Result<Option<HitWear>, HitWearError> {
    let values = item.definition.attributes(item.instance, catalog)?;
    let min_damage = values.damage.map_or(0, |[min, _]| min);
    let special = additional(item, values.max_durability, DAMAGE_PER_OPTION);
    let points = weapon_points(hand.family, min_damage, item.instance.level, special, target_defense)?;
    Ok(points.filter(|&points| points > 0).map(|points| HitWear {
        slot: hand.slot,
        points,
        limit: hand.family.limit(rules),
    }))
}

/// Wear of the piece that a received blow of at least one point of damage lands on.
pub fn armor_blow_wear(
    rules: &WearRules,
    catalog: &DurabilityRules,
    equipment: &[Option<EquipmentItem<'_>>; 12],
    attacker_min_damage: u32,
    dice: &mut dyn Dice,
) -> Result<Option<HitWear>, HitWearError> {
    let Some(slot) = armor_hit(|slot| client_at(equipment, slot), dice) else {
        return Ok(None);
    };
    let Some(item) = item_at(equipment, slot) else {
        return Ok(None);
    };
    let Some(factor) = armor_factor(rules, item.definition) else {
        return Ok(None);
    };
    let values = item.definition.attributes(item.instance, catalog)?;
    let per_option = if item.definition.client.group == SHIELD_GROUP {
        BLOCKING_PER_OPTION
    } else {
        DEFENSE_PER_OPTION
    };
    let special = additional(item, values.max_durability, per_option);
    let points = armor_points(attacker_min_damage, values.defense.unwrap_or(0), factor, special);
    Ok(points.filter(|&points| points > 0).map(|points| HitWear {
        slot,
        points,
        limit: rules.armor_limit,
    }))
}

fn item_at<'a>(equipment: &[Option<EquipmentItem<'a>>; 12], slot: u8) -> Option<EquipmentItem<'a>> {
    equipment.get(usize::from(slot)).copied().flatten()
}

fn client_at(equipment: &[Option<EquipmentItem<'_>>; 12], slot: u8) -> Option<ClientItem> {
    item_at(equipment, slot).map(|item| item.definition.client)
}

fn additional(item: EquipmentItem<'_>, maximum: u16, per_option: u32) -> u32 {
    let rank = item.instance.options.get(&OptionKind::Additional).copied().unwrap_or(0);
    option_bonus(item.instance.durability, maximum, u32::from(rank) * per_option)
}

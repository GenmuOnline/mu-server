//! Equipment wear and repair as pure rules over the caller's items, numbers and die.

mod hits;
mod repair;
mod single;

pub use hits::{Blow, HitWear, HitWearError, armor_blow_wear, weapon_blow_wear, weapon_item_wear};
pub use repair::{
    RepairCustomer, RepairError, RepairItem, RepairOutcome, RepairPlace, RepairPlan, RepairResponse, RepairRules,
    RepairStep, is_repairable, plan_repairs, repair_place, repair_price,
};

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};

use single::{to_single, truncate};

use crate::items::{ClientItem, ItemDefinition};
use crate::{ClassKey, Dice};

const RIGHT_HAND: u8 = 0;
const LEFT_HAND: u8 = 1;
const WINGS: u8 = 7;
const PENDANT: u8 = 9;
const FIRST_RING: u8 = 10;
const SECOND_RING: u8 = 11;
const ARMOR_SLOT_COUNT: NonZeroU32 = NonZeroU32::MIN.saturating_add(6);
const HAND_COUNT: NonZeroU32 = NonZeroU32::MIN.saturating_add(1);
const BOLTS: u16 = 0x87;
const ARROWS: u16 = 0x8f;
const TRANSFORMATION_RING: u16 = 0x1aa;

/// Wear numbers of one game profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WearRules {
    /// Meter a melee weapon must exceed to lose a unit.
    pub normal_weapon_limit: u32,
    /// Meter a bow or crossbow must exceed to lose a unit.
    pub bow_limit: u32,
    /// Meter a staff must exceed to lose a unit.
    pub staff_limit: u32,
    /// Meter an armor piece or shield must exceed to lose a unit.
    pub armor_limit: u32,
    /// Meter wings, rings and pendants must exceed to lose a unit.
    pub periodic_limit: u32,
    /// Points added to the meter on each periodic wear step.
    pub periodic_points: NonZeroU32,
    /// Seconds between two periodic wear steps.
    pub periodic_interval: NonZeroU8,
    /// Defense multiplier of a shield.
    pub shield_factor: u32,
    /// Defense multiplier by class; the first class the piece admits wins.
    pub armor_factors: Vec<(ClassKey, u32)>,
    /// Loss per point of damage of companions numbered 0 to 3.
    pub companion_wear: [FractionalRate; 4],
    /// Loss per second of the transformation ring.
    pub transformation_wear: FractionalRate,
}

/// Units of durability lost per point: the multiplier over both divisors in turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FractionalRate {
    /// Applied to the points first.
    pub multiplier: u16,
    /// Applied one after the other.
    pub divisors: [NonZeroU16; 2],
}

/// A wear result that has no representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WearError {
    /// The computation named by `origin` does not fit.
    #[error("wear overflows in {origin}")]
    Overflow {
        /// Computation that overflowed.
        origin: &'static str,
    },
}

/// Accumulated wear of one item instance; it lives only in memory.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WearMeter(u32);

impl WearMeter {
    /// Adds wear and reports whether the item lost a unit of durability.
    pub fn add(&mut self, points: u32, limit: u32, durability: &mut u8) -> bool {
        if *durability == 0 {
            return false;
        }
        // The sum is taken wide; whatever exceeds the limit is discarded with the meter.
        let total = u64::from(self.0) + u64::from(points);
        if let Some(kept) = u32::try_from(total).ok().filter(|&total| total <= limit) {
            self.0 = kept;
            return false;
        }
        self.0 = 0;
        *durability -= 1;
        true
    }

    /// Fills the meter without taking a unit, which the next wear of at least one point then takes.
    pub fn bank(&mut self, points: u32, limit: u32) {
        self.0 = self.0.saturating_add(points).min(limit);
    }
}

/// One item's durability to write: the value the row holds and the worn one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingWear {
    /// Durability the row is expected to hold.
    pub stored: u8,
    /// Durability after wear.
    pub worn: u8,
}

/// Durability in play, kept apart from the persisted row it mirrors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveDurability {
    stored: u8,
    current: u8,
}

impl LiveDurability {
    /// Starts from the persisted value.
    pub fn new(stored: u8) -> Self {
        Self {
            stored,
            current: stored,
        }
    }

    /// Durability the player sees.
    pub fn current(self) -> u8 {
        self.current
    }

    /// Where wear meters take their units from.
    pub fn current_mut(&mut self) -> &mut u8 {
        &mut self.current
    }

    /// Wear not yet persisted.
    pub fn pending(self) -> Option<PendingWear> {
        (self.current != self.stored).then_some(PendingWear {
            stored: self.stored,
            worn: self.current,
        })
    }

    /// A save wrote `written`; wear accrued since stays pending.
    pub fn confirm(&mut self, written: u8) {
        self.stored = written;
    }

    /// A refused save found `persisted`: a lower row already holds part of the wear.
    pub fn reconcile(&mut self, persisted: u8) {
        if persisted < self.stored {
            self.stored = persisted;
            self.current = self.current.min(persisted);
        } else {
            self.rebase(persisted);
        }
    }

    /// The row now holds `persisted`, after a repair or a reload; unpersisted wear is reapplied.
    pub fn rebase(&mut self, persisted: u8) {
        // Durability stops at zero, so wear beyond a lower reloaded value is dropped.
        let unsaved = self.stored.saturating_sub(self.current);
        self.stored = persisted;
        self.current = persisted.saturating_sub(unsaved);
    }
}

/// How a blow was delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stroke {
    /// A weapon or physical skill.
    Physical,
    /// A wizardry attack.
    Magical,
}

/// The formula a weapon wears with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeaponFamily {
    /// Swords, axes, maces and spears.
    Melee,
    /// Bows and crossbows.
    Bow,
    /// Staffs.
    Staff,
}

/// Both hands of an attacker. A broken weapon still counts by its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WielderHands {
    /// Item in equipment slot 0.
    pub right: Option<ClientItem>,
    /// Item in equipment slot 1.
    pub left: Option<ClientItem>,
    /// Whether this class may fight with a melee weapon in each hand.
    pub dual_wielder: bool,
}

/// The weapon a blow wears down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HandWear {
    /// Equipment slot of the weapon.
    pub slot: u8,
    /// Formula to apply.
    pub family: WeaponFamily,
}

/// Picks the weapon worn by a blow that dealt base damage; only two melee weapons roll the die.
pub fn weapon_hit(hands: WielderHands, stroke: Stroke, dice: &mut dyn Dice) -> Option<HandWear> {
    let right = hands.right.map(legacy_type);
    let left = hands.left.map(legacy_type);
    let worn = |slot, family| Some(HandWear { slot, family });
    let is_staff = right.is_some_and(|kind| (0xa0..0xc0).contains(&kind));
    if stroke == Stroke::Magical {
        return is_staff.then_some(HandWear {
            slot: RIGHT_HAND,
            family: WeaponFamily::Staff,
        });
    }
    let is_melee = |held: Option<u16>| held.is_some_and(|kind| kind < 0x80);
    if hands.dual_wielder && is_melee(right) && is_melee(left) {
        let slot = if dice.roll(HAND_COUNT) == 0 {
            LEFT_HAND
        } else {
            RIGHT_HAND
        };
        return worn(slot, WeaponFamily::Melee);
    }
    if left.is_some_and(|kind| (0x80..BOLTS).contains(&kind)) {
        return worn(LEFT_HAND, WeaponFamily::Bow);
    }
    match right? {
        0x88..=0x8e | 0x90..0xa0 => worn(RIGHT_HAND, WeaponFamily::Bow),
        0..0x80 => worn(RIGHT_HAND, WeaponFamily::Melee),
        0xa0..0xc0 => worn(RIGHT_HAND, WeaponFamily::Staff),
        _ => None,
    }
}

/// Wear of one blow from the weapon's numbers; `min_damage` doubles as a staff's magic power.
pub fn weapon_points(
    family: WeaponFamily,
    min_damage: u32,
    upgrade: u8,
    special: u32,
    defense: u32,
) -> Result<Option<u32>, WearError> {
    let (damage, defense) = (u64::from(min_damage), u64::from(defense));
    let (base, numerator) = match family {
        WeaponFamily::Melee if damage == 0 => return Ok(None),
        WeaponFamily::Melee | WeaponFamily::Bow => (damage + damage / 2, defense * 2),
        WeaponFamily::Staff => {
            let magic = damage / 2 + u64::from(upgrade) * 2;
            (magic + magic / 3, defense)
        }
    };
    let Some(points) = numerator.checked_div(base + u64::from(special)) else {
        return Ok(None);
    };
    let overflow = |_| WearError::Overflow {
        origin: "weapon points",
    };
    u32::try_from(points).map(Some).map_err(overflow)
}

impl WeaponFamily {
    /// Meter this family must exceed to lose a unit.
    pub fn limit(self, rules: &WearRules) -> u32 {
        match self {
            Self::Melee => rules.normal_weapon_limit,
            Self::Bow => rules.bow_limit,
            Self::Staff => rules.staff_limit,
        }
    }
}

/// Rolls once which of slots 0 to 6 a hit wears, without rerolling; hands only wear a shield.
pub fn armor_hit(equipped: impl Fn(u8) -> Option<ClientItem>, dice: &mut dyn Dice) -> Option<u8> {
    let slot = u8::try_from(dice.roll(ARMOR_SLOT_COUNT)).ok()?;
    let kind = legacy_type(equipped(slot)?);
    let wears = if slot <= LEFT_HAND {
        is_shield(kind)
    } else {
        kind != BOLTS && kind != ARROWS
    };
    wears.then_some(slot)
}

/// Defense multiplier of a piece, or none if no configured class may wear it.
pub fn armor_factor(rules: &WearRules, definition: &ItemDefinition) -> Option<u32> {
    if is_shield(legacy_type(definition.client)) {
        return Some(rules.shield_factor);
    }
    let admits = |wanted: &ClassKey| definition.classes.iter().any(|class| &class.key == wanted);
    rules
        .armor_factors
        .iter()
        .find_map(|(class, factor)| admits(class).then_some(*factor))
}

/// Wear added by one hit from the attacker's minimum damage and the piece's undegraded defense.
pub fn armor_points(attacker_min_damage: u32, defense: u32, factor: u32, special: u32) -> Option<u32> {
    if defense == 0 {
        return None;
    }
    let divisor = u64::from(defense) * u64::from(factor) + u64::from(special);
    let points = u64::from(attacker_min_damage).checked_div(divisor)?;
    u32::try_from(points).ok()
}

/// Seconds counter of periodic wear, one byte wide as in 1.02i.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PeriodicClock(u8);

impl PeriodicClock {
    /// Advances one second and reports whether periodic wear is due; 255 is followed by 0.
    pub fn tick(&mut self, rules: &WearRules) -> bool {
        self.0 = self.0.checked_add(1).unwrap_or(0);
        self.0 % rules.periodic_interval == 0
    }
}

/// Slots that wear with time: wings anywhere, rings and pendant only outside safe zones.
pub fn periodic_slots(safe_zone: bool, equipped: impl Fn(u8) -> Option<ClientItem>) -> Vec<u8> {
    let mut slots: Vec<u8> = equipped(WINGS).map(|_| WINGS).into_iter().collect();
    if safe_zone {
        return slots;
    }
    let jewelry = [FIRST_RING, SECOND_RING, PENDANT];
    slots.extend(
        jewelry
            .into_iter()
            .filter(|&slot| equipped(slot).is_some_and(|item| legacy_type(item) != TRANSFORMATION_RING)),
    );
    slots
}

/// Ring slot whose transformation ring wears; the first ring takes priority over the second.
pub fn transformation_ring_slot(equipped: impl Fn(u8) -> Option<ClientItem>) -> Option<u8> {
    let holds_ring = |slot: &u8| equipped(*slot).is_some_and(|item| legacy_type(item) == TRANSFORMATION_RING);
    [FIRST_RING, SECOND_RING].into_iter().find(holds_ring)
}

/// What a fractional loss did to an item's stored durability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drain {
    /// The whole number of units did not change.
    Unchanged,
    /// The stored durability dropped to this value.
    Lowered(u8),
    /// Less than one unit remains: the item must be removed.
    Broke,
}

/// Durability of companions and the transformation ring, which lose fractions of a unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FractionalDurability {
    value: f32,
}

impl FractionalDurability {
    /// Starts from the stored whole units; fractions are not persisted.
    pub fn new(durability: u8) -> Self {
        Self {
            value: f32::from(durability),
        }
    }

    /// Whole units left, which is what is shown and persisted.
    pub fn units(self) -> u8 {
        u8::try_from(truncate(f64::from(self.value))).unwrap_or(u8::MAX)
    }

    /// Removes the loss of `points` at `rate`; below one unit the item breaks, only once.
    pub fn drain(&mut self, points: u32, rate: FractionalRate) -> Drain {
        if self.value < 1.0 {
            return Drain::Unchanged;
        }
        let [first, second] = rate.divisors.map(|divisor| f64::from(divisor.get()));
        let loss = to_single(f64::from(points) * f64::from(rate.multiplier) / first / second);
        let before = self.units();
        self.value -= loss;
        match self.units() {
            0 => Drain::Broke,
            after if after < before => Drain::Lowered(after),
            _ => Drain::Unchanged,
        }
    }
}

fn is_shield(kind: u16) -> bool {
    (0xc0..0xe0).contains(&kind)
}

// The repack stores item numbers from 32 on sixteen groups higher.
fn legacy_type(item: ClientItem) -> u16 {
    let (group, number) = (u16::from(item.group), u16::from(item.number));
    if number < 32 {
        group * 32 + number
    } else {
        (group + 16) * 32 + number - 32
    }
}

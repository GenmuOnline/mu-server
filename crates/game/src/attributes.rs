//! Combat attributes from stats and equipment, following stage 4 evidence F13–F23 and F118–F125.

use std::num::NonZeroU16;

use crate::inventory::equipment::EquipmentItem;
use crate::items::{CatalogError, DurabilityRules, ItemAttributes, OptionKind, Requirements};
use crate::recovery::EquipmentRecovery;
use crate::{DamageRange, Substitutions, WeaponReach, Wizardry};

const RIGHT: usize = 0;
const LEFT: usize = 1;
const GLOVES: usize = 5;
const WINGS: usize = 7;
const HELPER: usize = 8;
const PENDANT: usize = 9;
const RINGS: [usize; 2] = [10, 11];
const LAST_SET_SLOT: usize = 6;
// The entry, life and mana packets carry each resource in an unsigned 16-bit word.
const RESOURCE_LIMIT: u16 = u16::MAX;

/// Class coefficients that are generation data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatRules {
    /// Whether agility adds to strength for unarmed and melee damage.
    pub damage_uses_agility: bool,
    /// Divisors of the minimum and maximum physical damage without a bow.
    pub damage_divisors: [NonZeroU16; 2],
    /// Agility per point of defense, before the final halving.
    pub defense_agility_divisor: NonZeroU16,
    /// Agility per point of dodge.
    pub dodge_agility_divisor: NonZeroU16,
    /// Agility per point of physical attack speed.
    pub attack_speed_agility_divisor: NonZeroU16,
    /// Agility per point of magic attack speed.
    pub magic_speed_agility_divisor: NonZeroU16,
    /// Whether the attack interval comes from twice the magic speed.
    pub interval_uses_magic_speed: bool,
    /// Percentage, from 1 to 100, that each hand keeps with two weapons, if the class has that rule.
    pub dual_wield_percent: Option<u16>,
    /// First equipment slot of an armor set; slots up to the boots complete it.
    pub set_first_slot: u8,
    /// Item numbers that can form a set; empty allows every number.
    pub set_numbers: Vec<u8>,
}

/// Class data needed to calculate combat attributes.
#[derive(Debug, Clone, PartialEq)]
pub struct ClassCombat {
    /// Combat coefficients.
    pub rules: CombatRules,
    /// Vitality of a new character.
    pub initial_vitality: u16,
    /// Energy of a new character.
    pub initial_energy: u16,
    /// Health of a new character.
    pub health: f32,
    /// Mana of a new character.
    pub mana: f32,
    /// Maximum health gained per level.
    pub health_per_level: f32,
    /// Maximum mana gained per level.
    pub mana_per_level: f32,
    /// Maximum health gained per extra point of vitality.
    pub health_per_vitality: f32,
    /// Maximum mana gained per extra point of energy.
    pub mana_per_energy: f32,
    /// AG percentages for strength, agility, vitality, energy and command.
    pub bp_weights: [u32; 5],
}

/// Which hand's roll makes up the physical damage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CountedHands {
    /// The right hand, holding a melee weapon, crossbow or staff.
    Right,
    /// The left hand, holding a bow, or neither hand holding a weapon.
    Left,
    /// Two weapons of a class with the two-weapon rule.
    Both,
}

impl CountedHands {
    /// Selects the minimum used by whoever wears armor against this blow.
    pub fn minimum(self, right: u32, left: u32) -> u32 {
        match self {
            Self::Right => right,
            Self::Left => left,
            Self::Both => right.saturating_add(left),
        }
    }
}

/// The hand's range before applying the grade of its loaded projectiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AmmunitionDamage {
    unloaded: [u32; 2],
    grade: u8,
}

impl AmmunitionDamage {
    fn loaded(self) -> [u32; 2] {
        // The original f32 rates lie just below 3% and just above 5% before truncation.
        self.unloaded.map(|end| {
            let bonus = if self.grade == 1 {
                (end * 3).saturating_sub(1) / 100
            } else {
                end * 5 / 100
            };
            end + bonus + 1
        })
    }
}

/// Values used by combat and shown to the client.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CombatAttributes {
    /// Character level of the calculation, which sets the lowest damage.
    pub level: u16,
    /// Energy of the calculation, which raises the weapon skills.
    pub energy: u16,
    /// Minimum and maximum physical damage of equipment slot 0.
    pub right_hand: [u32; 2],
    /// Minimum and maximum physical damage of equipment slot 1.
    pub left_hand: [u32; 2],
    /// The projectile bonus already included in the bow or crossbow hand.
    pub ammunition_damage: Option<AmmunitionDamage>,
    /// Which of the two hands a physical hit uses, from the item types alone.
    pub counted_hands: CountedHands,
    /// The kind of weapon that fixes the reach of a basic attack, from the item types alone.
    pub reach: WeaponReach,
    /// Minimum and maximum magic damage, before the skill and the staff percentage.
    pub magic_damage: [u32; 2],
    /// Percentage the item in the right hand adds to the damage of a magic skill.
    pub magic_rise: u32,
    /// Hit rating.
    pub attack_rating: u32,
    /// Defense.
    pub defense: u32,
    /// Dodge (successful blocking).
    pub dodge: u32,
    /// Physical attack speed.
    pub attack_speed: u32,
    /// Magic attack speed.
    pub magic_speed: u32,
    /// Speed that fixes the attack interval, before the excellent speed option.
    pub attack_interval_speed: u32,
    /// Critical damage chance in percent.
    pub critical_rate: u32,
    /// Excellent damage chance in percent.
    pub excellent_rate: u32,
    /// Percentage removed from received damage.
    pub damage_reduction: u32,
    /// Percentage of received damage returned to the attacker.
    pub damage_reflect: u32,
    /// Standing and on-kill bonuses from worn equipment.
    pub equipment_recovery: EquipmentRecovery,
    /// Percent the worn excellent options add to the Zen of a kill.
    pub zen_bonus_percent: u32,
    /// Flat damage added after defense by the buffs that are active.
    pub damage_bonus: u32,
    /// Ice, poison, lightning and fire resistance.
    pub resistances: [u8; 4],
    /// Worn items that replace a basic swing with a skill.
    pub substitutions: Substitutions,
    /// Maximum health, with equipment bonuses, up to 65,535.
    pub max_health: f32,
    /// Maximum mana, with equipment bonuses, up to 65,535.
    pub max_mana: f32,
    /// Maximum AG, with equipment bonuses, up to 65,535.
    pub max_ag: u32,
}

impl CombatAttributes {
    /// Calculates combat values from the equipment by slot, including restored gear with unmet requirements.
    pub fn of(
        class: &ClassCombat,
        stats: Requirements,
        equipment: &[Option<EquipmentItem<'_>>; 12],
        durability: &DurabilityRules,
    ) -> Result<Self, CatalogError> {
        let gear = Gear::of(equipment, durability)?;
        let mut hands = hand_damage(&class.rules, stats, &gear);
        let mut magic = magic_damage(stats, &gear);
        let speed = Speed::of(&class.rules, stats, &gear);
        let excellent = weapon_excellence(stats.level, &gear, &mut hands, &mut magic);
        let ammunition_damage = add_ammunition_bonus(&gear, &mut hands);
        split_between_weapons(&class.rules, &gear, &mut hands);
        let armor = ArmorExcellence::of(class, stats, &gear);
        let (defense, dodge) = defense_and_dodge(&class.rules, stats, &gear, armor.blocking_bonuses);
        let [right_hand, left_hand] = hands;
        let max_health = class.base_health(stats) + armor.health + resource_bonus(class, stats, &gear);
        let max_mana = class.base_mana(stats) + armor.mana + wing_bonus(&gear, 0x02);
        let max_ag = class.base_ag(stats).saturating_add(ag_bonus(&gear));
        Ok(Self {
            level: stats.level,
            energy: stats.energy,
            right_hand,
            left_hand,
            ammunition_damage,
            reach: weapon_reach(&gear),
            counted_hands: counted_hands(&class.rules, &gear),
            magic_damage: magic,
            magic_rise: magic_rise(&gear),
            attack_rating: 5 * u32::from(stats.level)
                + 3 * u32::from(stats.agility) / 2
                + u32::from(stats.strength) / 4,
            defense,
            dodge,
            attack_speed: speed.physical + excellent.speed,
            magic_speed: speed.magic + excellent.speed,
            attack_interval_speed: if class.rules.interval_uses_magic_speed {
                speed.magic * 2
            } else {
                speed.physical
            },
            critical_rate: gear.slots[RIGHT..=WINGS]
                .iter()
                .flatten()
                .filter(|piece| piece.luck && piece.durability != 0)
                .map(|_| 4)
                .sum(),
            excellent_rate: excellent.rate,
            damage_reduction: armor.damage_reduction,
            damage_reflect: armor.damage_reflect,
            equipment_recovery: equipment_recovery(&gear, &excellent),
            zen_bonus_percent: armor.zen_bonus_percent,
            damage_bonus: 0,
            resistances: resistances(&gear),
            substitutions: substitutions(&gear),
            max_health: max_health.min(f32::from(RESOURCE_LIMIT)),
            max_mana: max_mana.min(f32::from(RESOURCE_LIMIT)),
            max_ag: max_ag.min(u32::from(RESOURCE_LIMIT)),
        })
    }
}

impl CombatAttributes {
    /// Reapplies the projectile of a paid skill to newly calculated, unaided gear.
    pub fn with_paid_ammunition(self, paid: &Self) -> Self {
        if paid.reach != self.reach {
            return self;
        }
        self.with_paid_ammunition_grade(paid.ammunition_damage.map_or(0, |bonus| bonus.grade))
    }

    /// Uses the spent projectile's grade even if another stack is now equipped.
    pub fn with_paid_ammunition_grade(mut self, grade: u8) -> Self {
        let damage = match self.reach {
            WeaponReach::Bow => &mut self.left_hand,
            WeaponReach::Crossbow => &mut self.right_hand,
            _ => return self,
        };
        let unloaded = self.ammunition_damage.map_or(*damage, |current| current.unloaded);
        let ammunition = matches!(grade, 1 | 2).then_some(AmmunitionDamage { unloaded, grade });
        *damage = ammunition.map_or(unloaded, AmmunitionDamage::loaded);
        self.ammunition_damage = ammunition;
        self
    }

    /// What a magic skill builds its damage on.
    pub fn wizardry(&self) -> Wizardry {
        let [min, max] = self.magic_damage;
        Wizardry {
            damage: DamageRange { min, max },
            rise: self.magic_rise,
            bonus: self.damage_bonus,
        }
    }
}

impl ClassCombat {
    fn base_health(&self, stats: Requirements) -> f32 {
        let extra = f32::from(stats.vitality) - f32::from(self.initial_vitality);
        let levels = f32::from(stats.level.saturating_sub(1));
        (self.health + levels * self.health_per_level + extra * self.health_per_vitality).max(0.0)
    }

    fn base_mana(&self, stats: Requirements) -> f32 {
        let extra = f32::from(stats.energy) - f32::from(self.initial_energy);
        let levels = f32::from(stats.level.saturating_sub(1));
        (self.mana + levels * self.mana_per_level + extra * self.mana_per_energy).max(0.0)
    }

    /// The original adds the weighted stats in order and truncates only the final sum.
    fn base_ag(&self, stats: Requirements) -> u32 {
        let values = [
            stats.strength,
            stats.agility,
            stats.vitality,
            stats.energy,
            stats.command,
        ];
        let total = values
            .into_iter()
            .zip(self.bp_weights)
            .fold(0.0, |total, (value, weight)| {
                total + f64::from(value) * (f64::from(weight) / 100.0)
            });
        truncate_to_u32(total)
    }
}

/// Truncates a nonnegative number, saturating at `u32::MAX`.
pub(crate) fn truncate_to_u32(value: f64) -> u32 {
    if value < 1.0 {
        return 0;
    }
    if value >= f64::from(u32::MAX) {
        return u32::MAX;
    }
    // Shift the significand, with its implicit bit restored, down to the integer part.
    let bits = value.to_bits();
    let exponent = (bits >> 52) - 1023;
    let significand = (bits & ((1 << 52) - 1)) | (1 << 52);
    u32::try_from(significand >> (52 - exponent)).unwrap_or(u32::MAX)
}

/// An equipped item with the values that depend on its condition.
#[derive(Clone, Copy)]
struct Piece {
    group: u8,
    number: u8,
    level: u8,
    durability: u8,
    luck: bool,
    additional: u8,
    excellent: u8,
    wing: u8,
    resistance: [u8; 4],
    speed: u16,
    stats: ItemAttributes,
    /// Percentage of the item's values lost to wear.
    wear: u32,
}

struct Gear {
    slots: [Option<Piece>; 12],
}

impl Gear {
    fn of(equipment: &[Option<EquipmentItem<'_>>; 12], rules: &DurabilityRules) -> Result<Self, CatalogError> {
        let mut slots = [None; 12];
        for (slot, item) in slots.iter_mut().zip(equipment) {
            if let Some(item) = item {
                *slot = Some(Piece::of(*item, rules)?);
            }
        }
        Ok(Self { slots })
    }

    fn at(&self, slot: usize) -> Option<&Piece> {
        self.slots.get(slot).and_then(Option::as_ref)
    }

    fn is(&self, slot: usize, group: u8, numbers: impl Fn(u8) -> bool) -> bool {
        self.at(slot)
            .is_some_and(|piece| piece.group == group && numbers(piece.number))
    }

    fn holds_left_bow(&self) -> bool {
        self.is(LEFT, 4, |number| number < 7 || number == 17)
    }
}

impl Piece {
    fn of(item: EquipmentItem<'_>, rules: &DurabilityRules) -> Result<Self, CatalogError> {
        let EquipmentItem { definition, instance } = item;
        let stats = definition.attributes(instance, rules)?;
        let option = |kind| instance.options.get(&kind).copied().unwrap_or(0);
        Ok(Self {
            group: definition.client.group,
            number: definition.client.number,
            level: instance.level,
            durability: instance.durability,
            luck: option(OptionKind::Luck) != 0,
            additional: option(OptionKind::Additional),
            excellent: option(OptionKind::Excellent),
            wing: option(OptionKind::WingSpecial),
            resistance: definition.resistance,
            speed: definition.weapon.as_ref().map_or(0, |weapon| weapon.attack_speed),
            stats,
            wear: wear_percent(instance.durability, stats.max_durability),
        })
    }

    fn worn(&self, value: u32) -> u32 {
        value - value * self.wear / 100
    }

    fn is_ammunition(&self) -> bool {
        self.group == 4 && matches!(self.number, 7 | 15)
    }

    fn damage(&self) -> [u32; 2] {
        let damage = self.stats.damage.unwrap_or_default();
        if self.is_ammunition() {
            damage
        } else {
            damage.map(|value| self.worn(value))
        }
    }

    fn special(&self, value: u32) -> u32 {
        option_bonus(self.durability, self.stats.max_durability, value)
    }

    fn additional_damage(&self) -> u32 {
        self.special(u32::from(self.additional) * 4)
    }

    /// What the additional option of this item raises, if it raises damage.
    fn additional_kind(&self) -> Option<DamageKind> {
        let alternate = self.wing & 0x20 != 0;
        match (self.group, self.number) {
            (0..=4, _) => Some(DamageKind::Physical),
            (5, _) | (12, 1) => Some(DamageKind::Magic),
            (12, 2) => Some(DamageKind::Physical),
            (12, 3) => (!alternate).then_some(DamageKind::Physical),
            (12, 4) => alternate.then_some(DamageKind::Magic),
            (12, 5) => alternate.then_some(DamageKind::Physical),
            (12, 6) => Some(if alternate {
                DamageKind::Physical
            } else {
                DamageKind::Magic
            }),
            _ => None,
        }
    }

    fn additional_to(&self, kind: DamageKind) -> u32 {
        if self.additional_kind() == Some(kind) {
            self.additional_damage()
        } else {
            0
        }
    }

    fn is_pendant(&self) -> bool {
        self.group == 13 && matches!(self.number, 12 | 13)
    }

    /// The speed the item adds before the attack interval is fixed.
    fn speed(&self) -> u32 {
        if self.durability == 0 {
            return 0;
        }
        let mut speed = u32::from(self.speed);
        if (self.group < 6 || self.is_pendant()) && self.excellent & 0x04 != 0 {
            speed += 7;
        }
        if (self.group, self.number) == (13, 3) && self.additional & 0x04 != 0 {
            speed += 5;
        }
        speed
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DamageKind {
    Physical,
    Magic,
}

/// A bonus added by an option, as it counts at this durability; broken items give none.
pub(crate) fn option_bonus(current: u8, maximum: u16, value: u32) -> u32 {
    if current == 0 {
        return 0;
    }
    value - value * wear_percent(current, maximum) / 100
}

/// The original f32 threshold for 30% of 50 lies just above 15, so 15 already incurs this loss.
fn wear_percent(current: u8, maximum: u16) -> u32 {
    if current == 0 {
        return 100;
    }
    let (current, maximum) = (f32::from(current), f32::from(maximum));
    if current < maximum * 0.2 {
        50
    } else if current < maximum * 0.3 {
        30
    } else if current < maximum * 0.5 {
        20
    } else {
        0
    }
}

/// The kind of weapon that fixes the reach, as Main picks it from the item types.
fn weapon_reach(gear: &Gear) -> WeaponReach {
    let identity = |hand| gear.at(hand).map(|piece| (piece.group, piece.number));
    WeaponReach::from_hands(identity(RIGHT), identity(LEFT))
}

/// The hand a physical hit uses. Only item types matter, so a broken weapon still counts.
fn counted_hands(rules: &CombatRules, gear: &Gear) -> CountedHands {
    let melee = |slot| gear.at(slot).is_some_and(|piece| piece.group < 4);
    if rules.dual_wield_percent.is_some() && melee(RIGHT) && melee(LEFT) {
        CountedHands::Both
    } else if gear.holds_left_bow() {
        CountedHands::Left
    } else if gear.at(RIGHT).is_some_and(|piece| match piece.group {
        0..=3 | 5 => true,
        4 => matches!(piece.number, 8..=14 | 16..),
        _ => false,
    }) {
        CountedHands::Right
    } else {
        CountedHands::Left
    }
}

fn add_both(range: &mut [u32; 2], value: u32) {
    *range = range.map(|end| end + value);
}

fn hand_damage(rules: &CombatRules, stats: Requirements, gear: &Gear) -> [[u32; 2]; 2] {
    let agility = u32::from(stats.agility);
    let bow = gear.holds_left_bow() || gear.is(RIGHT, 4, |number| matches!(number, 8..=14 | 16));
    let base = if bow {
        [agility / 7, agility / 4]
    } else {
        let mut source = u32::from(stats.strength);
        if rules.damage_uses_agility {
            source += agility;
        }
        rules.damage_divisors.map(|divisor| source / u32::from(divisor.get()))
    };
    let wings = gear
        .at(WINGS)
        .map_or(0, |wings| wings.additional_to(DamageKind::Physical));
    [RIGHT, LEFT].map(|slot| {
        let mut damage = base;
        add_both(&mut damage, wings);
        if let Some(piece) = gear.at(slot) {
            let [min, max] = piece.damage();
            damage = [damage[0] + min, damage[1] + max];
            add_both(&mut damage, piece.additional_to(DamageKind::Physical));
        }
        damage
    })
}

fn magic_damage(stats: Requirements, gear: &Gear) -> [u32; 2] {
    let energy = u32::from(stats.energy);
    let mut magic = [energy / 9, energy / 4];
    for slot in [WINGS, RIGHT] {
        if let Some(piece) = gear.at(slot) {
            add_both(&mut magic, piece.additional_to(DamageKind::Magic));
        }
    }
    magic
}

/// Half the magic of the right hand item plus twice its level, lowered by wear.
fn magic_rise(gear: &Gear) -> u32 {
    gear.at(RIGHT).map_or(0, |piece| {
        // The original keeps the lowest damage, before wear, as the item's magic.
        let magic = piece.stats.damage.map_or(0, |[min, _]| min);
        piece.worn(magic / 2 + 2 * u32::from(piece.level))
    })
}

#[derive(Clone, Copy)]
struct Speed {
    physical: u32,
    magic: u32,
}

impl Speed {
    fn of(rules: &CombatRules, stats: Requirements, gear: &Gear) -> Self {
        let weapon = |slot| {
            gear.at(slot)
                .filter(|piece| piece.group < 6 && !piece.is_ammunition())
                .map(Piece::speed)
        };
        let weapons = match (weapon(RIGHT), weapon(LEFT)) {
            (Some(right), Some(left)) => (right + left) / 2,
            (right, left) => right.or(left).unwrap_or(0),
        };
        let others: u32 = [GLOVES, HELPER, PENDANT]
            .into_iter()
            .filter_map(|slot| gear.at(slot))
            .map(Piece::speed)
            .sum();
        let agility = u32::from(stats.agility);
        Self {
            physical: agility / u32::from(rules.attack_speed_agility_divisor.get()) + weapons + others,
            magic: agility / u32::from(rules.magic_speed_agility_divisor.get()) + weapons + others,
        }
    }
}

#[derive(Default)]
struct WeaponExcellence {
    rate: u32,
    speed: u32,
    life_per_kill: u32,
    mana_per_kill: u32,
}

/// Excellent options of both hands and the pendant, in the original order.
fn weapon_excellence(level: u16, gear: &Gear, hands: &mut [[u32; 2]; 2], magic: &mut [u32; 2]) -> WeaponExcellence {
    let mut total = WeaponExcellence::default();
    for slot in [RIGHT, LEFT, PENDANT] {
        let Some(piece) = gear.at(slot) else { continue };
        if piece.group == 6 || piece.durability == 0 {
            continue;
        }
        let [right, left] = hands;
        let targets = if piece.group == 5 || (piece.group, piece.number) == (13, 12) {
            [Some(&mut *magic), None]
        } else {
            [(slot != LEFT).then_some(right), (slot != RIGHT).then_some(left)]
        };
        for damage in targets.into_iter().flatten() {
            if piece.excellent & 0x10 != 0 {
                add_both(damage, u32::from(level) / 20);
            }
            if piece.excellent & 0x08 != 0 {
                *damage = damage.map(|end| end + end * 2 / 100);
            }
        }
        total.rate += if piece.excellent & 0x20 != 0 { 10 } else { 0 };
        total.speed += if piece.excellent & 0x04 != 0 { 7 } else { 0 };
        total.life_per_kill += u32::from(piece.excellent & 0x02 != 0);
        total.mana_per_kill += u32::from(piece.excellent & 0x01 != 0);
    }
    total
}

/// Level 1 and 2 ammunition add 3% or 5%, plus one, to the hand holding the bow.
fn add_ammunition_bonus(gear: &Gear, hands: &mut [[u32; 2]; 2]) -> Option<AmmunitionDamage> {
    let [right, left] = hands;
    let (damage, ammunition, number) = if gear.holds_left_bow() {
        (left, RIGHT, 15)
    } else if gear.is(RIGHT, 4, |number| matches!(number, 8..=14 | 16..)) {
        (right, LEFT, 7)
    } else {
        return None;
    };
    let ammunition = gear
        .at(ammunition)
        .filter(|piece| (piece.group, piece.number) == (4, number))
        .filter(|piece| matches!(piece.level, 1 | 2))?;
    let bonus = AmmunitionDamage {
        unloaded: *damage,
        grade: ammunition.level,
    };
    *damage = bonus.loaded();
    Some(bonus)
}

fn split_between_weapons(rules: &CombatRules, gear: &Gear, hands: &mut [[u32; 2]; 2]) {
    let Some(percent) = rules.dual_wield_percent else {
        return;
    };
    let melee = |slot| gear.at(slot).is_some_and(|piece| piece.group < 4);
    if melee(RIGHT) && melee(LEFT) {
        *hands = hands.map(|hand| hand.map(|end| percentage(end, percent)));
    }
}

/// A truncated percentage, multiplied in 64 bits so that the product cannot wrap.
fn percentage(value: u32, percent: u16) -> u32 {
    let share = u64::from(value) * u64::from(percent) / 100;
    u32::try_from(share).unwrap_or(u32::MAX)
}

/// Excellent options of armor, shields, rings and the helper. Wings are excluded.
#[derive(Default)]
struct ArmorExcellence {
    health: f32,
    mana: f32,
    blocking_bonuses: u8,
    damage_reduction: u32,
    damage_reflect: u32,
    zen_bonus_percent: u32,
}

impl ArmorExcellence {
    fn of(class: &ClassCombat, stats: Requirements, gear: &Gear) -> Self {
        let mut total = Self::default();
        let health = percent_of(class.base_health(stats), 4);
        let mana = percent_of(class.base_mana(stats), 4);
        // The original only counts the excellent options of shields 0 to 15.
        let shield = gear.at(LEFT).filter(|piece| piece.group == 6 && piece.number < 16);
        let pieces = [2, 3, 4, 5, 6, HELPER, RINGS[0], RINGS[1]]
            .into_iter()
            .filter_map(|slot| gear.at(slot))
            .chain(shield)
            .filter(|piece| piece.excellent != 0 && piece.durability != 0)
            .take(8);
        for piece in pieces {
            let bit = |mask| piece.excellent & mask != 0;
            total.health += if bit(0x20) { health } else { 0.0 };
            total.mana += if bit(0x10) { mana } else { 0.0 };
            total.blocking_bonuses += u8::from(bit(0x02));
            total.damage_reduction += if bit(0x08) { 4 } else { 0 };
            total.damage_reflect += if bit(0x04) { 5 } else { 0 };
            total.zen_bonus_percent += if bit(0x01) { 40 } else { 0 };
        }
        total
    }
}

/// Standing recovery from durable jewellery and wings, plus Excellent units on kills.
fn equipment_recovery(gear: &Gear, excellent: &WeaponExcellence) -> EquipmentRecovery {
    let wings = gear
        .at(WINGS)
        .filter(|piece| piece.group == 12 && matches!(piece.number, 0 | 3..=5) && piece.additional_kind().is_none());
    let standing_life_percent = [RINGS[0], RINGS[1], PENDANT]
        .into_iter()
        .filter_map(|slot| gear.at(slot))
        .chain(wings)
        .filter(|piece| piece.durability > 0)
        .map(|piece| u32::from(piece.additional))
        .sum();
    EquipmentRecovery {
        standing_life_percent,
        life_per_kill: excellent.life_per_kill,
        mana_per_kill: excellent.mana_per_kill,
    }
}

/// A truncated percentage of a resource.
fn percent_of(value: f32, percent: u8) -> f32 {
    (value * f32::from(percent) / 100.0).trunc()
}

/// The first transformation ring with condition decides, whatever its level.
fn transformation_level(gear: &Gear) -> Option<u8> {
    RINGS
        .into_iter()
        .filter_map(|slot| gear.at(slot))
        .find(|ring| (ring.group, ring.number) == (13, 10) && ring.durability >= 1)
        .map(|ring| ring.level)
}

/// The Crystal Sword counts by its type alone, so a broken one still does.
fn substitutions(gear: &Gear) -> Substitutions {
    Substitutions {
        transformation_eight: transformation_level(gear) == Some(3),
        crystal_sword: [RIGHT, LEFT]
            .into_iter()
            .any(|slot| gear.is(slot, 2, |number| number == 5)),
    }
}

/// Health from the transformation ring, the guardian angel and second wings.
fn resource_bonus(class: &ClassCombat, stats: Requirements, gear: &Gear) -> f32 {
    let transformation = transformation_level(gear) == Some(5);
    let mut bonus = wing_bonus(gear, 0x01);
    if transformation {
        // trunc(maximum * 20) / 100, as the original computes it.
        bonus += ((class.base_health(stats) * 20.0).trunc() / 100.0).trunc();
    }
    if gear.is(HELPER, 13, |number| number == 0) {
        bonus += 50.0;
    }
    bonus
}

/// The health (`0x01`) or mana (`0x02`) option of second wings.
fn wing_bonus(gear: &Gear, option: u8) -> f32 {
    gear.at(WINGS)
        .filter(|wings| wings.group == 12 && matches!(wings.number, 3..=6))
        .filter(|wings| wings.wing & option != 0 && wings.durability != 0)
        .map_or(0.0, |wings| 50.0 + 5.0 * f32::from(wings.level))
}

fn ag_bonus(gear: &Gear) -> u32 {
    let dinorant = gear.at(HELPER).is_some_and(|piece| {
        (piece.group, piece.number) == (13, 3) && piece.additional & 0x02 != 0 && piece.durability != 0
    });
    if dinorant { 50 } else { 0 }
}

fn defense_and_dodge(rules: &CombatRules, stats: Requirements, gear: &Gear, blocking_bonuses: u8) -> (u32, u32) {
    let agility = u32::from(stats.agility);
    let mut dodge = agility / u32::from(rules.dodge_agility_divisor.get());
    if let Some(left) = gear.at(LEFT) {
        dodge += left.worn(left.stats.blocking);
        if left.group == 6 {
            dodge += left.special(u32::from(left.additional) * 5);
        }
    }
    let mut defense = agility / u32::from(rules.defense_agility_divisor.get());
    for piece in [2, 3, 4, 5, 6, LEFT, WINGS]
        .into_iter()
        .filter_map(|slot| gear.at(slot))
    {
        defense += piece.worn(piece.stats.defense.unwrap_or(0));
        if matches!(piece.group, 7..=11) {
            defense += piece.special(u32::from(piece.additional) * 4);
        }
    }
    if let Some(set) = ArmorSet::of(rules, gear) {
        dodge += dodge / 10;
        if set.plus_ten >= 5 {
            defense += defense / if set.plus_eleven >= 5 { 10 } else { 20 };
        }
    }
    for _ in 0..blocking_bonuses {
        dodge += dodge * 10 / 100;
    }
    (defense * 10 / 20, dodge)
}

struct ArmorSet {
    /// Pieces at +10 or better, including those at +11.
    plus_ten: usize,
    plus_eleven: usize,
}

impl ArmorSet {
    /// A complete set of one item number. A broken piece still counts.
    fn of(rules: &CombatRules, gear: &Gear) -> Option<Self> {
        let first = usize::from(rules.set_first_slot);
        let number = gear.at(first)?.number;
        if !rules.set_numbers.is_empty() && !rules.set_numbers.contains(&number) {
            return None;
        }
        // A set starts at the helm, or at the armor with one +11 piece in the helm's place.
        let missing = match rules.set_first_slot {
            2 => 0,
            3 => 1,
            _ => return None,
        };
        let mut set = Self {
            plus_ten: missing,
            plus_eleven: missing,
        };
        for slot in first..=LAST_SET_SLOT {
            let piece = gear.at(slot).filter(|piece| piece.number == number)?;
            set.plus_ten += usize::from(piece.level >= 10);
            set.plus_eleven += usize::from(piece.level >= 11);
        }
        Some(set)
    }
}

fn resistances(gear: &Gear) -> [u8; 4] {
    let mut highest = [0; 4];
    let jewellery = [RINGS[0], RINGS[1], PENDANT]
        .into_iter()
        .filter_map(|slot| gear.at(slot))
        .filter(|piece| piece.durability != 0);
    for piece in jewellery {
        for (best, column) in highest.iter_mut().zip(piece.resistance) {
            *best = column.saturating_mul(piece.level).max(*best);
        }
    }
    highest
}

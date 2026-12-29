//! The combat values of a playing character, derived from one calculation.

use std::sync::Arc;
use std::time::Duration;

use game::recovery::{Amount, Maxima, Pool, Posture, Potion, Recovery, RecoveryRules, Surroundings, Vitals};
use game::skills::{Restored, SkillBook, SkillCatalog, SkillKey, SkillPlace};
use game::{Buffs, CombatAttributes, Wizardry};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{LevelUp, Life, Mana};
use storage::CharacterCondition;

use crate::profile::skills::{SkillPacketError, skill_addition, skill_change, skill_list};
use crate::wear::WeaponItems;

#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod tests;

// The `26` and `27` packets tell maximums and current values apart by this byte.
const MAXIMUM: u8 = 0xfe;
const CURRENT: u8 = 0xff;

/// Attributes of equipment and supports, and what the character has now: life, mana, AG and experience.
#[derive(Debug, Clone)]
pub struct PlayerCombat {
    /// The equipment's values with the lasting supports added.
    attributes: CombatAttributes,
    /// Boxed so that the message that carries a joining player stays small.
    unaided: Box<Unaided>,
    /// Absent when nothing loaded it, so that a save never writes a made-up value.
    experience: Option<u64>,
    /// Counts the changes of `gear`, so that values kept aside can be told apart.
    revision: u64,
    resources: Resources,
    /// Maximums of the same character without equipment, which potions and pools tell apart.
    base_life: f32,
    base_mana: f32,
    base_ag: u32,
    knight: bool,
    rules: Option<Arc<RecoveryRules>>,
    /// Learned skills and those the equipment gives.
    skills: SkillBook,
    calling: Calling,
    /// Gives each skill the number its client knows it by.
    catalog: Arc<SkillCatalog>,
}

/// What `attributes` are calculated from, so that a support is never added twice.
#[derive(Debug, Clone)]
struct Unaided {
    gear: CombatAttributes,
    weapon_items: WeaponItems,
    aid: Buffs,
}

/// What the class decides about casting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Calling {
    Fighter,
    Wizard,
    Gladiator,
}

/// The only copy of what the character has, with or without a running recovery clock.
#[derive(Debug, Clone)]
enum Resources {
    Still(Vitals),
    Recovering(Box<Recovery>),
}

impl PlayerCombat {
    /// Entry keeps the saved life and mana within the maximums and fills half of the AG.
    pub(crate) fn entering(attributes: CombatAttributes, life: f32, mana: f32) -> Self {
        let vitals = Vitals {
            life: Amount::from_single(life.max(1.0).min(attributes.max_health)),
            mana: Amount::from_single(mana.max(1.0).min(attributes.max_mana)),
            ag: Amount::from_units(attributes.max_ag / 2),
        };
        Self {
            resources: Resources::Still(vitals),
            base_life: attributes.max_health,
            base_mana: attributes.max_mana,
            base_ag: attributes.max_ag,
            knight: false,
            rules: None,
            skills: SkillBook::new(0, Default::default()),
            calling: Calling::Fighter,
            catalog: Arc::default(),
            revision: 0,
            attributes,
            unaided: Box::new(Unaided {
                gear: attributes,
                weapon_items: [None; 2],
                aid: Buffs::default(),
            }),
            experience: None,
        }
    }

    pub(crate) fn with_experience(mut self, experience: u64) -> Self {
        self.experience = Some(experience);
        self
    }

    pub(crate) fn with_skills(mut self, skills: SkillBook, catalog: Arc<SkillCatalog>) -> Self {
        self.skills = skills;
        self.catalog = catalog;
        self
    }

    /// Says which class casts, which decides how its skills hit.
    pub(crate) fn of_class(mut self, class: &str) -> Self {
        self.calling = match class {
            "dark_wizard" => Calling::Wizard,
            "magic_gladiator" => Calling::Gladiator,
            _ => Calling::Fighter,
        };
        self
    }

    pub(crate) fn skills(&self) -> &SkillBook {
        &self.skills
    }

    /// The magic count of the classes that have one.
    pub(crate) fn wizardry(&self) -> Option<Wizardry> {
        matches!(self.calling, Calling::Wizard | Calling::Gladiator).then(|| self.attributes.wizardry())
    }

    /// Keeps what a paid skill left; life follows its own path.
    pub(crate) fn spend(&mut self, paid: Vitals) {
        let mut vitals = self.vitals();
        vitals.mana = paid.mana;
        vitals.ag = paid.ag;
        self.put(vitals);
    }

    /// The addition of each skill the equipment gives, sent ahead of the entry.
    pub(crate) fn granted_skills(&self) -> Result<Vec<Packet>, SkillPacketError> {
        let granted = self.skills.granted();
        granted
            .iter()
            .map(|place| skill_addition(&self.catalog, place))
            .collect()
    }

    /// Every skill the character has.
    pub(crate) fn skill_list(&self) -> Result<Packet, SkillPacketError> {
        skill_list(&self.catalog, &self.skills.listed())
    }

    pub(crate) fn skill_book(&self) -> SkillBook {
        self.skills.clone()
    }

    /// The addition to tell the player, once the saved skill is in the list.
    pub(crate) fn learned(&mut self, saved: SkillPlace) -> Option<Result<Packet, SkillPacketError>> {
        (self.skills.restore(saved.clone()) == Restored::Listed).then(|| skill_addition(&self.catalog, &saved))
    }

    /// Whether the list the player sees changed.
    pub(crate) fn reload_skills(&mut self, saved: Vec<SkillPlace>) -> bool {
        let shown = self.skills.listed();
        self.skills.reload(saved);
        self.skills.listed() != shown
    }

    /// Follows a change of equipment, given as key and level of each worn skill.
    pub(crate) fn wear_skills(&mut self, worn: &[(SkillKey, u8)]) -> Result<Vec<Packet>, SkillPacketError> {
        let changes = self.skills.equip(worn);
        changes
            .iter()
            .map(|change| skill_change(&self.catalog, change))
            .collect()
    }

    /// Experience accumulated until now.
    pub fn experience(&self) -> Option<u64> {
        self.experience
    }

    /// Takes the total left by a grant.
    pub(crate) fn set_experience(&mut self, total: u64) {
        self.experience = Some(total);
    }

    /// Applies what a rule takes from the experience, if it was loaded.
    pub(crate) fn lose_experience(&mut self, remaining: impl FnOnce(u64) -> u64) {
        self.experience = self.experience.map(remaining);
    }

    /// The values that are stored with the position.
    pub(crate) fn condition(&self) -> CharacterCondition {
        CharacterCondition {
            experience: self.experience,
            health: self.life(),
            mana: self.mana(),
        }
    }

    /// Adds the world's recovery numbers; `base` is the same character without equipment.
    pub(crate) fn recovering(mut self, rules: Arc<RecoveryRules>, base: &CombatAttributes, knight: bool) -> Self {
        self.base_life = base.max_health;
        self.base_mana = base.max_mana;
        self.base_ag = base.max_ag;
        self.knight = knight;
        self.rules = Some(rules);
        self
    }

    /// Takes the maximums of the same character without equipment, after its attributes change.
    pub(crate) fn rebase(&mut self, base: &CombatAttributes) {
        self.base_life = base.max_health;
        self.base_mana = base.max_mana;
        self.base_ag = base.max_ag;
    }

    /// Starts the recovery clock on entering the world, so that earlier time gives nothing.
    pub(crate) fn start_clock(&mut self, now: Duration) {
        if let (Resources::Still(vitals), Some(rules)) = (&self.resources, &self.rules) {
            self.resources = Resources::Recovering(Box::new(Recovery::new(*vitals, now, rules)));
        }
    }

    /// The values of the equipment worn now with the lasting supports.
    pub fn attributes(&self) -> &CombatAttributes {
        &self.attributes
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn weapon_items(&self) -> WeaponItems {
        self.unaided.weapon_items
    }

    pub(crate) fn set_weapon_items(&mut self, items: WeaponItems) {
        if self.unaided.weapon_items != items {
            self.revision = self.revision.wrapping_add(1);
            self.unaided.weapon_items = items;
        }
    }

    /// Current life.
    pub fn life(&self) -> f32 {
        self.vitals().life.to_single()
    }

    /// Current mana.
    pub fn mana(&self) -> f32 {
        self.vitals().mana.to_single()
    }

    /// Current AG.
    pub fn ag(&self) -> u32 {
        self.vitals().ag.units()
    }

    /// Lowers life and reports whether nothing is left.
    pub(crate) fn damage(&mut self, amount: u32) -> bool {
        let mut vitals = self.vitals();
        let fell = vitals.take_damage(amount);
        self.put(vitals);
        fell
    }

    /// Fills life and mana, as a character who comes back does.
    pub(crate) fn revive(&mut self) {
        let mut vitals = self.vitals();
        (vitals.life, vitals.mana) = self.respawn_resources();
        self.put(vitals);
    }

    pub(crate) fn respawn_condition(&self) -> CharacterCondition {
        let (life, mana) = self.respawn_resources();
        CharacterCondition {
            experience: self.experience,
            health: life.to_single(),
            mana: mana.to_single(),
        }
    }

    fn respawn_resources(&self) -> (Amount, Amount) {
        (
            Amount::from_single(self.attributes.max_health),
            Amount::from_single(self.attributes.max_mana),
        )
    }

    /// The values of the equipment worn now, without supports.
    pub(crate) fn gear(&self) -> CombatAttributes {
        self.unaided.gear
    }

    /// What equipment would be worth with the supports active now.
    pub(crate) fn under_aid(&self, gear: CombatAttributes) -> CombatAttributes {
        self.unaided.aid.boost(gear)
    }

    /// Takes the attributes of new equipment and returns what the client has to be told.
    pub(crate) fn refit(&mut self, gear: CombatAttributes) -> Result<Vec<Packet>, WriteError> {
        let before = Shown::of(self);
        if self.unaided.gear != gear {
            self.revision = self.revision.wrapping_add(1);
        }
        self.unaided.gear = gear;
        self.recalculate();
        Shown::of(self).changes_since(before)
    }

    /// Takes the supports active now and returns what the client has to be told.
    pub(crate) fn take_aid(&mut self, aid: Buffs) -> Result<Vec<Packet>, WriteError> {
        let before = Shown::of(self);
        self.unaided.aid = aid;
        self.recalculate();
        Shown::of(self).aid_changes_since(before)
    }

    /// Maximum life from class, level and vitality alone.
    pub(crate) fn support_base_health(&self) -> f32 {
        self.base_life
    }

    /// Gives back life to a standing character and tells it, even when nothing changed.
    pub(crate) fn heal(&mut self, points: u32) -> Result<Packet, WriteError> {
        let mut vitals = self.vitals();
        vitals.heal(points, self.maxima().life);
        self.put(vitals);
        Life {
            slot: CURRENT,
            amount: resource_word(self.life()),
        }
        .write()
    }

    /// Keeps the mana a barrier left and returns what the client has to be told.
    pub(crate) fn keep_mana(&mut self, mana: Amount) -> Result<Vec<Packet>, WriteError> {
        let before = Shown::of(self);
        let mut vitals = self.vitals();
        vitals.mana = mana;
        self.put(vitals);
        Shown::of(self).changes_since(before)
    }

    fn recalculate(&mut self) {
        let attributes = self.under_aid(self.unaided.gear);
        self.attributes = attributes;
        let mut vitals = self.vitals();
        vitals.life = vitals.life.min(Amount::from_single(attributes.max_health));
        vitals.mana = vitals.mana.min(Amount::from_single(attributes.max_mana));
        vitals.ag = vitals.ag.min(Amount::from_units(attributes.max_ag));
        self.put(vitals);
    }

    /// Fills life and mana to the new base of a level, which leaves a fallen character down.
    pub(crate) fn refill_for_level(&mut self, base: &CombatAttributes) {
        self.base_life = base.max_health;
        self.base_mana = base.max_mana;
        self.base_ag = base.max_ag;
        let refilled = self.vitals().refilled_by_level_up(self.maxima());
        self.put(refilled);
    }

    /// A level notice fills the client's life and mana bars. The mana packet also carries current AG.
    pub(crate) fn current_resources(&self) -> Result<[Packet; 2], WriteError> {
        let shown = Shown::of(self);
        Ok([shown.current_life()?, shown.current_mana()?])
    }

    #[cfg(test)]
    pub(crate) fn advance(&mut self, now: Duration, safe_zone: bool) -> Result<Vec<Packet>, WriteError> {
        self.advance_with_summons(now, safe_zone, |_| None)
    }

    /// Applies the due recovery pulses and reports each kill recovery to the client.
    pub(crate) fn advance_with_summons(
        &mut self,
        now: Duration,
        safe_zone: bool,
        summon_level: impl Fn(u16) -> Option<u16>,
    ) -> Result<Vec<Packet>, WriteError> {
        let before = Shown::of(self);
        let maxima = self.maxima();
        let gear = self.attributes.equipment_recovery;
        let surroundings = Surroundings {
            safe_zone,
            knight: self.knight,
            posture: Posture::Standing {
                equipment_percent: gear.standing_life_percent,
            },
        };
        let (Resources::Recovering(recovery), Some(rules)) = (&mut self.resources, &self.rules) else {
            return Ok(Vec::new());
        };
        let after_pulses = recovery.advance(now, maxima, surroundings, rules);
        let applications = recovery.recover_kills(now, (maxima, gear), rules, summon_level);

        let mut packets = before.with_vitals(after_pulses).changes_since(before)?;
        for vitals in applications {
            let shown = before.with_vitals(vitals);
            packets.push(shown.current_life()?);
            if gear.mana_per_kill != 0 {
                packets.push(shown.current_mana()?);
            }
        }
        Ok(packets)
    }

    pub(crate) fn queue_kill_recovery(&mut self, now: Duration, level: u16) {
        if let (Resources::Recovering(recovery), Some(rules)) = (&mut self.resources, &self.rules) {
            recovery.queue_monster_kill(now, level, rules);
        }
    }

    pub(crate) fn queue_summon_kill_recovery(&mut self, now: Duration, index: u16) {
        if let (Resources::Recovering(recovery), Some(rules)) = (&mut self.resources, &self.rules) {
            recovery.queue_summon_kill(now, index, rules);
        }
    }

    pub(crate) fn clear_kill_recoveries(&mut self) {
        if let Resources::Recovering(recovery) = &mut self.resources {
            recovery.clear_kill_recoveries();
        }
    }

    /// Gives a spent potion to a living character. Mana is always told, as the original does.
    pub(crate) fn drink(&mut self, potion: Potion, level: u16) -> Result<Vec<Packet>, WriteError> {
        let maxima = self.maxima();
        let Resources::Recovering(recovery) = &mut self.resources else {
            return Ok(Vec::new());
        };
        if recovery.vitals().life == Amount::default() {
            return Ok(Vec::new());
        }
        recovery.drink(potion, level, maxima);
        match potion {
            Potion::Life { .. } => Ok(Vec::new()),
            Potion::Mana { .. } => Ok(vec![Shown::of(self).current_mana()?]),
        }
    }

    /// Whether the character lists the skill and can pay one use of it.
    pub(crate) fn can_use(&self, skill: &SkillKey, mana: u16, ag: u16) -> bool {
        let vitals = self.vitals();
        self.skills.listed().iter().any(|place| place.skill == *skill)
            && vitals.mana >= Amount::from_units(mana.into())
            && vitals.ag >= Amount::from_units(ag.into())
    }

    /// Takes the cost of one use and tells what is left.
    pub(crate) fn pay(&mut self, mana: u16, ag: u16) -> Result<Packet, WriteError> {
        // The caller has checked that it fits, so a shortage takes nothing.
        if let Ok(left) = self.vitals().pay(mana, ag) {
            self.spend(left);
        }
        Shown::of(self).current_mana()
    }

    pub(crate) fn vitals(&self) -> Vitals {
        match &self.resources {
            Resources::Still(vitals) => *vitals,
            Resources::Recovering(recovery) => recovery.vitals(),
        }
    }

    fn put(&mut self, vitals: Vitals) {
        match &mut self.resources {
            Resources::Still(still) => *still = vitals,
            Resources::Recovering(recovery) => {
                recovery.set_life(vitals.life);
                recovery.set_mana(vitals.mana);
                recovery.set_ag(vitals.ag);
            }
        }
    }

    fn maxima(&self) -> Maxima {
        Maxima {
            life: Pool::from_total(self.base_life, self.attributes.max_health),
            mana: Pool::from_total(self.base_mana, self.attributes.max_mana),
            ag: Pool::whole(self.base_ag, self.attributes.max_ag.saturating_sub(self.base_ag)),
        }
    }
}

/// The level and free points, with the maxima they bring.
pub(crate) fn level_packet(level: u16, points: u16, attributes: &CombatAttributes) -> Result<Packet, WriteError> {
    LevelUp {
        level,
        points_to_assign: points,
        max_life: resource_word(attributes.max_health),
        max_mana: resource_word(attributes.max_mana),
        max_ability_points: ag_word(attributes.max_ag),
        added_points: 0,
        max_added_points: 0,
    }
    .write()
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
            life: resource_word(combat.life()),
            mana: resource_word(combat.mana()),
            ag: ag_word(combat.ag()),
        }
    }

    fn with_vitals(self, vitals: Vitals) -> Self {
        Self {
            life: resource_word(vitals.life.to_single()),
            mana: resource_word(vitals.mana.to_single()),
            ag: ag_word(vitals.ag.units()),
            ..self
        }
    }

    // The GameServer trims life before announcing the maximums, and mana after.
    fn changes_since(self, before: Self) -> Result<Vec<Packet>, WriteError> {
        let mut packets = Vec::new();
        packets.extend(self.life_since(before)?);
        packets.extend(self.maxima_since(before)?);
        packets.extend(self.mana_since(before)?);
        Ok(packets)
    }

    // A support announces the maximum before the life or mana it trims.
    fn aid_changes_since(self, before: Self) -> Result<Vec<Packet>, WriteError> {
        let mut packets = self.maxima_since(before)?;
        packets.extend(self.life_since(before)?);
        packets.extend(self.mana_since(before)?);
        Ok(packets)
    }

    fn current_life(self) -> Result<Packet, WriteError> {
        Life {
            slot: CURRENT,
            amount: self.life,
        }
        .write()
    }

    fn life_since(self, before: Self) -> Result<Option<Packet>, WriteError> {
        (self.life != before.life).then(|| self.current_life()).transpose()
    }

    fn maxima_since(self, before: Self) -> Result<Vec<Packet>, WriteError> {
        let mut packets = Vec::new();
        if self.max_life != before.max_life {
            let life = Life {
                slot: MAXIMUM,
                amount: self.max_life,
            };
            packets.push(life.write()?);
        }
        if (self.max_mana, self.max_ag) != (before.max_mana, before.max_ag) {
            let mana = Mana {
                kind: MAXIMUM,
                mana: self.max_mana,
                ag: self.max_ag,
            };
            packets.push(mana.write()?);
        }
        Ok(packets)
    }

    fn current_mana(self) -> Result<Packet, WriteError> {
        Mana {
            kind: CURRENT,
            mana: self.mana,
            ag: self.ag,
        }
        .write()
    }

    fn mana_since(self, before: Self) -> Result<Option<Packet>, WriteError> {
        ((self.mana, self.ag) != (before.mana, before.ag))
            .then(|| self.current_mana())
            .transpose()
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

//! Basic physical attacks, decided from values the caller already computed.

use std::num::NonZeroU32;

pub(crate) mod buffs;
mod damage;
mod hit;
mod magic;
mod substitution;
#[cfg(test)]
mod tests;
mod versus;

use crate::CountedHands;
use damage::Landing;
pub use damage::{Boost, DamageError, DamageRange, DamageSource, PhysicalDamage, Spellcasting};
pub(crate) use damage::{resolve_monster_hit, resolve_monster_hit_reduced};
use hit::roll_accuracy_with;
pub use hit::{Accuracy, roll_accuracy};
pub use magic::Wizardry;
pub use substitution::{Ailment, Ailments, Resistances, Spell, Substitutions};
pub use versus::{AutomaticAreaTargets, VersusRules};

use crate::{Dice, PlayerDefense, ShareMode};

/// The monster reacts to one in this many hits worth reacting to.
const PROVOCATION_SIDES: NonZeroU32 = NonZeroU32::MIN.saturating_add(25);
const PROVOKING_DAMAGE: u32 = 5;

const PERCENT: NonZeroU32 = NonZeroU32::MIN.saturating_add(99);

/// The percentages behind lucky and Excellent attacks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct HitRules {
    /// Chance to strike when the attack rating is lower than the target's evasion.
    pub lucky_hit_percent: u8,
    /// Share of damage a lucky hit keeps before the target's reductions.
    pub lucky_damage_percent: u8,
    /// Bonus over the top of each contributing range on an Excellent hit.
    pub excellent_extra_percent: u8,
}

impl Default for HitRules {
    fn default() -> Self {
        Self {
            lucky_hit_percent: 3,
            lucky_damage_percent: 20,
            excellent_extra_percent: 20,
        }
    }
}

/// What the attacker brings to one swing, read at the instant it is resolved.
#[derive(Clone, Debug, PartialEq)]
pub struct Attacker {
    /// A dead character cannot swing.
    pub alive: bool,
    /// Current life, from which pets and wings are paid.
    pub life: f32,
    /// Character level, which sets the lowest damage.
    pub level: u16,
    /// Attack success rate.
    pub attack_rating: u32,
    /// Straight line the weapon reaches, in tenths of a cell.
    pub reach: u8,
    /// How a kill by this swing would be divided.
    pub share: ShareMode,
    /// Damage of the hands and what changes it.
    pub damage: PhysicalDamage,
    /// Magic damage of a Dark Wizard or Magic Gladiator, for swings replaced by a skill.
    pub spellcasting: Option<Spellcasting>,
    /// Equipment that replaces the swing with a skill.
    pub substitutions: Substitutions,
    /// Percent added to the Zen of a kill this hand finishes.
    pub zen_bonus_percent: u32,
}

/// What the target opposes to one swing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Defender {
    /// Block success rate.
    pub evasion: u32,
    /// Physical defense.
    pub defense: u32,
    /// Resistances to the ailments.
    pub resistances: Resistances,
    /// Ailments already running.
    pub running: Ailments,
}

/// How a swing that was allowed ended.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Hit {
    /// The swing did not connect.
    Missed,
    /// The swing connected.
    Damaged {
        /// Damage dealt, which may be zero.
        amount: u32,
        /// The roll used the top of the range.
        critical: bool,
        /// Top of the range plus a fifth; never set together with `critical`.
        excellent: bool,
        /// Wings ignored the target's defense.
        ignored_defense: bool,
    },
}

/// What the timing policy says about one swing.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Pace {
    /// Within the allowed rate, or nothing measures it.
    #[default]
    OnTime,
    /// Faster than allowed; under observation the swing still counts.
    Excess,
    /// Faster than allowed and dropped.
    Refused,
}

/// Everything one resolved swing decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackOutcome {
    /// The timing verdict, set by the world whether the swing connects or not.
    pub pace: Pace,
    /// Whether it connected and for how much.
    pub hit: Hit,
    /// The roll beat the defense, before reductions, floor and boosts; this wears the weapon.
    pub base_damaged: bool,
    /// Skill that replaced the plain swing, resisted or not.
    pub spell: Option<Spell>,
    /// State put on the target, which stays even if the swing misses.
    pub ailment: Option<Ailment>,
    /// Attacker life left after paying for pets and wings.
    pub life_left: f32,
    /// The damage makes the monster react.
    pub provokes: bool,
}

/// Validates the attack before rolling substitutions, accuracy, damage and the target's reaction in order.
pub fn resolve_hit(attacker: &Attacker, defender: Defender, dice: &mut dyn Dice) -> Result<AttackOutcome, DamageError> {
    resolve_hit_with(attacker, defender, HitRules::default(), dice)
}

pub(crate) fn resolve_hit_with(
    attacker: &Attacker,
    defender: Defender,
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    resolve_swing(attacker, defender, None, rules, dice)
}

/// A player resists the same blow without the monster's interruption roll.
pub(crate) fn resolve_player_hit(
    attacker: &Attacker,
    (player, guard): (PlayerDefense, Option<&crate::Buffs>),
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    resolve_swing(attacker, player.defender, Some((player.reduction, guard)), rules, dice)
}

fn resolve_swing(
    attacker: &Attacker,
    defender: Defender,
    protection: Option<(u32, Option<&crate::Buffs>)>,
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    attacker.check_damage(rules)?;
    let (spell, ailment) = attacker
        .substitutions
        .roll(defender.resistances, defender.running, dice);
    let landing = Landing {
        magic: attacker.substituted(spell),
        replaced: spell.is_some(),
        percent: 100,
        defense: defender.defense,
        reduced: false,
        reduction: protection.map_or(0, |(reduction, _)| reduction),
        guard: protection.and_then(|(_, guard)| guard),
        rules,
    };
    let unresolved = AttackOutcome {
        spell,
        ailment,
        ..AttackOutcome::missed(attacker)
    };
    strike(
        attacker,
        defender.evasion,
        (landing, protection.is_none()),
        unresolved,
        dice,
    )
}

/// What a cast skill hits with.
#[derive(Clone, Copy)]
pub(crate) enum SkillForce {
    /// The magic damage range of the skill and the flat bonus added after defense.
    Magic(DamageRange, u32),
    /// The hands, scaled after defense.
    Hands { percent: u32 },
}

impl Attacker {
    /// Refuses a skill whose damage cannot be rolled, before anything is spent or drawn.
    pub(crate) fn check_skill(&self, force: SkillForce, rules: HitRules) -> Result<(), DamageError> {
        self.check_damage(rules)?;
        match force {
            SkillForce::Magic(range, bonus) => self.check_magic(range, bonus, rules),
            SkillForce::Hands { percent } => self.check_scaled(percent, rules),
        }
    }
}

/// The blow of a cast skill, or of the skill the equipment turns it into.
pub(crate) fn resolve_skill_hit(
    attacker: &Attacker,
    force: SkillForce,
    defender: Defender,
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    resolve_skill(attacker, force, (defender, None), rules, dice)
}

pub(crate) fn resolve_player_skill_hit(
    attacker: &Attacker,
    force: SkillForce,
    (player, guard): (PlayerDefense, Option<&crate::Buffs>),
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    resolve_skill(
        attacker,
        force,
        (player.defender, Some((player.reduction, guard))),
        rules,
        dice,
    )
}

fn resolve_skill(
    attacker: &Attacker,
    force: SkillForce,
    (defender, protection): (Defender, Option<(u32, Option<&crate::Buffs>)>),
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    attacker.check_skill(force, rules)?;
    // Equipment rolls before accuracy, as on a swing, and takes the whole blow over.
    let (spell, ailment) = attacker
        .substitutions
        .roll(defender.resistances, defender.running, dice);
    let (magic, percent) = match (spell, force) {
        (Some(_), _) => (attacker.substituted(spell), 100),
        (None, SkillForce::Magic(range, bonus)) => (Some((range, bonus)), 100),
        (None, SkillForce::Hands { percent }) => (None, percent),
    };
    let landing = Landing {
        magic,
        percent,
        replaced: true,
        defense: defender.defense,
        reduced: false,
        reduction: protection.map_or(0, |(reduction, _)| reduction),
        guard: protection.and_then(|(_, guard)| guard),
        rules,
    };
    let unresolved = AttackOutcome {
        spell,
        ailment,
        ..AttackOutcome::missed(attacker)
    };
    strike(
        attacker,
        defender.evasion,
        (landing, protection.is_none()),
        unresolved,
        dice,
    )
}

/// Accuracy, damage and the target's reaction, in that order.
fn strike(
    attacker: &Attacker,
    evasion: u32,
    (mut landing, monster): (Landing<'_>, bool),
    mut outcome: AttackOutcome,
    dice: &mut dyn Dice,
) -> Result<AttackOutcome, DamageError> {
    landing.reduced = match roll_accuracy_with(attacker.attack_rating, evasion, landing.rules, dice) {
        Accuracy::Miss => return Ok(outcome),
        Accuracy::Full => false,
        Accuracy::Reduced => true,
    };
    (outcome.hit, outcome.base_damaged, outcome.life_left) = attacker.land(landing, dice)?;
    outcome.provokes = monster && provokes(outcome.hit, dice);
    Ok(outcome)
}

/// Whether a hit also interrupts the monster that takes it.
pub(crate) fn provokes(hit: Hit, dice: &mut dyn Dice) -> bool {
    matches!(hit, Hit::Damaged { amount, .. } if amount >= PROVOKING_DAMAGE) && dice.roll(PROVOCATION_SIDES) == 0
}

impl AttackOutcome {
    pub(crate) fn missed(attacker: &Attacker) -> Self {
        Self {
            pace: Pace::default(),
            hit: Hit::Missed,
            base_damaged: false,
            spell: None,
            ailment: None,
            life_left: attacker.life,
            provokes: false,
        }
    }
}

//! Support skills: the numbers a catalog gives them and what they are worth.

use std::mem::discriminant;
use std::num::NonZeroU16;
use std::time::Duration;

use crate::attributes::truncate_to_u32;
use crate::inventory::equipment::EquipmentItem;
use crate::items::{OptionKind, Requirements};
use crate::recovery::Amount;
use crate::{ClassKey, CombatAttributes};

/// A value that grows with the level of the skill and the energy of the caster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Growth {
    /// Added once for the skill, and once more for each of its levels.
    pub per_level: u16,
    /// Energy of the caster per extra point.
    pub energy_divisor: NonZeroU16,
}

/// A rise of an attribute for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raise {
    /// Points it adds.
    pub growth: Growth,
    /// How long it lasts.
    pub lasting: Duration,
    /// Percentage of the points some receiver classes get; the rest get them whole.
    pub class_percents: Vec<(ClassKey, u16)>,
}

/// A rise of the maximum life that grows with the vitality and energy of the caster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fortitude {
    /// Percentage of the receiver's maximum life before any share.
    pub base_percent: u16,
    /// Vitality of the caster per extra percent.
    pub vitality_divisor: NonZeroU16,
    /// Energy of the caster per extra percent.
    pub energy_divisor: NonZeroU16,
    /// Duration before the energy share.
    pub base_seconds: u16,
    /// Energy of the caster per extra second.
    pub seconds_energy_divisor: NonZeroU16,
}

/// A shield of mana: it takes a share of every blow while the holder can pay for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Barrier {
    /// Percentage removed before any share.
    pub base_percent: u16,
    /// Agility of the caster per extra percent.
    pub agility_divisor: NonZeroU16,
    /// Energy of the caster per extra percent.
    pub energy_divisor: NonZeroU16,
    /// Duration before the energy share.
    pub base_seconds: u16,
    /// Energy of the caster per extra second.
    pub seconds_energy_divisor: NonZeroU16,
    /// Percentage of the current mana that each blow costs.
    pub mana_cost_percent: u16,
}

/// A guard that keeps only a percentage of the damage received.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Halving {
    /// Percentage of the damage that gets through.
    pub damage_percent: u16,
    /// How long it lasts.
    pub lasting: Duration,
    /// Item group of shields.
    pub shield_group: u8,
    /// Lowest item number of that group that can guard.
    pub lowest_shield_number: u8,
}

impl Halving {
    /// Whether what the left hand holds is a shield with its skill that can guard.
    pub(crate) fn admits(self, left_hand: Option<EquipmentItem<'_>>) -> bool {
        left_hand.is_some_and(|item| {
            let client = item.definition.client;
            let skilled = item
                .instance
                .options
                .get(&OptionKind::Skill)
                .is_some_and(|&grade| grade != 0);
            skilled && client.group == self.shield_group && client.number >= self.lowest_shield_number
        })
    }
}

/// A rise of the top damage of the left hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CriticalIncrease {
    /// Percentage of the left hand's maximum damage that results.
    pub left_max_percent: u16,
    /// How long it lasts.
    pub lasting: Duration,
}

/// What a support skill does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    /// Gives back life at once.
    Heal(Growth),
    /// Raises the defense, truncating the energy share.
    RaiseDefense(Raise),
    /// Adds damage after defense, keeping the fraction of the energy share to the end.
    RaiseDamage(Raise),
    /// Raises the maximum life.
    Fortitude(Fortitude),
    /// Takes part of the damage for mana.
    Barrier(Barrier),
    /// Guards behind the shield.
    Halving(Halving),
    /// Raises the top damage of the left hand.
    CriticalIncrease(CriticalIncrease),
}

/// What an active support adds to its holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Buff {
    /// Added to the defense.
    Defense(u32),
    /// Added to the damage once defense is taken off.
    Damage(u32),
    /// Added to the maximum life.
    Life(u32),
    /// Share of each blow removed for mana, both as percentages.
    Barrier {
        /// Of the damage.
        reduction: u32,
        /// Of the current mana.
        mana_cost: u32,
    },
    /// Percentage of each blow that gets through.
    Halving(u32),
    /// Percentage of the left hand's maximum damage that results.
    LeftMaximum(u32),
}

#[derive(Debug, Clone, Copy)]
struct Running {
    skill: u8,
    buff: Buff,
    until: Duration,
}

/// The supports active on one player, at most one of each kind.
#[derive(Debug, Clone, Default)]
pub struct Buffs {
    running: Vec<Running>,
}

impl Buffs {
    /// Puts a buff that replaces any of its kind, with a new deadline.
    pub(crate) fn put(&mut self, skill: u8, buff: Buff, until: Duration) {
        self.running
            .retain(|running| discriminant(&running.buff) != discriminant(&buff));
        self.running.push(Running { skill, buff, until });
    }

    /// Drops the shield defense, which another skill interrupts.
    pub(crate) fn end_guard(&mut self) {
        self.running.retain(|running| !matches!(running.buff, Buff::Halving(_)));
    }

    /// Drops what is over at `now` and returns the skills that ended.
    pub(crate) fn expire(&mut self, now: Duration) -> Vec<u8> {
        let ended = self.running.iter().filter(|running| running.until <= now);
        let ended = ended.map(|running| running.skill).collect();
        self.running.retain(|running| now < running.until);
        ended
    }

    /// A blow after the guard and then the barrier, with the mana left once the barrier is paid.
    pub fn soften(&self, damage: u32, mana: Amount) -> (u32, Amount) {
        let guarded = self.running.iter().fold(damage, |damage, running| match running.buff {
            Buff::Halving(kept) if damage > 1 => share(damage, kept),
            _ => damage,
        });
        self.running
            .iter()
            .fold((guarded, mana), |blow, running| match running.buff {
                Buff::Barrier { reduction, mana_cost } => through_barrier(blow, reduction, mana_cost),
                _ => blow,
            })
    }

    /// The attributes with everything active added.
    pub fn boost(&self, attributes: CombatAttributes) -> CombatAttributes {
        self.running.iter().fold(attributes, |mut boosted, running| {
            match running.buff {
                Buff::Defense(points) => boosted.defense = boosted.defense.saturating_add(points),
                Buff::Damage(points) => boosted.damage_bonus = boosted.damage_bonus.saturating_add(points),
                Buff::Life(points) => boosted.max_health = raised_life(boosted.max_health, points),
                Buff::LeftMaximum(percent) => boosted.left_hand[1] = share(boosted.left_hand[1], percent),
                Buff::Barrier { .. } | Buff::Halving(_) => {}
            }
            boosted
        })
    }
}

// The original uses level 0 for anything past the highest skill level.
const HIGHEST_SKILL_LEVEL: u8 = 7;

impl Growth {
    fn base(self, skill_level: u8) -> u32 {
        let level = if skill_level > HIGHEST_SKILL_LEVEL {
            0
        } else {
            skill_level
        };
        u32::from(self.per_level) * (u32::from(level) + 1)
    }

    /// The value keeping the fraction of the energy share, as a fraction of `energy_divisor`.
    fn parts(self, stats: Requirements, skill_level: u8) -> u64 {
        u64::from(self.base(skill_level)) * u64::from(self.energy_divisor.get()) + u64::from(stats.energy)
    }

    /// The value with the energy share truncated before anything else.
    pub(crate) fn truncated(self, stats: Requirements, skill_level: u8) -> u32 {
        self.base(skill_level) + u32::from(stats.energy / self.energy_divisor)
    }
}

impl Raise {
    fn percent_for(&self, class: &ClassKey) -> u64 {
        let listed = self.class_percents.iter().find(|(listed, _)| listed == class);
        listed.map_or(100, |&(_, percent)| percent.into())
    }

    /// Defense points for a receiver of this class.
    pub(crate) fn defense(&self, stats: Requirements, skill_level: u8, receiver: &ClassKey) -> u32 {
        let points = u64::from(self.growth.truncated(stats, skill_level));
        whole(points * self.percent_for(receiver) / 100)
    }

    /// Damage points for a receiver of this class, truncated only once.
    pub(crate) fn damage(&self, stats: Requirements, skill_level: u8, receiver: &ClassKey) -> u32 {
        let parts = self.growth.parts(stats, skill_level) * self.percent_for(receiver);
        whole(parts / (u64::from(self.growth.energy_divisor.get()) * 100))
    }
}

// Every factor is at most 16 bits, so the result always fits.
fn whole(value: u64) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

// The life packets carry the maximum in an unsigned 16-bit word.
fn raised_life(maximum: f32, points: u32) -> f32 {
    let points = f32::from(u16::try_from(points).unwrap_or(u16::MAX));
    (maximum + points).min(f32::from(u16::MAX))
}

impl Fortitude {
    /// Life added to a maximum, fixed at the moment of the cast.
    pub(crate) fn points(self, stats: Requirements, maximum: f32) -> u32 {
        let percent = u32::from(self.base_percent)
            + u32::from(stats.vitality / self.vitality_divisor)
            + u32::from(stats.energy / self.energy_divisor);
        truncate_to_u32(f64::from(maximum) * f64::from(percent) / 100.0)
    }

    /// How long it lasts on a caster without a party.
    pub(crate) fn lasting(self, stats: Requirements) -> Duration {
        let seconds = u64::from(self.base_seconds) + u64::from(stats.energy / self.seconds_energy_divisor);
        Duration::from_secs(seconds)
    }
}

fn share(value: u32, percent: u32) -> u32 {
    whole(u64::from(value) * u64::from(percent) / 100)
}

fn through_barrier((damage, mana): (u32, Amount), reduction: u32, mana_cost: u32) -> (u32, Amount) {
    let cost = Amount::from_units(share(mana.units(), mana_cost));
    if damage == 0 || cost >= mana {
        return (damage, mana);
    }
    (damage.saturating_sub(share(damage, reduction)), mana.less(cost))
}

impl Barrier {
    /// What the barrier takes, as fixed at the moment of the cast.
    pub(crate) fn buff(self, stats: Requirements) -> Buff {
        let reduction = u32::from(self.base_percent)
            + u32::from(stats.agility / self.agility_divisor)
            + u32::from(stats.energy / self.energy_divisor);
        Buff::Barrier {
            reduction,
            mana_cost: self.mana_cost_percent.into(),
        }
    }

    /// How long it lasts.
    pub(crate) fn lasting(self, stats: Requirements) -> Duration {
        let seconds = u64::from(self.base_seconds) + u64::from(stats.energy / self.seconds_energy_divisor);
        Duration::from_secs(seconds)
    }
}

impl Support {
    /// Whether casting it lowers the caster's shield; the critical increase takes its own route.
    pub(crate) fn ends_guard(&self) -> bool {
        !matches!(self, Self::Halving(_) | Self::CriticalIncrease(_))
    }

    /// Whether only the caster can receive it; without parties nobody else is one of theirs.
    pub(crate) fn only_on_self(&self) -> bool {
        matches!(
            self,
            Self::Fortitude(_) | Self::Barrier(_) | Self::Halving(_) | Self::CriticalIncrease(_)
        )
    }
}

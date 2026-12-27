//! Support skills: the numbers a catalog gives them and what they are worth.

use std::mem::discriminant;
use std::time::Duration;

use crate::attributes::truncate_to_u32;
use crate::inventory::equipment::EquipmentItem;
use crate::items::{OptionKind, Requirements};
use crate::recovery::Amount;
use crate::skills::{Quantity, SkillKey, Terms};
use crate::{ClassKey, CombatAttributes};

/// A rise of an attribute for a while.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Raise {
    /// Points it adds.
    pub amount: Quantity,
    /// Seconds it lasts.
    pub seconds: Quantity,
    /// Percentage of the points some receiver classes get; the rest get them whole.
    pub class_percents: Vec<(ClassKey, u16)>,
}

/// A rise of the maximum life.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fortitude {
    /// Percentage of the receiver's maximum life.
    pub percent: Quantity,
    /// Seconds it lasts.
    pub seconds: Quantity,
}

/// A shield of mana: it takes a share of every blow while the holder can pay for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Barrier {
    /// Percentage of each blow it removes.
    pub percent: Quantity,
    /// Percentage of the current mana that each blow costs.
    pub mana_cost_percent: u16,
    /// Seconds it lasts.
    pub seconds: Quantity,
}

/// A guard behind the piece that gives the skill, which takes a share of every blow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halving {
    /// Percentage of each blow it removes.
    pub percent: Quantity,
    /// Seconds it lasts.
    pub seconds: Quantity,
}

impl Halving {
    /// Whether what the left hand holds gives this skill and has its option.
    pub(crate) fn admits(left_hand: Option<EquipmentItem<'_>>, skill: &SkillKey) -> bool {
        left_hand.is_some_and(|item| {
            let skilled = item
                .instance
                .options
                .get(&OptionKind::Skill)
                .is_some_and(|&grade| grade != 0);
            skilled && item.definition.granted_skill() == Some(skill)
        })
    }
}

/// A rise of the top damage of the left hand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CriticalIncrease {
    /// Percentage of the left hand's maximum damage that results.
    pub percent: Quantity,
    /// Seconds it lasts.
    pub seconds: Quantity,
}

/// What a support skill does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Support {
    /// Gives back life at once.
    Heal(Quantity),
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

#[derive(Debug, Clone)]
struct Running {
    skill: SkillKey,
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
    pub(crate) fn put(&mut self, skill: SkillKey, buff: Buff, until: Duration) {
        self.running
            .retain(|running| discriminant(&running.buff) != discriminant(&buff));
        self.running.push(Running { skill, buff, until });
    }

    /// Drops the shield defense, which another skill interrupts.
    pub(crate) fn end_guard(&mut self) {
        self.running.retain(|running| !matches!(running.buff, Buff::Halving(_)));
    }

    /// The skills behind what is active.
    pub fn active(&self) -> impl Iterator<Item = &SkillKey> {
        self.running.iter().map(|running| &running.skill)
    }

    /// Drops what is over at `now` and returns the skills that ended.
    pub(crate) fn expire(&mut self, now: Duration) -> Vec<SkillKey> {
        let ended = self.running.iter().filter(|running| running.until <= now);
        let ended = ended.map(|running| running.skill.clone()).collect();
        self.running.retain(|running| now < running.until);
        ended
    }

    /// A blow after the guard and then the barrier, with the mana left once the barrier is paid.
    pub fn soften(&self, damage: u32, mana: Amount) -> (u32, Amount) {
        self.barrier(self.guard(damage), mana)
    }

    pub(crate) fn guard(&self, damage: u32) -> u32 {
        self.running.iter().fold(damage, |damage, running| match running.buff {
            Buff::Halving(kept) if damage > 1 => share(damage, kept),
            _ => damage,
        })
    }

    /// Applies the mana barrier after every other damage adjustment.
    pub fn barrier(&self, damage: u32, mana: Amount) -> (u32, Amount) {
        self.running
            .iter()
            .fold((damage, mana), |blow, running| match running.buff {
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

impl Raise {
    fn percent_for(&self, class: &ClassKey) -> u64 {
        let listed = self.class_percents.iter().find(|(listed, _)| listed == class);
        listed.map_or(100, |&(_, percent)| percent.into())
    }

    /// Defense points for a receiver of this class.
    pub(crate) fn defense(&self, caster: &CasterStats<'_>, receiver: &ClassKey) -> u32 {
        let points = u64::from(caster.value(&self.amount));
        whole(points * self.percent_for(receiver) / 100)
    }

    /// Damage points for a receiver of this class, keeping the energy fraction to the end.
    pub(crate) fn damage(&self, caster: &CasterStats<'_>, receiver: &ClassKey) -> u32 {
        let energy = u64::from(caster.stats.energy);
        let (divisor, fraction) = match self.amount.terms_for(caster.class).energy_divisor {
            Some(divisor) => (u64::from(divisor.get()), energy % u64::from(divisor.get())),
            None => (1, 0),
        };
        let parts = (u64::from(caster.value(&self.amount)) * divisor + fraction) * self.percent_for(receiver);
        whole(parts / (divisor * 100))
    }
}

// The original uses level 0 for anything past the highest skill level.
const HIGHEST_SKILL_LEVEL: u8 = 7;

impl Terms {
    /// The most a support can read from these terms.
    pub fn support_ceiling(self) -> u32 {
        // Terms only add, so the highest attributes and skill level give the maximum.
        let stats = Requirements {
            level: u16::MAX,
            strength: u16::MAX,
            agility: u16::MAX,
            vitality: u16::MAX,
            energy: u16::MAX,
            command: u16::MAX,
        };
        self.value(stats, HIGHEST_SKILL_LEVEL)
    }
}

/// What the quantities of a support read from whoever casts it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CasterStats<'a> {
    pub(crate) class: &'a ClassKey,
    pub(crate) stats: Requirements,
    pub(crate) skill_level: u8,
}

impl CasterStats<'_> {
    pub(crate) fn value(&self, quantity: &Quantity) -> u32 {
        let level = if self.skill_level > HIGHEST_SKILL_LEVEL {
            0
        } else {
            self.skill_level
        };
        quantity.value(self.class, self.stats, level)
    }

    pub(crate) fn lasting(&self, seconds: &Quantity) -> Duration {
        Duration::from_secs(self.value(seconds).into())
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
    pub(crate) fn points(&self, caster: &CasterStats<'_>, maximum: f32) -> u32 {
        truncate_to_u32(f64::from(maximum) * f64::from(caster.value(&self.percent)) / 100.0)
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
    pub(crate) fn buff(&self, caster: &CasterStats<'_>) -> Buff {
        Buff::Barrier {
            reduction: caster.value(&self.percent),
            mana_cost: self.mana_cost_percent.into(),
        }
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

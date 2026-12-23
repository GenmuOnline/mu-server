//! Support skills: the numbers a catalog gives them and what they are worth.

use std::mem::discriminant;
use std::num::NonZeroU16;
use std::time::Duration;

use crate::attributes::truncate_to_u32;
use crate::items::Requirements;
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
}

/// What an active support adds to its holder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Buff {
    /// Added to the defense.
    Defense(u32),
    /// Added to the damage once defense is taken off.
    Damage(u32),
    /// Added to the maximum life.
    Life(u32),
}

#[derive(Debug, Clone, Copy)]
struct Running {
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
    pub(crate) fn put(&mut self, buff: Buff, until: Duration) {
        self.running
            .retain(|running| discriminant(&running.buff) != discriminant(&buff));
        self.running.push(Running { buff, until });
    }

    /// Drops what is over at `now`; true when something was.
    pub(crate) fn expire(&mut self, now: Duration) -> bool {
        let before = self.running.len();
        self.running.retain(|running| now < running.until);
        self.running.len() != before
    }

    /// The attributes with everything active added.
    pub fn boost(&self, attributes: CombatAttributes) -> CombatAttributes {
        self.running.iter().fold(attributes, |mut boosted, running| {
            match running.buff {
                Buff::Defense(points) => boosted.defense = boosted.defense.saturating_add(points),
                Buff::Damage(points) => boosted.damage_bonus = boosted.damage_bonus.saturating_add(points),
                Buff::Life(points) => boosted.max_health = raised_life(boosted.max_health, points),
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

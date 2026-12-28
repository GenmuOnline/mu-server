use std::num::NonZeroU32;

use thiserror::Error;

use super::{Accuracy, Attacker, CountedHands, Hit, HitRules, PERCENT, Spell, roll_accuracy};
use crate::{Dice, MonsterKind, Victim};

/// Inclusive physical damage of one hand.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DamageRange {
    /// Lowest roll.
    pub min: u32,
    /// Highest roll.
    pub max: u32,
}

/// Physical damage of a character with everything that modifies it already resolved.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PhysicalDamage {
    /// Right hand.
    pub right: DamageRange,
    /// Left hand.
    pub left: DamageRange,
    /// Which rolls count.
    pub counted: CountedHands,
    /// Flat damage added after defense by buffs and drinks.
    pub bonus: u32,
    /// Pets and wings, applied in order after the floor.
    pub boosts: Vec<Boost>,
    /// Wing option that ignores defense when a roll in 100 does not exceed it; zero for none.
    pub ignore_defense_rate: u8,
    /// Chance in 100 of a critical hit.
    pub critical_rate: u8,
    /// Chance in 100 of an excellent hit.
    pub excellent_rate: u8,
}

impl PhysicalDamage {
    pub(crate) fn minimum(&self) -> u32 {
        match self.counted {
            CountedHands::Right => self.right.min,
            CountedHands::Left => self.left.min,
            CountedHands::Both => self.right.min.saturating_add(self.left.min),
        }
    }
}

/// Which range of an attacker could not be rolled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DamageSource {
    /// Right hand.
    RightHand,
    /// Left hand.
    LeftHand,
    /// Poison spell.
    PoisonSpell,
    /// Ice spell.
    IceSpell,
    /// A cast skill.
    Skill,
}

/// The damage of an attacker cannot be calculated.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum DamageError {
    /// The lowest roll is above the highest.
    #[error("{hand:?} damage runs from {min} down to {max}")]
    InvertedRange {
        /// Offending range.
        hand: DamageSource,
        /// Lowest roll.
        min: u32,
        /// Highest roll.
        max: u32,
    },
    /// The range has more values than one roll can cover.
    #[error("{hand:?} damage from {min} to {max} is too wide to roll")]
    RangeTooWide {
        /// Offending range.
        hand: DamageSource,
        /// Lowest roll.
        min: u32,
        /// Highest roll.
        max: u32,
    },
    /// The highest possible hit does not fit in 32 bits.
    #[error("the highest possible hit does not fit in 32 bits")]
    Overflow,
}

/// One effect of a pet or wings on the damage, paid with life.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Boost {
    /// Percentage of the damage it leaves.
    pub percent: u32,
    /// Life it takes; without enough of it the damage is not scaled.
    pub life_cost: u8,
    /// Applies only when no skill replaced the swing.
    pub plain_swing_only: bool,
}

/// Magic damage already raised by the skill and the staff.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Spellcasting {
    /// Damage of the poison skill.
    pub poison: DamageRange,
    /// Damage of the ice skill.
    pub ice: DamageRange,
    /// Flat damage added after defense by buffs and drinks.
    pub bonus: u32,
}

#[derive(Clone, Copy)]
enum Peak {
    Critical,
    Excellent,
}

/// A swing that connected, with what decides its formula.
#[derive(Clone, Copy)]
pub(super) struct Landing<'a> {
    /// Range and flat bonus of a magic blow; absent, the hands are rolled.
    pub(super) magic: Option<(DamageRange, u32)>,
    /// Percentage a weapon skill leaves of the finished damage.
    pub(super) percent: u32,
    /// A skill took the place of the plain swing.
    pub(super) replaced: bool,
    pub(super) defense: u32,
    pub(super) reduced: bool,
    pub(super) reduction: u32,
    pub(super) guard: Option<&'a crate::Buffs>,
    pub(super) rules: HitRules,
}

/// What the dice gave before defense.
struct Rolled {
    peak: Option<Peak>,
    damage: i64,
    bonus: u32,
}

impl Attacker {
    /// Refuses ranges that cannot be rolled and hits that would not fit, whatever the dice say.
    pub(crate) fn check_damage(&self, rules: HitRules) -> Result<(), DamageError> {
        self.highest_swing(rules).map(|_| ())
    }

    /// Refuses a weapon skill whose highest hit would not fit.
    pub(super) fn check_scaled(&self, percent: u32, rules: HitRules) -> Result<(), DamageError> {
        scaled(self.highest_swing(rules)?.into(), percent).map(|_| ())
    }

    fn highest_swing(&self, rules: HitRules) -> Result<u32, DamageError> {
        let damage = &self.damage;
        damage.right.check(DamageSource::RightHand)?;
        damage.left.check(DamageSource::LeftHand)?;
        let excellent = damage.excellent_rate > 0;
        let top = |range: DamageRange| {
            let max = u64::from(range.max);
            let extra = if excellent {
                max * u64::from(rules.excellent_extra_percent) / 100
            } else {
                0
            };
            max + extra
        };
        let hands = match damage.counted {
            CountedHands::Right => top(damage.right),
            CountedHands::Left => top(damage.left),
            CountedHands::Both => top(damage.right) + top(damage.left),
        };
        let mut highest = hands + u64::from(damage.bonus);
        if let Some(casting) = self.spellcasting {
            casting.poison.check(DamageSource::PoisonSpell)?;
            casting.ice.check(DamageSource::IceSpell)?;
            let spell = top(casting.poison).max(top(casting.ice));
            highest = highest.max(spell + u64::from(casting.bonus));
        }
        damage.check_boosted(highest.max(u64::from(self.level / 10).max(1)))
    }

    /// Rolls wings and dice; returns the hit, whether it beat the defense and the life left.
    pub(super) fn land(&self, landing: Landing<'_>, dice: &mut dyn Dice) -> Result<(Hit, bool, f32), DamageError> {
        // The original compares with "not above", one roll in a hundred more than the rate.
        let rate = self.damage.ignore_defense_rate;
        let ignored_defense = rate > 0 && dice.roll(PERCENT) <= rate.into();
        let rolled = self.roll_formula(landing.magic, landing.rules, dice);
        let defense = if ignored_defense { 0 } else { landing.defense };
        let mut damage = rolled.damage - i64::from(defense) + i64::from(rolled.bonus);
        let base_damaged = damage > 0;
        if landing.reduced {
            damage = damage * i64::from(landing.rules.lucky_damage_percent) / 100;
        }
        damage -= damage * i64::from(landing.reduction.min(100)) / 100;
        let mut damage = floored(damage, self.level);
        if let (Some(guard), Ok(positive)) = (landing.guard, u32::try_from(damage)) {
            damage = i64::from(guard.guard(positive));
        }
        let (amount, life_left) = self.damage.boosted(damage, self.life, landing.replaced)?;
        let amount = scaled(amount.into(), landing.percent)?;
        let hit = Hit::Damaged {
            amount,
            critical: matches!(rolled.peak, Some(Peak::Critical)),
            excellent: matches!(rolled.peak, Some(Peak::Excellent)),
            ignored_defense,
        };
        Ok((hit, base_damaged, life_left))
    }

    /// A magic blow rolls its range; anything else rolls the hands.
    fn roll_formula(&self, magic: Option<(DamageRange, u32)>, rules: HitRules, dice: &mut dyn Dice) -> Rolled {
        let Some((range, bonus)) = magic else {
            let peak = self.damage.roll_peak(dice);
            return Rolled {
                peak,
                damage: self.damage.roll_hands(peak, rules, dice),
                bonus: self.damage.bonus,
            };
        };
        // The original draws once and discards it before the range.
        dice.roll(NonZeroU32::MIN);
        let damage = range.roll(dice);
        let peak = self.damage.roll_peak(dice);
        Rolled {
            peak,
            damage: peak.map_or(damage, |peak| peak.of(range, rules)),
            bonus,
        }
    }

    /// The range of the magic blow that replaced a swing, for a class that has one.
    pub(super) fn substituted(&self, spell: Option<Spell>) -> Option<(DamageRange, u32)> {
        let (spell, casting) = spell.zip(self.spellcasting)?;
        let range = match spell {
            Spell::Poison => casting.poison,
            Spell::Ice => casting.ice,
        };
        Some((range, casting.bonus))
    }

    /// Refuses a skill range that cannot be rolled or would not fit.
    pub(super) fn check_magic(&self, range: DamageRange, bonus: u32, rules: HitRules) -> Result<(), DamageError> {
        range.check(DamageSource::Skill)?;
        let max = u64::from(range.max);
        let extra = if self.damage.excellent_rate > 0 {
            max * u64::from(rules.excellent_extra_percent) / 100
        } else {
            0
        };
        // A magic blow adds only its own flat bonus, never the physical one.
        self.damage.check_boosted(max + extra + u64::from(bonus)).map(|_| ())
    }
}

impl Peak {
    fn of(self, range: DamageRange, rules: HitRules) -> i64 {
        let top = i64::from(range.max);
        match self {
            Self::Critical => top,
            Self::Excellent => top + top * i64::from(rules.excellent_extra_percent) / 100,
        }
    }
}

impl PhysicalDamage {
    /// A zero rate is not rolled; excellent is rolled last and wins.
    fn roll_peak(&self, dice: &mut dyn Dice) -> Option<Peak> {
        let mut peak = None;
        for (rate, won) in [
            (self.critical_rate, Peak::Critical),
            (self.excellent_rate, Peak::Excellent),
        ] {
            if rate > 0 && dice.roll(PERCENT) < rate.into() {
                peak = Some(won);
            }
        }
        peak
    }

    /// Both hands are always rolled, whichever of them counts.
    fn roll_hands(&self, peak: Option<Peak>, rules: HitRules, dice: &mut dyn Dice) -> i64 {
        let [right, left] = [self.right, self.left].map(|hand| {
            let rolled = hand.roll(dice);
            peak.map_or(rolled, |peak| peak.of(hand, rules))
        });
        match self.counted {
            CountedHands::Right => right,
            CountedHands::Left => left,
            CountedHands::Both => right + left,
        }
    }

    /// Only boosts that raise damage can push it past the limit.
    fn check_boosted(&self, highest: u64) -> Result<u32, DamageError> {
        let mut raising = self.boosts.iter().filter(|boost| boost.percent > 100);
        let boosted = raising.try_fold(highest, |damage, boost| {
            damage.checked_mul(boost.percent.into()).map(|scaled| scaled / 100)
        });
        boosted
            .and_then(|damage| u32::try_from(damage).ok())
            .ok_or(DamageError::Overflow)
    }

    /// Pays each pet or wing from what the previous one left; unpaid life empties it and adds nothing.
    fn boosted(&self, damage: i64, life: f32, replaced: bool) -> Result<(u32, f32), DamageError> {
        let (mut damage, mut life) = (damage, life);
        for boost in &self.boosts {
            if boost.plain_swing_only && replaced {
                continue;
            }
            if boost.life_cost > 0 && !pay(&mut life, boost.life_cost) {
                continue;
            }
            damage = damage.checked_mul(boost.percent.into()).ok_or(DamageError::Overflow)? / 100;
        }
        let damage = u32::try_from(damage).map_err(|_| DamageError::Overflow)?;
        Ok((damage, life))
    }
}

fn scaled(damage: u64, percent: u32) -> Result<u32, DamageError> {
    let scaled = damage.checked_mul(percent.into()).ok_or(DamageError::Overflow)?;
    u32::try_from(scaled / 100).map_err(|_| DamageError::Overflow)
}

/// Takes the cost; a life that cannot cover it is emptied instead.
fn pay(life: &mut f32, cost: u8) -> bool {
    let left = *life - f32::from(cost);
    *life = left.max(0.0);
    left >= 0.0
}

/// A monster's blow: the shared accuracy, one damage roll against defense and the level floor.
pub(crate) fn resolve_monster_hit(
    kind: &MonsterKind,
    victim: Victim,
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Option<Hit> {
    resolve_monster_hit_reduced(kind, victim, 0, rules, dice)
}

pub(crate) fn resolve_monster_hit_reduced(
    kind: &MonsterKind,
    victim: Victim,
    reduction: u32,
    rules: HitRules,
    dice: &mut dyn Dice,
) -> Option<Hit> {
    let range = DamageRange {
        min: kind.min_damage,
        max: kind.max_damage,
    };
    if range.max < range.min {
        return None;
    }
    let accuracy = roll_accuracy(kind.accuracy, victim.evasion, rules, dice);
    if accuracy == Accuracy::Miss {
        return Some(Hit::Missed);
    }
    let mut damage = range.roll(dice) - i64::from(victim.defense);
    if accuracy == Accuracy::Reduced {
        damage = damage * i64::from(rules.lucky_damage_percent) / 100;
    }
    damage -= damage * i64::from(reduction.min(100)) / 100;
    Some(Hit::Damaged {
        amount: u32::try_from(floored(damage, kind.level)).unwrap_or(u32::MAX),
        critical: false,
        excellent: false,
        ignored_defense: false,
    })
}

impl DamageRange {
    fn check(self, hand: DamageSource) -> Result<(), DamageError> {
        let (min, max) = (self.min, self.max);
        let width = max
            .checked_sub(min)
            .ok_or(DamageError::InvertedRange { hand, min, max })?;
        match width.checked_add(1) {
            Some(_) => Ok(()),
            None => Err(DamageError::RangeTooWide { hand, min, max }),
        }
    }

    fn roll(self, dice: &mut dyn Dice) -> i64 {
        let width = self.max.saturating_sub(self.min);
        let face = if width == u32::MAX {
            // A full range needs 2^32 faces, so two independent 16-bit rolls form the result.
            const HALF: NonZeroU32 = NonZeroU32::MIN.saturating_add(0xffff);
            let upper = dice.roll(HALF);
            let lower = dice.roll(HALF);
            (upper << 16) | lower
        } else {
            let sides = NonZeroU32::MIN.saturating_add(width);
            dice.roll(sides)
        };
        i64::from(self.min) + i64::from(face)
    }
}

/// Damage under a tenth of the attacker's level becomes that tenth, or one.
fn floored(damage: i64, level: u16) -> i64 {
    let floor = i64::from(level / 10);
    if damage < floor { floor.max(1) } else { damage }
}

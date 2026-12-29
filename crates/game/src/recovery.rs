//! Life, mana and AG that come back over time, after kills or from potions.

use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use thiserror::Error;

use crate::items::ItemKey;

const SCALE: u64 = 1000;

/// A resource amount in thousandths, so partial recovery is not lost between pulses.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct Amount(u64);

impl Amount {
    /// A whole number of points.
    pub fn from_units(units: u32) -> Self {
        Self(u64::from(units) * SCALE)
    }

    /// A precise amount, in thousandths of a point.
    pub fn from_thousandths(thousandths: u64) -> Self {
        Self(thousandths)
    }

    /// The whole points a client is told about.
    pub fn units(self) -> u32 {
        u32::try_from(self.0 / SCALE).unwrap_or(u32::MAX)
    }

    /// The thousandths in a single precision value; the rest is dropped and negatives count as zero.
    pub fn from_single(value: f32) -> Self {
        if value.is_nan() || value.is_sign_negative() {
            return Self::default();
        }
        let bits = value.to_bits();
        let (exponent, fraction) = ((bits >> 23) & 0xff, bits & 0x007f_ffff);
        let (mantissa, exponent) = match exponent {
            0 => (fraction, 1),
            0xff => return Self(u64::MAX),
            _ => (fraction | 0x0080_0000, exponent),
        };
        // The value is `mantissa * 2^(exponent - 150)`.
        let scaled = u128::from(mantissa) * u128::from(SCALE);
        let thousandths = match exponent.checked_sub(150) {
            Some(up) => scaled.saturating_mul(1_u128.checked_shl(up).unwrap_or(u128::MAX)),
            None => scaled.checked_shr(150 - exponent).unwrap_or(0),
        };
        Self::saturated(thousandths)
    }

    /// The nearest single precision value, for code and columns that keep resources as `float`.
    pub fn to_single(self) -> f32 {
        let units = self.units();
        let high = u16::try_from(units >> 16).unwrap_or(u16::MAX);
        let low = u16::try_from(units & 0xffff).unwrap_or(u16::MAX);
        let part = u16::try_from(self.0 % SCALE).unwrap_or(0);
        f32::from(high) * 65_536.0 + f32::from(low) + f32::from(part) / 1000.0
    }

    /// Whole tenths of `maximum` reached by this amount, capped at 10, and zero when the maximum is zero.
    pub fn tenths_of(self, maximum: Self) -> u8 {
        let tenths = (u128::from(self.0) * 10).checked_div(u128::from(maximum.0));
        tenths.map_or(0, |tenths| u8::try_from(tenths.min(10)).unwrap_or(10))
    }

    fn saturated(thousandths: u128) -> Self {
        Self(u64::try_from(thousandths).unwrap_or(u64::MAX))
    }

    // Widened so that no configured rate can overflow.
    fn ratio(self, numerator: u32, denominator: u32) -> Self {
        Self::saturated(u128::from(self.0) * u128::from(numerator) / u128::from(denominator))
    }

    pub(crate) fn less(self, cost: Self) -> Self {
        Self(self.0.saturating_sub(cost.0))
    }

    fn whole(self) -> Self {
        Self::from_units(self.units())
    }
}

/// A maximum and what equipment or effects add to it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pool {
    /// The maximum without additions.
    pub base: Amount,
    /// What is added to the maximum.
    pub bonus: Amount,
}

impl Pool {
    /// A pool in whole points.
    pub fn whole(base: u32, bonus: u32) -> Self {
        Self {
            base: Amount::from_units(base),
            bonus: Amount::from_units(bonus),
        }
    }

    /// Splits a total that already includes the additions, as combat attributes report it.
    pub fn from_total(base: f32, total: f32) -> Self {
        let base = Amount::from_single(base);
        Self {
            base,
            bonus: Amount(Amount::from_single(total).0.saturating_sub(base.0)),
        }
    }

    fn total(self) -> Amount {
        Amount(self.base.0.saturating_add(self.bonus.0))
    }
}

/// The three maxima of a character.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Maxima {
    /// Life.
    pub life: Pool,
    /// Mana.
    pub mana: Pool,
    /// Ability gauge.
    pub ag: Pool,
}

/// What a character currently has.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Vitals {
    /// Life; zero means dead.
    pub life: Amount,
    /// Mana.
    pub mana: Amount,
    /// Ability gauge.
    pub ag: Amount,
}

impl Vitals {
    /// Vitals in whole points.
    pub fn new(life: u32, mana: u32, ag: u32) -> Self {
        Self {
            life: Amount::from_units(life),
            mana: Amount::from_units(mana),
            ag: Amount::from_units(ag),
        }
    }

    /// Lowers life and reports whether the victim fell.
    pub fn take_damage(&mut self, amount: u32) -> bool {
        let amount = u16::try_from(amount).unwrap_or(u16::MAX);
        let left = self.life.to_single() - f32::from(amount);
        self.life = if left < 1.0 {
            Amount::default()
        } else {
            Amount::from_single(left)
        };
        self.life == Amount::default()
    }

    /// Gives back life up to the maximum; the dead stay dead.
    pub fn heal(&mut self, amount: u32, life: Pool) {
        if self.life > Amount::default() {
            add(&mut self.life, Amount::from_units(amount), life);
        }
    }

    /// What is left after paying a skill; nothing is taken unless both costs fit.
    pub fn pay(self, mana: u16, ag: u16) -> Result<Self, Shortage> {
        let mana = Amount::from_units(mana.into());
        let ag = Amount::from_units(ag.into());
        let left = self.mana.0.checked_sub(mana.0).ok_or(Shortage::Mana)?;
        let ag_left = self.ag.0.checked_sub(ag.0).ok_or(Shortage::Ag)?;
        Ok(Self {
            life: self.life,
            // The original keeps the mana left as a whole number.
            mana: Amount(left).whole(),
            ag: Amount(ag_left),
        })
    }
}

/// The resource that does not cover a skill.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum Shortage {
    /// Not enough mana.
    #[error("not enough mana")]
    Mana,
    /// Not enough AG.
    #[error("not enough AG")]
    Ag,
}

impl Vitals {
    /// A new level restores life and mana to their base maxima and leaves AG; the fallen stay as they were.
    pub fn refilled_by_level_up(self, maxima: Maxima) -> Self {
        // Coming back refills them, so a level never revives.
        if self.life == Amount::default() {
            return self;
        }
        Self {
            life: maxima.life.base,
            mana: maxima.mana.base,
            ag: self.ag,
        }
    }
}

/// Mana and AG that return on their own.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResourceRules {
    /// Pulses between two recoveries.
    pub every_pulses: u32,
    /// Share of the total mana recovered, in thousandths.
    pub mana_per_mille: u32,
    /// Fixed AG recovered inside a safe zone.
    pub ag_safe_base: u32,
    /// Fixed AG recovered elsewhere.
    pub ag_open_base: u32,
    /// Percentage of the total AG added for a knight.
    pub ag_knight_percent: u32,
    /// Multiplier of each whole hundred of total AG for the other classes.
    pub ag_other_percent: u32,
}

/// Recovery while resting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RestRules {
    /// Pulses between two recoveries.
    pub every_pulses: u32,
    /// Percentage of the total life and mana recovered before equipment options.
    pub percent: u32,
}

/// What a potion restores.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Potion {
    /// Life delivered over several pulses.
    Life {
        /// Fixed part.
        flat: u32,
        /// Amount the fixed part loses per character level.
        per_level: u32,
        /// Percentage of the maximum life without additions.
        percent: u32,
    },
    /// Mana restored at once.
    Mana {
        /// Fixed part.
        flat: u32,
        /// Amount the fixed part loses per character level.
        per_level: u32,
        /// Percentage of the total maximum mana.
        percent: u32,
    },
}

/// Recovery numbers of one world's game profile.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryRules {
    /// Time between two pulses.
    pub pulse: Duration,
    /// Mana and AG.
    pub resources: ResourceRules,
    /// Life and mana while resting.
    pub rest: RestRules,
    /// Pulses between two recoveries granted by equipment.
    pub equipment_every_pulses: u32,
    /// Delay between a direct monster kill and the recovery it gives.
    pub kill_delay: Duration,
    /// Divisor of each resource's maximum per Excellent recovery unit.
    pub kill_bonus_divisor: NonZeroU32,
    /// Pending kill recoveries a character can hold.
    pub kill_queue_capacity: NonZeroUsize,
    /// Largest share of a cure delivered in one pulse.
    pub potion_pulse_percent: u32,
    /// Refuse potions when their resource is already full.
    pub refuse_full: bool,
    /// Usable potions by catalog key.
    pub potions: BTreeMap<ItemKey, Potion>,
}

/// Recovery bonuses from the equipment the character wears.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct EquipmentRecovery {
    /// Percentage of life granted each standing recovery pulse.
    pub standing_life_percent: u32,
    /// Excellent life recovery units earned per monster kill.
    pub life_per_kill: u32,
    /// Excellent mana recovery units earned per monster kill.
    pub mana_per_kill: u32,
}

/// How a character is spending this pulse.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Posture {
    /// Not resting.
    Standing {
        /// Life percentage granted by the recovery options of worn equipment.
        equipment_percent: u32,
    },
    /// Sitting or leaning.
    Resting {
        /// Option percentage added to the resting rate.
        option_percent: u32,
    },
}

/// Facts about the character that change what a pulse gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Surroundings {
    /// The cell is inside a safe zone.
    pub safe_zone: bool,
    /// The character recovers AG as a knight does.
    pub knight: bool,
    /// Resting or not.
    pub posture: Posture,
}

#[derive(Clone, Copy, Debug, Default)]
struct Cure {
    pending: Amount,
    portion: Amount,
}

#[derive(Clone, Copy, Debug, Default)]
struct Counters {
    resources: u32,
    // Rest and equipment share one count and differ only in the number they wait for.
    life: u32,
}

impl Counters {
    fn due(counter: &mut u32, every: u32) -> bool {
        *counter += 1;
        let due = *counter >= every;
        if due {
            *counter = 0;
        }
        due
    }
}

/// The recovery clock and vitals of one character.
#[derive(Clone, Debug)]
pub struct Recovery {
    vitals: Vitals,
    next_pulse: Duration,
    counters: Counters,
    cure: Cure,
    kills: VecDeque<KillRecovery>,
}

#[derive(Clone, Copy, Debug)]
struct KillRecovery {
    due: Duration,
    level: KillLevel,
}

#[derive(Clone, Copy, Debug)]
enum KillLevel {
    Recorded(u16),
    SummonIndex(u16),
}

impl Recovery {
    /// Starts the clock at `now`; the first pulse comes one interval later.
    pub fn new(vitals: Vitals, now: Duration, rules: &RecoveryRules) -> Self {
        Self {
            vitals,
            next_pulse: now.saturating_add(rules.pulse),
            counters: Counters::default(),
            cure: Cure::default(),
            kills: VecDeque::new(),
        }
    }

    /// Current life, mana and AG.
    pub fn vitals(&self) -> Vitals {
        self.vitals
    }

    /// Records damage or a cost. Reaching zero life cancels pending cures and kill recoveries.
    pub fn set_life(&mut self, life: Amount) {
        self.vitals.life = life;
        if life == Amount::default() {
            self.cure = Cure::default();
            self.clear_kill_recoveries();
        }
    }

    /// Discards recoveries already scheduled for this character.
    pub fn clear_kill_recoveries(&mut self) {
        self.kills.clear();
    }

    /// Records a mana cost.
    pub fn set_mana(&mut self, mana: Amount) {
        self.vitals.mana = mana;
    }

    /// Records an AG cost.
    pub fn set_ag(&mut self, ag: Amount) {
        self.vitals.ag = ag;
    }

    /// Applies every pulse due by `now` and returns the resulting vitals.
    pub fn advance(
        &mut self,
        now: Duration,
        maxima: Maxima,
        surroundings: Surroundings,
        rules: &RecoveryRules,
    ) -> Vitals {
        while !rules.pulse.is_zero() && now >= self.next_pulse {
            self.next_pulse = self.next_pulse.saturating_add(rules.pulse);
            if self.vitals.life > Amount::default() {
                self.pulse(maxima, surroundings, rules);
            }
        }
        self.vitals
    }

    /// Schedules recovery from a direct monster kill at the current world time.
    pub fn queue_monster_kill(&mut self, now: Duration, level: u16, rules: &RecoveryRules) {
        self.queue_kill(now, KillLevel::Recorded(level), rules);
    }

    /// Schedules a summon kill whose object number supplies the level when recovery is due.
    pub fn queue_summon_kill(&mut self, now: Duration, index: u16, rules: &RecoveryRules) {
        self.queue_kill(now, KillLevel::SummonIndex(index), rules);
    }

    fn queue_kill(&mut self, now: Duration, level: KillLevel, rules: &RecoveryRules) {
        if self.vitals.life > Amount::default() && self.kills.len() < rules.kill_queue_capacity.get() {
            self.kills.push_back(KillRecovery {
                due: now.saturating_add(rules.kill_delay),
                level,
            });
        }
    }

    /// Applies each elapsed kill recovery with the current gear and maxima, returning its resulting vitals.
    pub fn recover_monster_kills(
        &mut self,
        now: Duration,
        maxima: Maxima,
        gear: EquipmentRecovery,
        rules: &RecoveryRules,
    ) -> Vec<Vitals> {
        self.recover_kills(now, (maxima, gear), rules, |_| None)
    }

    /// Applies due recoveries, looking up a summon object number only when its turn is due.
    pub fn recover_kills(
        &mut self,
        now: Duration,
        (maxima, gear): (Maxima, EquipmentRecovery),
        rules: &RecoveryRules,
        summon_level: impl Fn(u16) -> Option<u16>,
    ) -> Vec<Vitals> {
        let mut applications = Vec::new();
        let divisor = rules.kill_bonus_divisor.get();
        let mut due = Vec::new();
        self.kills.retain(|kill| {
            let elapsed = match kill.level {
                KillLevel::Recorded(_) => now > kill.due,
                KillLevel::SummonIndex(_) => now >= kill.due,
            };
            if elapsed {
                due.push(kill.level);
            }
            !elapsed
        });
        for kill in due {
            let level = match kill {
                KillLevel::Recorded(level) => Some(level),
                KillLevel::SummonIndex(index) => summon_level(index).filter(|level| *level > 0),
            };
            let Some(level) = level.and_then(|level| u8::try_from(level).ok()) else {
                continue;
            };
            add(&mut self.vitals.life, Amount::from_units(u32::from(level)), maxima.life);
            let life = maxima.life.total().ratio(gear.life_per_kill, divisor);
            add(&mut self.vitals.life, life, maxima.life);
            let mana = maxima.mana.total().ratio(gear.mana_per_kill, divisor);
            add(&mut self.vitals.mana, mana, maxima.mana);
            applications.push(self.vitals);
        }
        applications
    }

    /// Restores what the potion gives; a life potion replaces any cure still pending.
    pub fn drink(&mut self, potion: Potion, level: u16, maxima: Maxima) {
        match potion {
            Potion::Life {
                flat,
                per_level,
                percent,
            } => {
                let fixed = flat.saturating_sub(per_level.saturating_mul(u32::from(level)));
                let share = maxima.life.base.whole().ratio(percent, 100).units();
                let pending = Amount::from_units(fixed.saturating_add(share));
                self.cure = Cure {
                    pending,
                    portion: pending,
                };
            }
            Potion::Mana {
                flat,
                per_level,
                percent,
            } => {
                let fixed = flat.saturating_sub(per_level.saturating_mul(u32::from(level)));
                let total = maxima.mana.total();
                let share = total.whole().ratio(percent, 100).units();
                let restored = Amount::from_units(fixed.saturating_add(share));
                let mana = Amount(self.vitals.mana.0.saturating_add(restored.0));
                let full = mana.0 > total.0.saturating_sub(SCALE);
                self.vitals.mana = if full { total } else { mana };
            }
        }
    }

    fn pulse(&mut self, maxima: Maxima, surroundings: Surroundings, rules: &RecoveryRules) {
        if Counters::due(&mut self.counters.resources, rules.resources.every_pulses) {
            self.recover_resources(maxima, surroundings, rules.resources);
        }
        match surroundings.posture {
            Posture::Resting { option_percent } => self.rest(maxima, option_percent, rules.rest),
            Posture::Standing { equipment_percent } => {
                if equipment_percent > 0 && Counters::due(&mut self.counters.life, rules.equipment_every_pulses) {
                    let gain = maxima.life.total().ratio(equipment_percent, 100);
                    add(&mut self.vitals.life, gain, maxima.life);
                }
            }
        }
        self.deliver_cure(maxima.life, rules.potion_pulse_percent);
    }

    fn recover_resources(&mut self, maxima: Maxima, surroundings: Surroundings, rules: ResourceRules) {
        // A resource already at or above its maximum is left alone, not trimmed.
        if self.vitals.mana < maxima.mana.total() {
            let gain = maxima.mana.total().ratio(rules.mana_per_mille, 1000);
            add(&mut self.vitals.mana, gain, maxima.mana);
        }
        if self.vitals.ag < maxima.ag.total() {
            let gain = ag_gain(maxima.ag.total().units(), surroundings, rules);
            add(&mut self.vitals.ag, gain, maxima.ag);
        }
    }

    fn rest(&mut self, maxima: Maxima, option_percent: u32, rules: RestRules) {
        if !Counters::due(&mut self.counters.life, rules.every_pulses) {
            return;
        }
        let life_percent = rules.percent.saturating_add(option_percent);
        let life = maxima.life.total().ratio(life_percent, 100);
        add(&mut self.vitals.life, life, maxima.life);
        let mana = maxima.mana.total().ratio(rules.percent, 100);
        let mana = Amount(mana.0.saturating_add(maxima.mana.bonus.0));
        add(&mut self.vitals.mana, mana, maxima.mana);
    }

    fn deliver_cure(&mut self, life: Pool, pulse_percent: u32) {
        let step = self.cure.portion.ratio(pulse_percent, 100);
        let given = step.min(self.cure.pending);
        if given == Amount::default() {
            return;
        }
        self.cure.pending.0 -= given.0;
        let reached = Amount(self.vitals.life.0.saturating_add(given.0));
        let limit = life.total();
        if reached > limit {
            self.cure = Cure::default();
        }
        self.vitals.life = reached.min(limit);
    }
}

fn ag_gain(total: u32, surroundings: Surroundings, rules: ResourceRules) -> Amount {
    let base = if surroundings.safe_zone {
        rules.ag_safe_base
    } else {
        rules.ag_open_base
    };
    let share = if surroundings.knight {
        Amount::from_units(total).ratio(rules.ag_knight_percent, 100).units()
    } else {
        (total / 100).saturating_mul(rules.ag_other_percent)
    };
    Amount::from_units(base.saturating_add(share).max(1))
}

fn add(current: &mut Amount, gain: Amount, pool: Pool) {
    *current = Amount(current.0.saturating_add(gain.0)).min(pool.total());
}

/// Why a potion was not used.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum UseRefusal {
    /// Nothing is in the slot.
    #[error("the slot is empty")]
    EmptySlot,
    /// The item is not a potion of this world.
    #[error("the item cannot be used")]
    NotUsable,
    /// The character is dead.
    #[error("a dead character cannot use items")]
    Dead,
    /// The account prohibits changes to its items.
    #[error("account items are locked")]
    Locked,
    /// Another operation holds the inventory.
    #[error("the inventory is reserved by another operation")]
    Reserved,
    /// The potion would restore a resource that is already full.
    #[error("the resource restored by the potion is full")]
    Full,
}

/// Which resources a potion could restore are already at their maxima.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FullResources {
    /// Both resources can be restored.
    Neither,
    /// Life is full and mana can be restored.
    Life,
    /// Mana is full and life can be restored.
    Mana,
    /// Life and mana have both reached their maxima.
    Both,
}

impl FullResources {
    /// Compares the current resources with their total maxima.
    pub fn from_vitals(vitals: Vitals, life_max: Amount, mana_max: Amount) -> Self {
        match (vitals.life >= life_max, vitals.mana >= mana_max) {
            (false, false) => Self::Neither,
            (true, false) => Self::Life,
            (false, true) => Self::Mana,
            (true, true) => Self::Both,
        }
    }
}

/// What the character allows right now.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UseState {
    /// The character has life left.
    pub alive: bool,
    /// The account prohibits item changes.
    pub locked: bool,
    /// A trade or a pending write holds the inventory.
    pub reserved: bool,
    /// Resources already at their maxima.
    pub full: FullResources,
}

/// The item in a slot with the units it has in play, which may be ahead of its stored durability.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stack<'a> {
    /// Which item it is.
    pub definition: &'a ItemKey,
    /// Units left now.
    pub units: u8,
}

/// An accepted use; the caller spends the unit and then drinks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PotionUse {
    /// What to restore.
    pub potion: Potion,
    /// Units left in the stack; zero destroys the item.
    pub remaining: u8,
}

/// Decides whether the item in a slot can be used, without changing anything.
pub fn plan_use(stack: Option<Stack<'_>>, state: UseState, rules: &RecoveryRules) -> Result<PotionUse, UseRefusal> {
    if !state.alive {
        return Err(UseRefusal::Dead);
    }
    if state.locked {
        return Err(UseRefusal::Locked);
    }
    if state.reserved {
        return Err(UseRefusal::Reserved);
    }
    let stack = stack.ok_or(UseRefusal::EmptySlot)?;
    let potion = *rules.potions.get(stack.definition).ok_or(UseRefusal::NotUsable)?;
    let remaining = stack.units.checked_sub(1).ok_or(UseRefusal::EmptySlot)?;
    let full = match potion {
        Potion::Life { .. } => matches!(state.full, FullResources::Life | FullResources::Both),
        Potion::Mana { .. } => matches!(state.full, FullResources::Mana | FullResources::Both),
    };
    if rules.refuse_full && full {
        return Err(UseRefusal::Full);
    }
    Ok(PotionUse { potion, remaining })
}

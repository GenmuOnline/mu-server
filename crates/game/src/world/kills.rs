//! Damage to monsters, their single death and their return to the spawn they were born in.
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::time::Duration;

use thiserror::Error;

use super::experience::Ledger;
use super::monsters::{Monster, birth_cell};
use super::viewport::Subject;
use super::{Map, MapNumber, MonsterId, MonsterSighting, PlayerId, World};
use crate::monster::Moment;
use crate::{Cell, Contribution, Dice, ExactDecimal, Fact};

/// Multipliers in force when a monster dies; `new` only builds finite and non-negative ones.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KillRates {
    monster_experience_multiplier: f64,
    common_chance_multiplier: f64,
    zen_amount_multiplier: f64,
    // Money follows these, computed once when the rates are accepted.
    common_chance_decimal: ExactDecimal,
    zen_amount_decimal: ExactDecimal,
}

// `new` refuses values that are not finite, so equality is reflexive.
impl Eq for KillRates {}

impl KillRates {
    /// Accepts only finite multipliers that are not negative.
    pub fn new(experience: f64, common_chance: f64, zen_amount: f64) -> Option<Self> {
        let valid = experience.is_finite() && experience >= 0.0;
        valid.then_some(Self {
            monster_experience_multiplier: experience,
            common_chance_multiplier: common_chance,
            zen_amount_multiplier: zen_amount,
            common_chance_decimal: ExactDecimal::canonical(common_chance)?,
            zen_amount_decimal: ExactDecimal::canonical(zen_amount)?,
        })
    }

    /// Applied to the experience of each share.
    pub fn monster_experience_multiplier(self) -> f64 {
        self.monster_experience_multiplier
    }

    /// Applied to the chance of a common drop.
    pub fn common_chance_multiplier(self) -> f64 {
        self.common_chance_multiplier
    }

    /// Applied to the amount of a Zen drop.
    pub fn zen_amount_multiplier(self) -> f64 {
        self.zen_amount_multiplier
    }

    pub(crate) fn common_chance_decimal(self) -> ExactDecimal {
        self.common_chance_decimal
    }

    pub(crate) fn zen_amount_decimal(self) -> ExactDecimal {
        self.zen_amount_decimal
    }

    /// Keeps every reward at its base value.
    pub const NEUTRAL: Self = Self {
        monster_experience_multiplier: 1.0,
        common_chance_multiplier: 1.0,
        zen_amount_multiplier: 1.0,
        common_chance_decimal: ExactDecimal::ONE,
        zen_amount_decimal: ExactDecimal::ONE,
    };
}

/// One monster life, as named by a request when it was admitted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterTarget {
    pub(super) monster: MonsterId,
    pub(super) generation: u64,
}

/// What an applied hit did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StrikeOutcome {
    /// The monster is still alive.
    Survived,
    /// This blow killed it.
    Killed,
}

/// Identifies one death until restart and cannot serve as a durable receipt key.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct KillId(u64);

#[cfg(test)]
impl KillId {
    pub(crate) const EXAMPLE: Self = Self(1);
}

/// How the experience of a kill is divided.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShareMode {
    /// Each contributor earns by their own damage.
    Individual,
    /// The finisher's party divides the reward.
    Party,
}

/// One hit on a monster. A summon's hit is credited to its owner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Strike {
    /// Who hits.
    pub attacker: PlayerId,
    /// Their level now.
    pub level: u16,
    /// How a kill by this hit would be divided.
    pub mode: ShareMode,
    /// Life taken.
    pub damage: u32,
}

/// Who gave the last blow, as they were at that moment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Finisher {
    /// The player.
    pub player: PlayerId,
    /// Their level at the death.
    pub level: u16,
    /// Whether the player's summon gave the blow.
    pub summoned: bool,
    /// Zen bonus worn by a hand that gave the blow; a summon adds none.
    pub zen_bonus_percent: u32,
}

/// What delivered a blow, which decides what the finisher keeps of it.
#[derive(Clone, Copy)]
pub(super) enum BlowBy {
    Hand { zen_bonus_percent: u32 },
    Summon,
}

impl Finisher {
    /// Whoever gave this blow, by hand or through their summon.
    fn of(strike: &Strike, by: BlowBy) -> Self {
        let (summoned, zen_bonus_percent) = match by {
            BlowBy::Hand { zen_bonus_percent } => (false, zen_bonus_percent),
            BlowBy::Summon => (true, 0),
        };
        Self {
            player: strike.attacker,
            level: strike.level,
            summoned,
            zen_bonus_percent,
        }
    }
}

/// Everything fixed at the instant a monster dies.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Kill {
    /// Identity of this death.
    pub id: KillId,
    /// The monster.
    pub monster: MonsterId,
    /// Client monster type.
    pub number: u16,
    /// Level of the species in the boot catalog.
    pub monster_level: u16,
    /// Object number on the wire during the life that ended.
    pub object_index: u16,
    /// Maximum life it was born with.
    pub max_life: NonZeroU32,
    /// Map of the death.
    pub map: MapNumber,
    /// Cell of the death.
    pub cell: Cell,
    /// When it died.
    pub at: Duration,
    /// Who gave the last blow, listed among the contributions or not.
    pub finisher: Finisher,
    /// Damage of the last blow, which may exceed the life that was left.
    pub finishing_damage: u32,
    /// Individual or party division.
    pub mode: ShareMode,
    /// Largest positive damage among the contributions.
    pub top_damager: Option<PlayerId>,
    /// Attackers who still counted at the death, in list order.
    pub contributions: Vec<Contribution>,
    /// Rates in force at the death.
    pub rates: KillRates,
}

/// A hit that was not applied.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum StrikeRefusal {
    /// No monster has this identity.
    #[error("unknown monster")]
    UnknownMonster,
    /// The monster is already dead.
    #[error("the target is dead")]
    TargetDead,
    /// The monster is somebody's summon.
    #[error("a summon cannot be struck by a player")]
    Protected,
    /// The attacker is not on the monster's map.
    #[error("the attacker is not on the monster's map")]
    AttackerNotOnMap,
}

impl World {
    /// The monster with this object number on the player's map, in its present life.
    pub fn monster_at(&self, player: PlayerId, index: u16) -> Option<MonsterTarget> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        let monster = map.monsters.get(&index)?.monster;
        let generation = self.monsters.get(monster)?.life.generation();
        Some(MonsterTarget { monster, generation })
    }

    /// The living monster with this number that the player has on screen, for costs paid before a swing.
    pub fn living_monster_in_view(&self, player: PlayerId, index: u16) -> Option<MonsterTarget> {
        let target = self.monster_at(player, index)?;
        self.living(target)
            .filter(|_| self.summoner(target.monster).is_none())?;
        let map = self.maps.get(self.player_maps.get(player)?)?;
        let view = &map.players.get(player)?.view;
        view.contains(Subject::Monster(index)).then_some(target)
    }

    /// The monster, only while it is still in the life the target names.
    pub(super) fn living(&self, target: MonsterTarget) -> Option<&Monster> {
        let monster = self.monsters.get(target.monster)?;
        let same = monster.life.generation() == target.generation;
        (same && !monster.life.is_dead()).then_some(monster)
    }

    /// The rates the next death is confirmed with.
    pub fn kill_rates(&self) -> KillRates {
        self.kill_rates
    }

    /// Sets the rates copied into every death confirmed from now on.
    pub fn set_kill_rates(&mut self, rates: KillRates) {
        self.kill_rates = rates;
    }

    /// The cell the monster was last born on.
    pub fn monster_origin(&self, monster: MonsterId) -> Option<Cell> {
        Some(self.monsters.get(monster)?.routine.birthplace())
    }

    /// Takes life from a monster and confirms its death once when none is left.
    pub fn strike_monster(
        &mut self,
        aim: MonsterTarget,
        strike: Strike,
        now: Duration,
        facts: &mut Vec<Fact>,
    ) -> Result<StrikeOutcome, StrikeRefusal> {
        self.strike_by_hand(aim, (strike, 0), now, facts)
    }

    /// A player's own blow, with the Zen bonus their equipment had when it was thrown.
    pub(super) fn strike_by_hand(
        &mut self,
        aim: MonsterTarget,
        (strike, zen_bonus_percent): (Strike, u32),
        now: Duration,
        facts: &mut Vec<Fact>,
    ) -> Result<StrikeOutcome, StrikeRefusal> {
        if self.summoner(aim.monster).is_some() {
            return Err(StrikeRefusal::Protected);
        }
        self.strike_by(aim, (strike, BlowBy::Hand { zen_bonus_percent }), now, facts)
    }

    pub(super) fn strike_by(
        &mut self,
        aim: MonsterTarget,
        (strike, by): (Strike, BlowBy),
        now: Duration,
        facts: &mut Vec<Fact>,
    ) -> Result<StrikeOutcome, StrikeRefusal> {
        let target = aim.monster;
        if !self.monsters.contains_key(target) {
            return Err(StrikeRefusal::UnknownMonster);
        }
        if self.living(aim).is_none() {
            return Err(StrikeRefusal::TargetDead);
        }
        let monster = self.monsters.get_mut(target).ok_or(StrikeRefusal::UnknownMonster)?;
        let map = self.maps.get_mut(&monster.map).ok_or(StrikeRefusal::UnknownMonster)?;
        if !map.players.contains_key(strike.attacker) {
            return Err(StrikeRefusal::AttackerNotOnMap);
        }
        let sighting = *map.monsters.get(&monster.index).ok_or(StrikeRefusal::UnknownMonster)?;
        let moment = Moment {
            now,
            rules: self.lifecycle,
            monster: sighting.cell,
            whereabouts: |id| {
                map.players
                    .get(id)
                    .filter(|player| player.connected)
                    .map(|player| player.cell)
            },
        };
        // As in 1.02i, a hit that takes no life earns no place among the attackers.
        if strike.damage > 0 {
            monster
                .contributions
                .record(strike.attacker, strike.damage, monster.life.max(), &moment);
        }
        if !monster.life.hurt(strike.damage) {
            return Ok(StrikeOutcome::Survived);
        }
        monster.contributions.prune(&moment);
        monster.facing = sighting.facing;
        self.respawns
            .insert((self.lifecycle.respawn_deadline(now, monster.respawn), target));
        let id = confirm_death(&mut self.confirmed_kills, self.experience.as_mut(), now, facts);
        facts.push(Fact::MonsterKilled(Kill {
            id,
            monster: target,
            number: monster.number,
            monster_level: monster.level,
            object_index: monster.index,
            max_life: monster.life.max(),
            map: monster.map,
            cell: sighting.cell,
            at: now,
            finisher: Finisher::of(&strike, by),
            finishing_damage: strike.damage,
            mode: strike.mode,
            top_damager: monster.contributions.top(),
            contributions: monster.contributions.listed(),
            rates: self.kill_rates,
        }));
        monster.contributions.clear();
        map.kill_monster(sighting, facts);
        Ok(StrikeOutcome::Killed)
    }
}

// Without rules nothing could ever resolve the death, so it is not kept.
fn confirm_death(confirmed: &mut u64, experience: Option<&mut Ledger>, at: Duration, facts: &mut Vec<Fact>) -> KillId {
    *confirmed += 1;
    let id = KillId(*confirmed);
    if let Some(ledger) = experience {
        ledger.admit(id, at, facts);
    }
    id
}

impl World {
    /// Retries every overdue birth on the pulse. Failed placements wait another full interval.
    pub(super) fn respawn_monsters(&mut self, now: Duration, dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        if self.states.due(now).is_none() {
            return;
        }
        let Some(limits) = self.monster_limits else {
            debug_assert!(self.respawns.is_empty(), "a queued monster respawn requires limits");
            return;
        };
        let due: Vec<_> = self
            .respawns
            .iter()
            .take_while(|&&(deadline, _)| now > deadline)
            .copied()
            .collect();
        let mut births: BTreeMap<MapNumber, Vec<(u16, Cell)>> = BTreeMap::new();
        for (deadline, id) in due {
            self.respawns.remove(&(deadline, id));
            let Some(monster) = self.monsters.get_mut(id) else {
                continue;
            };
            let Some(map) = self.maps.get_mut(&monster.map) else {
                continue;
            };
            let Some(cell) = birth_cell(&monster.spawn, &map.rules.terrain, limits.birth_attempts, dice) else {
                self.respawns
                    .insert((self.lifecycle.respawn_deadline(now, monster.respawn), id));
                continue;
            };
            monster.life.restore();
            monster.hunt.reborn();
            monster.routine.reborn(cell);
            map.place_monster(MonsterSighting {
                monster: id,
                index: monster.index,
                number: monster.number,
                cell,
                target: cell,
                facing: monster.facing,
                newborn: false,
            });
            births.entry(monster.map).or_default().push((monster.index, cell));
        }
        // Views fill only once every birth is in place, so a screen short of room takes the lowest numbers.
        for (number, born) in births {
            if let Some(map) = self.maps.get_mut(&number) {
                map.announce_births(&born, facts);
            }
        }
    }
}

impl Map {
    /// Shows the births of one pulse, marked as new in these appearances and nowhere else.
    pub(super) fn announce_births(&mut self, born: &[(u16, Cell)], facts: &mut Vec<Fact>) {
        let first = facts.len();
        self.refresh_around(born.iter().map(|&(_, cell)| cell).collect(), facts);
        let born: BTreeSet<u16> = born.iter().map(|&(index, _)| index).collect();
        let appearances = facts.iter_mut().skip(first).filter_map(|fact| match fact {
            Fact::MonstersAppeared { monsters, .. } => Some(monsters),
            _ => None,
        });
        for monster in appearances.flatten() {
            monster.newborn = born.contains(&monster.index);
        }
    }

    /// Takes a monster off the map without a death.
    pub(super) fn withdraw(&mut self, key: u16, facts: &mut Vec<Fact>) {
        // Its watchers are found from its cell, which a number off the map does not have.
        if !self.monsters.contains_key(&key) {
            return;
        }
        let viewers = self.monster_watchers(key);
        if let Some(gone) = self.monsters.remove(&key) {
            self.walking.remove(&key);
            self.enforcement.quarries.remove(&key);
            self.monster_grid.remove(gone.cell, key);
        }
        for to in viewers {
            self.refresh_view(to, None, facts);
        }
    }

    /// Reports the death without a removal, which would cut the animation short on screen.
    pub(super) fn kill_monster(&mut self, dead: MonsterSighting, facts: &mut Vec<Fact>) {
        let viewers = self.monster_watchers(dead.index);
        self.walking.remove(&dead.index);
        self.enforcement.quarries.remove(&dead.index);
        self.monsters.remove(&dead.index);
        self.monster_grid.remove(dead.cell, dead.index);
        for &to in &viewers {
            facts.push(Fact::MonsterDied { to, key: dead.index });
            self.release_slot(to, Subject::Monster(dead.index));
        }
        for to in viewers {
            self.refresh_view(to, None, facts);
        }
    }
}

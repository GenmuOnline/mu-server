//! The monster an elf brings: its arrival, its leaving and the blows it gives and takes.

use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::time::Duration;

use slotmap::SlotMap;
use thiserror::Error;

use super::cast::Turn;
use super::kills::BlowBy;
use super::monsters::{Birth, LAST_OBJECT, Monster};
use super::wandering::Wandering;
use super::{CastRefusal, Caster, MapNumber, MonsterId, MonsterTarget, PlayerId, ShareMode, Strike, SwingPace, World};
use crate::engagement;
use crate::engagement::Quarry;
use crate::monster::SUMMON;
use crate::recovery::Amount;
use crate::skills::{SkillAction, SkillKey, SkillKind};
use crate::{
    AttackRefusal, Cell, Dice, Fact, Hit, MonsterKind, Spawn, SpawnFacing, Victim, provokes, resolve_monster_hit,
};
use crate::{Combatants, PlayerCombatTarget, PlayerDefense, Target};

// Icarus admits no summon in 1.02i.
const FORBIDDEN_MAP: MapNumber = MapNumber(10);
// The facing 1.02i gives a summon at birth.
const FACING: u8 = 2;

/// One request to summon, or to dismiss the summon already there.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonOrder<'a> {
    /// Casting player.
    pub player: PlayerId,
    /// Skill the player asked for.
    pub skill: &'a SkillKey,
    /// Instant the skill is resolved.
    pub now: Duration,
}

/// What an accepted request did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SummonOutcome {
    /// A monster arrived and the skill was paid.
    Arrived {
        /// The new monster.
        summon: MonsterId,
        /// Mana left.
        mana: Amount,
        /// AG left.
        ag: Amount,
    },
    /// The summon already there left, at no cost.
    Dismissed,
}

/// Why a request to summon had no effect.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum SummonRefusal {
    /// What would also refuse any other skill.
    #[error(transparent)]
    Cast(#[from] CastRefusal),
    /// The player is dead, absent or without a connection.
    #[error("the player cannot command a summon")]
    CannotCommand,
    /// The skill brings no monster.
    #[error("the skill summons nothing")]
    NotASummon,
    /// The map admits no summon.
    #[error("nothing can be summoned on this map")]
    ForbiddenMap,
    /// The world was not given the monster the skill names.
    #[error("the monster to summon is not defined")]
    UnknownMonster,
    /// Every object number is taken.
    #[error("no object number is free for a summon")]
    NoFreeNumber,
}

/// A blow a summon was ordered to give, with what its owner is at this instant.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonBlow {
    /// The striking summon.
    pub summon: MonsterId,
    /// The struck monster.
    pub target: MonsterTarget,
    /// The owner's level now.
    pub level: u16,
    /// How a kill by this blow would be divided.
    pub mode: ShareMode,
    /// Instant the blow lands.
    pub now: Duration,
}

/// Which monsters can be summoned, who has one out and which object number comes next.
#[derive(Default)]
pub(super) struct Summoning {
    kinds: BTreeMap<String, Arc<MonsterKind>>,
    pub(super) by_owner: BTreeMap<PlayerId, MonsterId>,
    levels: BTreeMap<u16, u16>,
    first: u16,
    next: u16,
}

impl Summoning {
    /// Summons take the object numbers that NPCs and map monsters leave free.
    pub(super) fn new(kinds: &[MonsterKind], taken: usize) -> Self {
        let first = u16::try_from(taken.saturating_add(1)).unwrap_or(u16::MAX);
        Self {
            kinds: kinds
                .iter()
                .map(|kind| (kind.key.clone(), Arc::new(kind.clone())))
                .collect(),
            by_owner: BTreeMap::new(),
            levels: BTreeMap::new(),
            first,
            next: first,
        }
    }

    /// Numbers rotate, so one just freed is not handed straight to the next summon.
    fn free_number(&self, monsters: &SlotMap<MonsterId, Monster>) -> Option<u16> {
        let held: BTreeSet<u16> = self
            .by_owner
            .values()
            .filter_map(|&id| monsters.get(id))
            .map(|monster| monster.index)
            .collect();
        (self.next..=LAST_OBJECT)
            .chain(self.first..self.next.min(LAST_OBJECT))
            .find(|number| !held.contains(number))
    }

    fn take(&mut self, number: u16) {
        self.next = if number >= LAST_OBJECT {
            self.first
        } else {
            number.saturating_add(1)
        };
    }
}

/// Everything settled about a summon before it is placed.
struct Arrival {
    owner: PlayerId,
    map: MapNumber,
    cell: Cell,
    index: u16,
    kind: Arc<MonsterKind>,
}

impl World {
    /// Brings the skill's monster beside the player, or dismisses the one already out without charging.
    pub fn summon(
        &mut self,
        order: SummonOrder<'_>,
        caster: &Caster<'_>,
        pace: &mut dyn SwingPace,
        facts: &mut Vec<Fact>,
    ) -> Result<SummonOutcome, SummonRefusal> {
        let (skill, monster) = self.summon_skill(order, caster)?;
        let arrival = self.prepare_summon(order.player, monster)?;
        let (_, map) = self.map_of_player(order.player).map_err(CastRefusal::from)?;
        let turn = Turn {
            player: order.player,
            now: order.now,
            pace,
        };
        let paid = map.charge(turn, skill, caster)?.paid;
        let Some(arrival) = arrival else {
            self.dismiss(order.player, facts);
            return Ok(SummonOutcome::Dismissed);
        };
        let summon = self.arrive(arrival, facts);
        Ok(SummonOutcome::Arrived {
            summon,
            mana: paid.mana,
            ag: paid.ag,
        })
    }

    fn prepare_summon(&self, owner: PlayerId, monster: &str) -> Result<Option<Arrival>, SummonRefusal> {
        let (map, at) = self
            .where_is(owner)
            .ok_or(CastRefusal::Attack(AttackRefusal::AttackerDead))?;
        if map == FORBIDDEN_MAP {
            return Err(SummonRefusal::ForbiddenMap);
        }
        if self.summon_of(owner).is_some() {
            return Ok(None);
        }
        let kind = self.summoning.kinds.get(monster).ok_or(SummonRefusal::UnknownMonster)?;
        let rules = self.wandering.as_ref().map(Wandering::summon);
        Ok(Some(Arrival {
            owner,
            map,
            cell: Cell {
                x: at.x.saturating_sub(1),
                y: at.y.saturating_add(1),
            },
            index: self
                .summoning
                .free_number(&self.monsters)
                .ok_or(SummonRefusal::NoFreeNumber)?,
            kind: Arc::new(MonsterKind {
                attribute: SUMMON,
                move_range: rules.map_or(kind.move_range, |rules| rules.roam_cells.get()),
                move_interval: rules.map_or(kind.move_interval, |rules| rules.step),
                ..MonsterKind::clone(kind)
            }),
        }))
    }

    fn summon_skill<'a>(
        &mut self,
        order: SummonOrder<'_>,
        caster: &Caster<'a>,
    ) -> Result<(&'a SkillKind, &'a str), SummonRefusal> {
        if !caster.attacker.alive {
            return Err(CastRefusal::Attack(AttackRefusal::AttackerDead).into());
        }
        if !self.commands(order.player) {
            return Err(SummonRefusal::CannotCommand);
        }
        let skill = caster.held(order.skill)?;
        let SkillAction::Summon { monster } = &skill.action else {
            return Err(SummonRefusal::NotASummon);
        };
        let (_, map) = self.map_of_player(order.player).map_err(CastRefusal::from)?;
        map.class_for(order.player, skill)?;
        Ok((skill, monster))
    }

    fn arrive(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> MonsterId {
        let Arrival {
            owner,
            map,
            cell,
            index,
            kind,
        } = arrival;
        let spawn = Arc::new(Spawn {
            id: None,
            monster: kind.key.clone(),
            map,
            start: cell,
            end: cell,
            distance: 0,
            facing: SpawnFacing::from(FACING),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        });
        let birth = Birth {
            spawn: &spawn,
            kind: &kind,
            ordinal: 1,
            index,
            facing: FACING,
        };
        let summon = self.install(birth, cell);
        self.summoning.take(index);
        self.summoning.levels.insert(index, kind.level);
        self.summoning.by_owner.insert(owner, summon);
        if let Some(map) = self.maps.get_mut(&map) {
            map.summons.insert(index, owner);
            map.announce_births(&[(index, cell)], facts);
        }
        facts.push(Fact::SummonLife {
            to: owner,
            percent: 100,
        });
        summon
    }

    /// The summon the player has out.
    pub fn summon_of(&self, player: PlayerId) -> Option<MonsterId> {
        self.summoning.by_owner.get(&player).copied()
    }

    /// The player a monster belongs to, if it is a summon.
    pub fn summoner(&self, monster: MonsterId) -> Option<PlayerId> {
        let monster = self.monsters.get(monster)?;
        self.maps.get(&monster.map)?.summons.get(&monster.index).copied()
    }

    /// The object number of the monster life the target names, while it lives.
    pub fn monster_index(&self, target: MonsterTarget) -> Option<u16> {
        self.living(target).map(|monster| monster.index)
    }

    /// Last installed level of this summon number, even after the creature leaves.
    pub fn summon_level_at(&self, index: u16) -> Option<u16> {
        self.summoning.levels.get(&index).copied()
    }

    fn target_of(&self, monster: MonsterId) -> Option<MonsterTarget> {
        let generation = self.monsters.get(monster)?.life.generation();
        Some(MonsterTarget { monster, generation })
    }

    /// Takes the player's summon out of the world, and says whether there was one.
    pub fn dismiss(&mut self, owner: PlayerId, facts: &mut Vec<Fact>) -> bool {
        let Some(summon) = self.summoning.by_owner.remove(&owner) else {
            return false;
        };
        if let Some(monster) = self.monsters.remove(summon)
            && let Some(map) = self.maps.get_mut(&monster.map)
        {
            map.summons.remove(&monster.index);
            map.withdraw(monster.index, facts);
        }
        if self.player_maps.contains_key(owner) {
            facts.push(Fact::SummonLife { to: owner, percent: 0 });
        }
        true
    }

    /// Takes the summon to the map its owner is now on; only Icarus turns it away, as in 1.02i.
    pub(super) fn follow_owner(&mut self, owner: PlayerId, facts: &mut Vec<Fact>) {
        let Some(&summon) = self.summoning.by_owner.get(&owner) else {
            return;
        };
        let Some((destination, at)) = self.where_is(owner) else {
            return;
        };
        if destination == FORBIDDEN_MAP {
            self.dismiss(owner, facts);
            return;
        }
        let Some(monster) = self
            .monsters
            .get_mut(summon)
            .filter(|monster| monster.map != destination)
        else {
            return;
        };
        monster.hunt.forget();
        monster.routine.path.clear();
        let index = monster.index;
        let origin = std::mem::replace(&mut monster.map, destination);
        let Some(map) = self.maps.get_mut(&origin) else {
            return;
        };
        map.summons.remove(&index);
        let sighting = map.monsters.get(&index).copied();
        map.withdraw(index, facts);
        if let (Some(sighting), Some(map)) = (sighting, self.maps.get_mut(&destination)) {
            map.summons.insert(index, owner);
            map.put_beside(sighting, at, facts);
        }
    }

    /// Retires the summons of the dead and of those without a connection.
    pub(super) fn retire_orphans(&mut self, facts: &mut Vec<Fact>) {
        let orphans: Vec<PlayerId> = self
            .summoning
            .by_owner
            .keys()
            .copied()
            .filter(|&owner| !self.commands(owner))
            .collect();
        for owner in orphans {
            self.dismiss(owner, facts);
        }
    }

    /// Only a living, connected player keeps a summon.
    fn commands(&self, owner: PlayerId) -> bool {
        let map = self.player_maps.get(owner).and_then(|number| self.maps.get(number));
        let player = map.and_then(|map| map.players.get(owner));
        player.is_some_and(|player| !player.fallen && player.connected)
    }

    /// Releases ineligible opponents and rejects their due reactions before the decision pulse.
    pub fn release_unavailable_summon_targets(&mut self, now: Duration, combatants: &dyn Combatants) {
        for (&owner, &summon) in &self.summoning.by_owner {
            let owner_level = self
                .progress(owner)
                .map(|progress| progress.level)
                .or_else(|| combatants.defense(owner).map(|defense| defense.level));
            let minimum = self
                .versus
                .map(|rules| rules.minimum_level.get())
                .filter(|&minimum| owner_level.is_some_and(|level| level >= minimum));
            let eligible = |target| {
                minimum
                    .and_then(|minimum| combatants.defense(target).map(|defense| (defense.level, minimum)))
                    .is_some_and(|(level, minimum)| level >= minimum)
                    && !combatants.same_party(owner, target)
            };
            if let Some(monster) = self.monsters.get_mut(summon) {
                monster.hunt.drop_unavailable_opponents(now, eligible);
            }
        }
    }

    /// Sends the owner's summon after the owner's target, unless it is busy with its own.
    pub(super) fn point_summon(&mut self, owner: PlayerId, target: Target) {
        let summon = self.summoning.by_owner.get(&owner);
        if let Some(monster) = summon.and_then(|&id| self.monsters.get_mut(id)) {
            let quarry = match target {
                Target::Monster(target) => Quarry::Monster(target.monster),
                Target::Player(target) => Quarry::Opponent(target),
                Target::Summon(_) => return,
            };
            monster.hunt.take(quarry);
        }
    }

    /// Resolves what monsters ordered against each other during one decision pulse.
    pub(super) fn settle_clashes(
        &mut self,
        clashes: Vec<(MonsterId, MonsterId)>,
        now: Duration,
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) {
        for (striker, victim) in clashes {
            if self.summoner(striker).is_none() {
                self.maul((striker, victim), now, dice, facts);
            } else if let Some(target) = self.target_of(victim) {
                // The owner's level and party are the caller's to say, as the blow lands.
                facts.push(Fact::SummonStrike {
                    summon: striker,
                    target,
                });
            }
        }
    }

    /// A monster of the map hits a summon; the world holds everything both sides need.
    fn maul(
        &mut self,
        (striker, victim): (MonsterId, MonsterId),
        now: Duration,
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) {
        let Some((hit, amount)) = self.resolve_clash(striker, victim, dice) else {
            return;
        };
        let (Some(owner), Some(summon)) = (self.summoner(victim), self.monsters.get_mut(victim)) else {
            return;
        };
        if summon.life.hurt(amount) {
            self.bury_summon(owner, victim, facts);
            facts.push(Fact::SummonLife { to: owner, percent: 0 });
            return;
        }
        let percent = percent(summon.life.left(), summon.life.max());
        facts.push(Fact::SummonLife { to: owner, percent });
        let provoked = provokes(hit, self.engagement, dice);
        self.queue_reaction((victim, Quarry::Monster(striker)), provoked, now);
    }

    /// The damage of a blow between two living monsters of one map; a miss is nothing.
    fn resolve_clash(&self, striker: MonsterId, victim: MonsterId, dice: &mut dyn Dice) -> Option<(Hit, u32)> {
        let striker = self.monsters.get(striker).filter(|monster| !monster.life.is_dead())?;
        let victim = self.monsters.get(victim).filter(|monster| !monster.life.is_dead())?;
        if striker.map != victim.map {
            return None;
        }
        let defense = Victim {
            evasion: victim.defender.evasion,
            defense: victim.defender.defense,
            reduction: 0,
        };
        let hit = resolve_monster_hit(striker.hunt.kind(), defense, self.hits, dice)?;
        match hit {
            Hit::Damaged { amount, .. } => Some((hit, amount)),
            Hit::Missed => None,
        }
    }

    /// A dead summon leaves no experience and no drop, and never comes back.
    pub(super) fn bury_summon(&mut self, owner: PlayerId, summon: MonsterId, facts: &mut Vec<Fact>) {
        self.summoning.by_owner.remove(&owner);
        if let Some(monster) = self.monsters.remove(summon)
            && let Some(map) = self.maps.get_mut(&monster.map)
        {
            map.summons.remove(&monster.index);
            if let Some(&sighting) = map.monsters.get(&monster.index) {
                map.kill_monster(sighting, facts);
            }
        }
    }

    /// Rolls a summon blow against an eligible player and returns the owner's credit.
    pub fn summon_player_strike(
        &mut self,
        (summon, target): (MonsterId, PlayerCombatTarget),
        eligibility: (u16, &dyn Combatants),
        dice: &mut dyn Dice,
    ) -> Option<(PlayerId, u16, Hit)> {
        let Some((owner, index, defense)) = self.summon_player_aim(summon, target, eligibility) else {
            if let Some(monster) = self.monsters.get_mut(summon) {
                monster.hunt.drop_opponent(target);
            }
            return None;
        };
        let kind = self.monsters.get(summon)?.hunt.kind();
        let victim = Victim {
            evasion: defense.defender.evasion,
            defense: defense.defender.defense,
            reduction: defense.reduction,
        };
        let mut hit = resolve_monster_hit(kind, victim, self.hits, dice)?;
        if let (Hit::Damaged { amount, .. }, Some(buffs)) = (&mut hit, self.buffs(target.player)) {
            *amount = buffs.guard(*amount);
        }
        Some((owner, index, hit))
    }

    fn summon_player_aim(
        &self,
        summon: MonsterId,
        target: PlayerCombatTarget,
        (level, combatants): (u16, &dyn Combatants),
    ) -> Option<(PlayerId, u16, PlayerDefense)> {
        let owner = self.summoner(summon).filter(|&owner| self.commands(owner))?;
        let (at, index, cell) = self.visible_opponent(owner, target).ok()?;
        let monster = self.monsters.get(summon).filter(|monster| !monster.life.is_dead())?;
        if monster.map != at {
            return None;
        }
        let map = self.maps.get(&at)?;
        let from = map.monsters.get(&monster.index)?.cell;
        if map.rules.terrain.is_safe(from)
            || engagement::distance(from, cell) > u32::from(engagement::reach(monster.hunt.kind()))
        {
            return None;
        }
        let defense = self.opponent_defense((owner, level), target, combatants).ok()?;
        Some((owner, index, defense))
    }

    /// Lands an ordered summon blow; its damage, experience and drop are the owner's.
    pub fn summon_strike(&mut self, blow: SummonBlow, dice: &mut dyn Dice, facts: &mut Vec<Fact>) -> Option<Hit> {
        let owner = self.summoner(blow.summon).filter(|&owner| self.commands(owner))?;
        self.living(blow.target)?;
        let victim = blow.target.monster;
        if self.summoner(victim).is_some() || self.shelters_either(blow.summon, victim) {
            return None;
        }
        let (hit, amount) = self.resolve_clash(blow.summon, victim, dice)?;
        if amount > 0 {
            let strike = Strike {
                attacker: owner,
                level: blow.level,
                mode: blow.mode,
                damage: amount,
            };
            self.strike_by(blow.target, (strike, BlowBy::Summon), blow.now, facts)
                .ok()?;
        }
        if self.living(blow.target).is_some() {
            let provoked = provokes(hit, self.engagement, dice);
            self.queue_reaction((victim, Quarry::Monster(blow.summon)), provoked, blow.now);
        }
        Some(hit)
    }

    /// Whether either monster stands on safe ground.
    fn shelters_either(&self, first: MonsterId, second: MonsterId) -> bool {
        [first, second].into_iter().any(|id| {
            let map = self.monsters.get(id).and_then(|monster| {
                let map = self.maps.get(&monster.map)?;
                Some((map, map.monsters.get(&monster.index)?.cell))
            });
            map.is_some_and(|(map, cell)| map.rules.terrain.is_safe(cell))
        })
    }
}

pub(super) fn percent(left: u32, max: NonZeroU32) -> u8 {
    let percent = u64::from(left).saturating_mul(100) / u64::from(max.get());
    u8::try_from(percent).unwrap_or(100)
}

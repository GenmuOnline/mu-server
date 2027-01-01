//! Monsters going after their quarry: their turns, their answer to a hit and the blows they order.

use std::num::NonZeroU8;
use std::sync::Arc;
use std::time::Duration;

use super::combat::UNTARGETABLE;
use super::monsters::Monster;
use super::viewport::Subject;
use super::wandering::{Routine, Turn};
use super::{Map, MonsterId, MonsterSighting, MonsterTarget, PlayerId, Strike, StrikeOutcome, World};
use crate::engagement::{
    Action, Blow, Candidate, EngagementRules, Hunter, Mind, Quarry, Standing, Surroundings, Tempo, Turn as Decision,
    distance, heel,
};
use crate::monster::behavior::{Draw, Idle, wander};
use crate::path::SafeGround;
use crate::{
    Buffs, Cell, Direction, Emotion, Fact, Hit, MonsterKind, MonsterRules, PlayerCombatTarget, path,
    resolve_monster_hit,
};

/// What a player opposes to a monster's blow, read at the instant it lands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Victim {
    /// Block success rate.
    pub evasion: u32,
    /// Physical defense.
    pub defense: u32,
    /// Percentage removed after defense and before the damage floor.
    pub reduction: u32,
}

/// Damage to return to the same life that delivered a monster's blow.
pub(super) struct Reflection {
    target: MonsterTarget,
    strike: Strike,
}

/// What a monster carries to fight with.
pub(super) struct Hunt {
    kind: Arc<MonsterKind>,
    mind: Mind,
    unanswered: Vec<Unanswered>,
    reflections: usize,
    refuge: Refuge,
}

/// What a hit leaves for the monster to handle later.
#[derive(Clone, Copy)]
pub(super) enum Message {
    Reaction { attacker: Quarry, summoned: bool },
    Interruption,
}

/// A message the monster has not handled yet.
#[derive(Clone, Copy)]
struct Unanswered {
    message: Message,
    due: Duration,
}

/// Who the monster was after in the open, and who has since fled it to safe ground.
#[derive(Default)]
struct Refuge {
    exposed: Option<PlayerId>,
    sheltered: Vec<PlayerId>,
}

impl Refuge {
    fn shelters(&self, quarry: Quarry) -> bool {
        matches!(quarry, Quarry::Player(player) if self.sheltered.contains(&player))
    }

    /// Notes where the quarry stands and says whether it has just fled to safety.
    fn fled(&mut self, quarry: PlayerId, safe: bool) -> bool {
        if !safe {
            self.exposed = Some(quarry);
            return false;
        }
        let fled = self.exposed.take() == Some(quarry);
        if fled {
            self.sheltered.push(quarry);
        }
        fled
    }
}

impl Hunt {
    pub(super) fn take(&mut self, quarry: Quarry) {
        self.mind.take(quarry);
    }

    pub(super) fn drop_opponent(&mut self, target: PlayerCombatTarget) {
        if self.mind.target() == Some(Quarry::Opponent(target)) {
            self.mind.lose_target();
        }
    }

    pub(super) fn drop_unavailable_opponents(&mut self, now: Duration, eligible: impl Fn(PlayerId) -> bool) {
        if let Some(Quarry::Opponent(target)) = self.mind.target()
            && !eligible(target.player)
        {
            self.mind.lose_target();
        }
        self.unanswered.retain(|pending| {
            let Message::Reaction {
                attacker: Quarry::Opponent(target),
                ..
            } = pending.message
            else {
                return true;
            };
            now <= pending.due || eligible(target.player)
        });
    }

    pub(super) fn kind(&self) -> &MonsterKind {
        &self.kind
    }

    pub(super) fn new(kind: Arc<MonsterKind>, rules: EngagementRules) -> Self {
        Self {
            kind,
            mind: Mind::with_rules(rules),
            unanswered: Vec::new(),
            reflections: 0,
            refuge: Refuge::default(),
        }
    }

    /// Clears the pursuit while keeping the reflection slots of the current life.
    pub(super) fn forget(&mut self) {
        self.mind = Mind::with_rules(self.mind.rules);
        self.unanswered.clear();
        self.refuge = Refuge::default();
    }

    /// The new life starts with an empty reflection budget.
    pub(super) fn reborn(&mut self) {
        self.forget();
        self.reflections = 0;
    }

    /// Holds a message until its delay has passed; a full queue loses the new one.
    pub(super) fn queue(&mut self, message: Message, due: Duration, capacity: NonZeroU8) {
        if self.unanswered.len() < usize::from(capacity.get()) {
            self.unanswered.push(Unanswered { message, due });
        }
    }
}

impl World {
    /// Marks a player as dead or standing again; monsters drop the dead on their next turn.
    pub fn set_fallen(&mut self, player: PlayerId, fallen: bool) {
        if let Some(player) = self.player_mut(player) {
            player.fallen = fallen;
            if fallen {
                player.life = player.life.wrapping_add(1);
                player.area = None;
                player.held = None;
                player.held_swing = None;
                player.buffs = Buffs::default();
                player.departures = player.departures.wrapping_add(1);
            }
        }
    }

    /// Sets the staff mark and releases hunters when the rules protect the new game master.
    pub fn set_game_master(&mut self, player: PlayerId, game_master: bool) {
        let Some(record) = self.player_mut(player) else {
            return;
        };
        let promoted = game_master && !record.game_master;
        record.game_master = game_master;
        if promoted
            && !self
                .wandering
                .as_ref()
                .is_some_and(super::wandering::Wandering::hunts_game_masters)
        {
            self.release_hunters(player);
        }
    }

    pub(super) fn release_hunters(&mut self, player: PlayerId) {
        let hunters = self.monsters.values_mut().map(|monster| &mut monster.hunt.mind);
        for mind in hunters.filter(|mind| mind.target() == Some(Quarry::Player(player))) {
            mind.lose_target();
        }
    }

    pub(super) fn player_mut(&mut self, id: PlayerId) -> Option<&mut super::Player> {
        let map = self.maps.get_mut(self.player_maps.get(id)?)?;
        map.players.get_mut(id)
    }

    /// Minimum damage used to wear the armor struck by this monster.
    pub fn monster_min_damage(&self, monster: MonsterId) -> Option<u32> {
        Some(self.monsters.get(monster)?.hunt.kind.min_damage)
    }

    /// Resolves an ordered blow for a live target. The caller applies the resulting damage once.
    pub fn monster_strike(
        &mut self,
        (monster, player): (MonsterId, PlayerId),
        victim: Victim,
        dice: &mut dyn crate::Dice,
        facts: &mut Vec<Fact>,
    ) -> Option<Hit> {
        self.summoner(monster).is_none().then_some(())?;
        let monster = self.monsters.get(monster).filter(|monster| !monster.life.is_dead())?;
        let map = self.maps.get(&monster.map)?;
        map.players
            .get(player)
            .filter(|player| !player.fallen && !player.is_hidden())?;
        if let Some(guard) = map.guard(monster.index, &monster.hunt.kind)
            && !map.guard_accepts(monster.index, guard, Quarry::Player(player))
        {
            return None;
        }
        let hit = resolve_monster_hit(&monster.hunt.kind, victim, self.hits, dice)?;
        facts.push(Fact::PlayerDamaged { to: player, hit });
        Some(hit)
    }

    /// Schedules fixed damage back to the monster that just dealt a blow, in its own queue.
    pub fn queue_monster_reflection(&mut self, monster: MonsterId, strike: Strike, now: Duration) {
        let Some((record, rules)) = self.monsters.get_mut(monster).zip(self.wandering.as_ref()) else {
            return;
        };
        let Some(limits) = self.monster_limits else {
            return;
        };
        if record.hunt.reflections >= usize::from(limits.pending_messages.get()) {
            return;
        }
        record.hunt.reflections += 1;
        let target = MonsterTarget {
            monster,
            generation: record.life.generation(),
        };
        let due = now.saturating_add(rules.reflect_delay());
        self.reflections
            .entry(due)
            .or_default()
            .push(Reflection { target, strike });
    }

    pub(super) fn settle_monster_reflections(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        while self.reflections.first_key_value().is_some_and(|(&due, _)| due < now) {
            let Some((_, reflections)) = self.reflections.pop_first() else {
                break;
            };
            for reflection in reflections {
                self.apply_monster_reflection(reflection, now, facts);
            }
        }
    }

    fn apply_monster_reflection(&mut self, reflection: Reflection, now: Duration, facts: &mut Vec<Fact>) {
        let Reflection { target, strike } = reflection;
        let Some(monster) = self.monsters.get_mut(target.monster) else {
            return;
        };
        if monster.life.generation() != target.generation {
            return;
        }
        monster.hunt.reflections -= 1;
        let index = monster.index;
        if !matches!(
            self.strike_monster(target, strike, now, facts),
            Ok(StrikeOutcome::Survived)
        ) {
            return;
        }
        facts.push(Fact::AttackResult {
            to: strike.attacker,
            target: index,
            hit: Hit::Damaged {
                amount: strike.damage,
                critical: false,
                excellent: false,
                ignored_defense: false,
            },
        });
    }
}

impl Map {
    /// One decision of a monster somebody has on screen, or of a summon.
    pub(super) fn hunt(&mut self, key: u16, monster: &mut Monster, turn: &mut Turn<'_>) {
        let owner = self.summons.get(&key).copied();
        if let Some(owner) = owner.filter(|&owner| self.left_behind(key, owner, turn.rules.summon.leash_cells)) {
            self.bring_back(key, monster, owner, turn);
            return;
        }
        self.stop_ineligible_guard(key, monster, turn.facts);
        // Due interruptions still apply to guards.
        self.answer_hits(key, monster, turn);
        self.respect_safety(key, monster, turn.facts);
        if turn.now.saturating_sub(monster.routine.acted_at) < monster.routine.wait {
            return;
        }
        monster.routine.acted_at = turn.now;
        let decision = self.decision(key, monster, turn.rules);
        self.carry_out(key, monster, decision.action, turn);
        if let Some(delay) = decision.delay {
            monster.routine.wait = delay;
        }
        // The turn may have found a quarry or given a route.
        self.respect_safety(key, monster, turn.facts);
        self.track_guard_quarry(key, monster, turn.facts);
    }

    fn track_guard_quarry(&mut self, key: u16, monster: &mut Monster, facts: &mut Vec<Fact>) {
        if self.guard(key, &monster.hunt.kind).is_none() {
            return;
        }
        let quarry = monster.hunt.mind.target();
        let previous = self.enforcement.quarries.get(&key).copied();
        if previous.is_some_and(|player| quarry != Some(Quarry::Player(player))) {
            self.halt(key, monster, facts);
        }
        if let Some(Quarry::Player(player)) = quarry {
            self.enforcement.quarries.insert(key, player);
        } else {
            self.enforcement.quarries.remove(&key);
        }
    }

    pub(super) fn stop_ineligible_guard(&mut self, key: u16, monster: &mut Monster, facts: &mut Vec<Fact>) {
        let Some(guard) = self.guard(key, &monster.hunt.kind) else {
            return;
        };
        let quarry = self.enforcement.quarries.get(&key).copied().map(Quarry::Player);
        let pursuing =
            quarry == monster.hunt.mind.target() && quarry.is_some_and(|quarry| self.guard_accepts(key, guard, quarry));
        if !pursuing {
            self.enforcement.quarries.remove(&key);
            monster.hunt.mind.lose_target();
            self.halt(key, monster, facts);
        }
    }

    fn decision(&self, key: u16, monster: &mut Monster, rules: MonsterRules) -> Decision {
        let tempo = Tempo {
            chase: rules.chase,
            blocked: rules.blocked,
            flee: rules.flee,
        };
        let target = monster.hunt.mind.target();
        let mut seen = match self.summons.get(&key) {
            Some(&owner) => self.prey_of_summon(monster.hunt.kind.view_range, owner),
            None => self.seen_by(key),
        };
        // Only a summon keeps a quarry out of its view, since its elf may have pointed it there.
        let pointed = self.summons.contains_key(&key);
        if pointed && seen.iter().all(|candidate| Some(candidate.quarry) != target) {
            seen.extend(target.and_then(|quarry| self.candidate(quarry)));
        }
        seen.retain(|candidate| !monster.hunt.refuge.shelters(candidate.quarry));
        if let Some(guard) = self.guard(key, &monster.hunt.kind) {
            seen.retain(|candidate| self.guard_accepts(key, guard, candidate.quarry));
        }
        if rules.hunt_game_masters {
            for candidate in seen
                .iter_mut()
                .filter(|candidate| candidate.standing == Standing::GameMaster)
            {
                candidate.standing = Standing::Alive;
            }
        }
        let around = Surroundings {
            terrain: &self.rules.terrain,
            in_view: &seen,
        };
        let hunter = hunter(&monster.hunt.kind, &self.monsters[&key], &monster.routine);
        monster.hunt.mind.turn(&hunter, &around, &tempo)
    }

    fn left_behind(&self, key: u16, owner: PlayerId, leash: NonZeroU8) -> bool {
        let cell = self.monsters[&key].cell;
        let owner = self.players.get(owner);
        owner.is_some_and(|owner| distance(cell, owner.cell) > u32::from(leash.get()))
    }

    /// Puts a summon back beside its owner, forgetting what it was doing.
    fn bring_back(&mut self, key: u16, monster: &mut Monster, owner: PlayerId, turn: &mut Turn<'_>) {
        let Some(at) = self.players.get(owner).map(|owner| owner.cell) else {
            return;
        };
        let Some(sighting) = self.monsters.get(&key).copied() else {
            return;
        };
        monster.hunt.forget();
        monster.routine.path.clear();
        // A blow ordered at the cell it leaves does not follow it.
        turn.clashes.retain(|&(_, victim)| victim != sighting.monster);
        self.withdraw(key, turn.facts);
        self.put_beside(sighting, at, turn.facts);
    }

    /// Stands a summon one cell east of its owner, as 1.02i does without looking at the terrain.
    pub(super) fn put_beside(&mut self, mut sighting: MonsterSighting, at: Cell, facts: &mut Vec<Fact>) {
        sighting.cell = Cell {
            x: at.x.saturating_add(1),
            y: at.y,
        };
        sighting.target = sighting.cell;
        self.place_monster(sighting);
        self.refresh_around(vec![sighting.cell], facts);
    }

    /// Lets go of a quarry that fled to safe ground and keeps the pursuit out of it.
    fn respect_safety(&mut self, key: u16, monster: &mut Monster, facts: &mut Vec<Fact>) {
        monster.hunt.refuge.sheltered.retain(|&player| self.in_safety(player));
        let Some(quarry) = monster.hunt.mind.target() else {
            monster.hunt.refuge.exposed = None;
            return;
        };
        let fled = match quarry {
            Quarry::Player(player) => monster.hunt.refuge.fled(player, self.in_safety(player)),
            Quarry::Opponent(target) => !self.owner_can_pursue_opponent(key, target.player),
            Quarry::Monster(_) => false,
        };
        if fled {
            monster.hunt.mind.lose_target();
            self.halt(key, monster, facts);
        } else if self.heads_into_safety(key, &monster.routine) {
            self.halt(key, monster, facts);
        }
    }

    fn owner_can_pursue_opponent(&self, key: u16, target: PlayerId) -> bool {
        let Some(owner) = self.summons.get(&key).and_then(|&owner| self.players.get(owner)) else {
            return false;
        };
        owner.view.contains(Subject::Player(target))
            && !self.in_safety(target)
            && !self.rules.terrain.is_safe(owner.cell)
    }

    fn in_safety(&self, player: PlayerId) -> bool {
        let player = self.players.get(player);
        player.is_some_and(|player| self.rules.terrain.is_safe(player.cell))
    }

    /// A route taken while wandering may cross safe ground.
    fn heads_into_safety(&self, key: u16, routine: &Routine) -> bool {
        let mut cell = self.monsters[&key].cell;
        routine.path.iter().any(|&direction| {
            cell = cell.step(direction).unwrap_or(cell);
            self.rules.terrain.is_safe(cell)
        })
    }

    fn carry_out(&mut self, key: u16, monster: &mut Monster, action: Action, turn: &mut Turn<'_>) {
        match action {
            Action::Rest => self.idle_turn(key, monster, turn),
            Action::Hold | Action::KeepWalking => {}
            Action::Strike(victim) => self.swing_at(key, monster, victim, turn),
            Action::Chase(goal) | Action::Flee(goal) => {
                self.set_off(key, &mut monster.routine, (goal, SafeGround::Avoided), turn);
            }
            Action::Detour(emotion) => self.detour(key, monster, emotion, turn),
            Action::Halt => self.halt(key, monster, turn.facts),
        }
    }

    /// Nobody to fight: a summon follows its owner and any other monster roams.
    fn idle_turn(&mut self, key: u16, monster: &mut Monster, turn: &mut Turn<'_>) {
        if let Some(&owner) = self.summons.get(&key) {
            self.follow(key, monster, owner, turn);
        } else if self.guard(key, &monster.hunt.kind).is_some() {
            monster.routine.wait = Duration::ZERO;
        } else if self.watched.contains_key(&key) {
            // Only a connected screen makes an idle monster roam.
            self.roam(key, &mut monster.routine, turn);
        } else {
            // Unwatched, it owes no rest: it decides as soon as a screen comes back.
            monster.routine.wait = Duration::ZERO;
        }
    }

    fn follow(&mut self, key: u16, monster: &mut Monster, owner: PlayerId, turn: &mut Turn<'_>) {
        monster.routine.wait = turn.rules.summon.follow_wait;
        let Some(owner) = self.players.get(owner).map(|owner| owner.cell) else {
            return;
        };
        let hunter = hunter(&monster.hunt.kind, &self.monsters[&key], &monster.routine);
        if let Some(goal) = heel(&hunter, &self.rules.terrain, owner) {
            self.set_off(key, &mut monster.routine, (goal, SafeGround::Crossed), turn);
        }
    }

    /// Turns to the victim, shows the swing and orders the blow.
    fn swing_at(&mut self, key: u16, monster: &mut Monster, victim: Quarry, turn: &mut Turn<'_>) {
        let Some(target) = self.candidate(victim).map(|victim| victim.cell) else {
            return;
        };
        let Some(sighting) = self.monsters.get_mut(&key) else {
            return;
        };
        let facing = toward(sighting.cell, target);
        // A client may still be short of the end of the march, even one that saw it appear on the way.
        let align_at = std::mem::take(&mut monster.routine.marched).then_some(sighting.cell);
        sighting.facing = facing.number();
        let (id, number) = (sighting.monster, sighting.number);
        for to in self.monster_watchers(key) {
            turn.facts.push(Fact::MonsterAttacked {
                to,
                key,
                number,
                map: monster.map,
                facing,
                align_at,
            });
        }
        match victim {
            Quarry::Player(player) => turn.facts.push(Fact::MonsterStrike { monster: id, player }),
            Quarry::Opponent(target) => turn.facts.push(Fact::SummonPlayerStrike { summon: id, target }),
            Quarry::Monster(victim) => turn.clashes.push((id, victim)),
        }
    }

    /// The way to the quarry failed: roam instead, dropping the quarry if that finds somewhere to go.
    fn detour(&mut self, key: u16, monster: &mut Monster, emotion: Emotion, turn: &mut Turn<'_>) {
        if monster.routine.roaming.move_range == 0 || self.guard(key, &monster.hunt.kind).is_some() {
            return;
        }
        let draw = Draw {
            emotion,
            attempts: turn.rules.destination_attempts,
        };
        let at = self.monsters[&key].cell;
        match wander(&monster.routine.roaming, at, &self.rules.terrain, draw, turn.dice) {
            Idle::Head(to) => {
                monster.hunt.mind.lose_target();
                monster.routine.wait = turn.rules.rest;
                self.set_off(key, &mut monster.routine, (to, SafeGround::Avoided), turn);
            }
            Idle::NowhereToGo => monster.routine.wait = turn.rules.stuck_rest,
            Idle::Rest | Idle::Immobile => {}
        }
    }

    /// Drops the route and tells the watchers where the monster stands.
    fn halt(&mut self, key: u16, monster: &mut Monster, facts: &mut Vec<Fact>) {
        monster.routine.path.clear();
        self.stop_monster_route(key, facts);
    }

    pub(super) fn stop_monster_route(&mut self, key: u16, facts: &mut Vec<Fact>) {
        if !self.walking.remove(&key) {
            return;
        }
        let Some(sighting) = self.monsters.get_mut(&key) else {
            return;
        };
        sighting.target = sighting.cell;
        let target = sighting.cell;
        let facing = path::DIRECTIONS[usize::from(sighting.facing) % path::DIRECTIONS.len()];
        for to in self.monster_watchers(key) {
            facts.push(Fact::MonsterWalking {
                to,
                key,
                target,
                facing,
            });
        }
    }

    /// Handles every message whose delay has passed, strictly.
    fn answer_hits(&mut self, key: u16, monster: &mut Monster, turn: &mut Turn<'_>) {
        let due: Vec<_> = monster
            .hunt
            .unanswered
            .extract_if(.., |pending| turn.now > pending.due)
            .collect();
        for pending in due {
            match pending.message {
                Message::Reaction { attacker, summoned } => {
                    self.react_to(key, monster, (attacker, summoned), turn.dice)
                }
                Message::Interruption => monster.hunt.mind.interrupt(),
            }
        }
    }

    fn react_to(
        &self,
        key: u16,
        monster: &mut Monster,
        (attacker, summoned): (Quarry, bool),
        dice: &mut dyn crate::Dice,
    ) {
        if let Quarry::Opponent(target) = attacker
            && (monster.hunt.mind.target().is_some()
                || !monster.routine.path.is_empty()
                || !self.owner_can_pursue_opponent(key, target.player))
        {
            return;
        }
        let mut seen = self.seen_by(key);
        // The original only asks that the attacker be alive, listed among the viewers or not.
        if seen.iter().all(|candidate| candidate.quarry != attacker) {
            seen.extend(self.candidate(attacker));
        }
        let around = Surroundings {
            terrain: &self.rules.terrain,
            in_view: &seen,
        };
        let hunter = hunter(&monster.hunt.kind, &self.monsters[&key], &monster.routine);
        let blow = Blow {
            attacker,
            summoned,
            life: monster.life.left(),
            max_life: monster.life.max(),
        };
        monster.hunt.mind.react(&hunter, &around, &blow, dice);
    }

    /// Monsters on the screens of characters without a connection, which `watched` leaves out.
    pub(super) fn held_views(&self) -> impl Iterator<Item = u16> + '_ {
        self.players
            .values()
            .filter(|player| !player.connected && !player.is_hidden())
            .flat_map(|player| player.view.entries())
            .filter_map(|subject| match subject {
                Subject::Monster(key) => Some(key),
                _ => None,
            })
    }

    /// The monster's bounded list of viewers, in slot order, and then their summons.
    fn seen_by(&self, key: u16) -> Vec<Candidate> {
        let viewers: Vec<PlayerId> = self
            .observers
            .get(&Subject::Monster(key))
            .into_iter()
            .flatten()
            .flatten()
            .copied()
            .collect();
        let summons = self
            .summons
            .iter()
            .filter(|(_, owner)| viewers.contains(owner))
            .filter_map(|(key, _)| self.monsters.get(key))
            .map(standing_monster);
        let players = viewers.iter().filter_map(|&player| self.player_candidate(player));
        players.chain(summons).collect()
    }

    /// The monsters of the map near a summon's owner that can be attacked at all.
    fn prey_of_summon(&self, view_range: u8, owner: PlayerId) -> Vec<Candidate> {
        let Some(owner) = self.players.get(owner).map(|owner| owner.cell) else {
            return Vec::new();
        };
        let mut keys: Vec<u16> = self.monster_grid.in_view(owner, view_range).collect();
        keys.sort_unstable();
        keys.iter()
            .filter(|key| !self.summons.contains_key(key))
            .filter_map(|key| self.monsters.get(key))
            .filter(|monster| !UNTARGETABLE.contains(&monster.number))
            .map(standing_monster)
            .filter(|prey| distance(owner, prey.cell) < u32::from(view_range))
            .collect()
    }

    fn candidate(&self, quarry: Quarry) -> Option<Candidate> {
        match quarry {
            Quarry::Player(player) => self.player_candidate(player),
            Quarry::Opponent(target) => {
                let player = self.players.get(target.player)?;
                if player.life != target.life {
                    return None;
                }
                let mut candidate = self.player_candidate(target.player)?;
                candidate.quarry = quarry;
                Some(candidate)
            }
            // Dead monsters are off the map.
            Quarry::Monster(id) => {
                let found = self.monsters.values().find(|monster| monster.monster == id);
                found.map(standing_monster)
            }
        }
    }

    fn player_candidate(&self, id: PlayerId) -> Option<Candidate> {
        let player = self.players.get(id)?;
        let standing = if player.fallen {
            Standing::Dead
        } else if player.is_hidden() {
            Standing::Hidden
        } else if player.game_master {
            Standing::GameMaster
        } else {
            Standing::Alive
        };
        Some(Candidate {
            quarry: Quarry::Player(id),
            cell: player.cell,
            standing,
        })
    }
}

fn standing_monster(monster: &MonsterSighting) -> Candidate {
    Candidate {
        quarry: Quarry::Monster(monster.monster),
        cell: monster.cell,
        standing: Standing::Alive,
    }
}

fn hunter<'a>(kind: &'a MonsterKind, sighting: &MonsterSighting, routine: &Routine) -> Hunter<'a> {
    Hunter {
        kind,
        cell: sighting.cell,
        destination: sighting.target,
        walking: !routine.path.is_empty(),
        birthplace: routine.roaming.birthplace,
        spawn_distance: routine.roaming.distance,
    }
}

/// The direction that points from one cell at another, by the sign of each axis.
fn toward(from: Cell, to: Cell) -> Direction {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match (to.x.cmp(&from.x), to.y.cmp(&from.y)) {
        (Less, Less) => Direction::NorthWest,
        (Equal, Less) => Direction::North,
        (Greater, Less) => Direction::NorthEast,
        (Greater, Equal) => Direction::East,
        (Greater, Greater) => Direction::SouthEast,
        (Equal, Greater) => Direction::South,
        (Less, Greater) => Direction::SouthWest,
        (Less, Equal) => Direction::West,
        // A quarry on its own cell gets direction zero, as in 1.02i.
        (Equal, Equal) => Direction::NorthWest,
    }
}

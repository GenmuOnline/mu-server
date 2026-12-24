//! Monsters going after players: their turns, their answer to a hit and the blows they land.

use std::sync::Arc;
use std::time::Duration;

use super::monsters::Monster;
use super::viewport::Subject;
use super::wandering::{Routine, Turn};
use super::{Map, MonsterId, PlayerId, World};
use crate::engagement::{Action, Blow, Candidate, Hunter, Mind, Standing, Surroundings, Tempo};
use crate::monster::behavior::{Draw, Idle, wander};
use crate::path::SafeGround;
use crate::{Buffs, Cell, Direction, Emotion, Fact, Hit, MonsterKind, path, resolve_monster_hit};

/// Messages a monster can hold while their delay runs, as many as the original's object queue.
const PENDING_MESSAGES: usize = 10;

/// What a player opposes to a monster's blow, read at the instant it lands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Victim {
    /// Block success rate.
    pub evasion: u32,
    /// Physical defense.
    pub defense: u32,
}

/// What a monster carries to fight with.
pub(super) struct Hunt {
    kind: Arc<MonsterKind>,
    mind: Mind,
    unanswered: Vec<Unanswered>,
    refuge: Refuge,
}

/// What a hit leaves for the monster to handle later.
#[derive(Clone, Copy)]
pub(super) enum Message {
    Reaction(PlayerId),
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
    pub(super) fn new(kind: Arc<MonsterKind>) -> Self {
        Self {
            kind,
            mind: Mind::default(),
            unanswered: Vec::new(),
            refuge: Refuge::default(),
        }
    }

    /// A reborn monster remembers nothing of its earlier life.
    pub(super) fn forget(&mut self) {
        self.mind = Mind::default();
        self.unanswered.clear();
        self.refuge = Refuge::default();
    }

    /// Holds a message until its delay has passed; a full queue loses the new one.
    pub(super) fn queue(&mut self, message: Message, due: Duration) {
        if self.unanswered.len() < PENDING_MESSAGES {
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
                player.area = None;
                player.buffs = Buffs::default();
            }
        }
    }

    /// Sets whether a player is a game master, whom no monster notices; hunters let a new one go.
    pub fn set_game_master(&mut self, player: PlayerId, game_master: bool) {
        let Some(record) = self.player_mut(player) else {
            return;
        };
        let promoted = game_master && !record.game_master;
        record.game_master = game_master;
        if promoted {
            self.release_hunters(player);
        }
    }

    /// Only drops the current quarry: a hit from the game master is still answered, as in 1.02i.
    fn release_hunters(&mut self, player: PlayerId) {
        let hunters = self.monsters.values_mut().map(|monster| &mut monster.hunt.mind);
        for mind in hunters.filter(|mind| mind.target() == Some(player)) {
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
        let monster = self.monsters.get(monster).filter(|monster| !monster.life.is_dead())?;
        let map = self.maps.get(&monster.map)?;
        map.players.get(player).filter(|player| !player.fallen)?;
        let hit = resolve_monster_hit(&monster.hunt.kind, victim, dice)?;
        facts.push(Fact::PlayerDamaged { to: player, hit });
        Some(hit)
    }
}

impl Map {
    /// One decision of a monster somebody has on screen.
    pub(super) fn hunt(&mut self, key: u16, monster: &mut Monster, turn: &mut Turn<'_>) {
        // As in 1.02i, a due message is handled before the monster's wait is looked at.
        self.answer_hits(key, monster, turn);
        self.respect_safety(key, monster, turn.facts);
        if turn.now.saturating_sub(monster.routine.acted_at) < monster.routine.wait {
            return;
        }
        monster.routine.acted_at = turn.now;
        let tempo = Tempo {
            chase: turn.rules.chase,
            blocked: turn.rules.blocked,
            flee: turn.rules.flee,
        };
        let mut seen = self.seen_by(key);
        seen.retain(|candidate| !monster.hunt.refuge.sheltered.contains(&candidate.player));
        let around = Surroundings {
            terrain: &self.rules.terrain,
            in_view: &seen,
        };
        let hunter = hunter(&monster.hunt.kind, &self.monsters[&key], &monster.routine);
        let decision = monster.hunt.mind.turn(&hunter, &around, &tempo);
        self.carry_out(key, monster, decision.action, turn);
        if let Some(delay) = decision.delay {
            monster.routine.wait = delay;
        }
        // The turn may have found a quarry or given a route.
        self.respect_safety(key, monster, turn.facts);
    }

    /// Lets go of a quarry that fled to safe ground and keeps the pursuit out of it.
    fn respect_safety(&mut self, key: u16, monster: &mut Monster, facts: &mut Vec<Fact>) {
        monster.hunt.refuge.sheltered.retain(|&player| self.in_safety(player));
        let Some(quarry) = monster.hunt.mind.target() else {
            monster.hunt.refuge.exposed = None;
            return;
        };
        if monster.hunt.refuge.fled(quarry, self.in_safety(quarry)) {
            monster.hunt.mind.lose_target();
            self.halt(key, monster, facts);
        } else if self.heads_into_safety(key, &monster.routine) {
            self.halt(key, monster, facts);
        }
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
            // Only a connected screen makes an idle monster roam.
            Action::Rest if self.watched.contains_key(&key) => self.roam(key, &mut monster.routine, turn),
            // Unwatched, it owes no rest: it decides as soon as a screen comes back.
            Action::Rest => monster.routine.wait = Duration::ZERO,
            Action::Hold | Action::KeepWalking => {}
            Action::Strike(victim) => self.swing_at(key, victim, turn.facts),
            Action::Chase(goal) | Action::Flee(goal) => {
                self.set_off(key, &mut monster.routine, (goal, SafeGround::Avoided), turn);
            }
            Action::Detour(emotion) => self.detour(key, monster, emotion, turn),
            Action::Halt => self.halt(key, monster, turn.facts),
        }
    }

    /// Turns to the victim, shows the swing and orders the blow.
    fn swing_at(&mut self, key: u16, victim: PlayerId, facts: &mut Vec<Fact>) {
        let Some(target) = self.players.get(victim).map(|player| player.cell) else {
            return;
        };
        let Some(sighting) = self.monsters.get_mut(&key) else {
            return;
        };
        let facing = toward(sighting.cell, target);
        sighting.facing = facing.number();
        let id = sighting.monster;
        for to in self.monster_watchers(key) {
            facts.push(Fact::MonsterAttacked { to, key, facing });
        }
        facts.push(Fact::MonsterStrike {
            monster: id,
            player: victim,
        });
    }

    /// The way to the quarry failed: roam instead, dropping the quarry if that finds somewhere to go.
    fn detour(&mut self, key: u16, monster: &mut Monster, emotion: Emotion, turn: &mut Turn<'_>) {
        if monster.routine.roaming.move_range == 0 {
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
                Message::Reaction(attacker) => self.react_to(key, monster, attacker, turn.dice),
                Message::Interruption => monster.hunt.mind.interrupt(),
            }
        }
    }

    fn react_to(&self, key: u16, monster: &mut Monster, attacker: PlayerId, dice: &mut dyn crate::Dice) {
        let mut seen = self.seen_by(key);
        // The original only asks that the attacker be alive, listed among the viewers or not.
        if seen.iter().all(|candidate| candidate.player != attacker) {
            seen.extend(self.candidate(attacker));
        }
        let around = Surroundings {
            terrain: &self.rules.terrain,
            in_view: &seen,
        };
        let hunter = hunter(&monster.hunt.kind, &self.monsters[&key], &monster.routine);
        let blow = Blow {
            attacker,
            life: monster.life.left(),
            max_life: monster.life.max(),
        };
        monster.hunt.mind.react(&hunter, &around, &blow, dice);
    }

    /// Monsters on the screens of characters without a connection, which `watched` leaves out.
    pub(super) fn held_views(&self) -> impl Iterator<Item = u16> + '_ {
        self.players
            .values()
            .filter(|player| !player.connected)
            .flat_map(|player| player.view.entries())
            .filter_map(|subject| match subject {
                Subject::Monster(key) => Some(key),
                _ => None,
            })
    }

    /// The monster's bounded list of viewers, in slot order.
    fn seen_by(&self, key: u16) -> Vec<Candidate> {
        self.observers
            .get(&Subject::Monster(key))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|&player| self.candidate(player))
            .collect()
    }

    fn candidate(&self, id: PlayerId) -> Option<Candidate> {
        let player = self.players.get(id)?;
        let standing = if player.fallen {
            Standing::Dead
        } else if player.game_master {
            Standing::GameMaster
        } else {
            Standing::Alive
        };
        Some(Candidate {
            player: id,
            cell: player.cell,
            standing,
        })
    }
}

fn hunter<'a>(kind: &'a MonsterKind, sighting: &super::MonsterSighting, routine: &Routine) -> Hunter<'a> {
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
        (Less | Equal, Equal) => Direction::West,
    }
}

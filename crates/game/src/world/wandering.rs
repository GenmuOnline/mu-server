//! The two monster pulses: deciding where to go and walking there.

use std::collections::{BTreeSet, VecDeque};
use std::num::NonZeroU16;
use std::time::Duration;

use slotmap::SlotMap;

use super::monsters::Monster;
use super::{Map, MonsterId, World};
use crate::monster::behavior::{Idle, Roaming, idle};
use crate::path::SafeGround;
use crate::{
    Cell, Dice, Direction, Fact, MonsterKind, MonsterRules, PlayerId, Spawn, SummonRules, VisibilityUpdate, path,
};

pub(super) struct Wandering {
    decisions: Pulse,
    steps: Pulse,
    rules: MonsterRules,
}

impl Wandering {
    pub(super) fn hunts_game_masters(&self) -> bool {
        self.rules.hunt_game_masters
    }

    pub(super) fn reaction(&self) -> Duration {
        self.rules.reaction
    }

    pub(super) fn reflect_delay(&self) -> Duration {
        self.rules.reflect_delay
    }

    pub(super) fn summon(&self) -> SummonRules {
        self.rules.summon
    }

    pub(super) fn new(rules: MonsterRules) -> Self {
        Self {
            decisions: Pulse::new(rules.decision),
            steps: Pulse::new(rules.path_step),
            rules,
        }
    }
}

/// Which pulses are due, with the beat that orders the steps.
#[derive(Default)]
pub(super) struct Beats {
    pub(super) step: Option<Duration>,
    pub(super) decision: bool,
}

/// What one decision pulse works with.
pub(super) struct Turn<'a> {
    /// The moment the pulse ran, which waits and steps are measured from.
    pub(super) now: Duration,
    pub(super) rules: MonsterRules,
    rest_one_in: std::num::NonZeroU32,
    pub(super) dice: &'a mut dyn Dice,
    pub(super) facts: &'a mut Vec<Fact>,
    /// Blows ordered between monsters, settled once every monster has decided.
    pub(super) clashes: Vec<(MonsterId, MonsterId)>,
}

/// A timer on the world's clock that drops what it missed.
pub(super) struct Pulse {
    period: Duration,
    next: Duration,
}

impl Pulse {
    pub(super) fn new(period: Duration) -> Self {
        Self { period, next: period }
    }

    /// The latest beat up to `now` that has not run yet.
    pub(super) fn due(&mut self, now: Duration) -> Option<Duration> {
        let behind = now.checked_sub(self.next)?;
        let late = behind.as_nanos().checked_rem(self.period.as_nanos())?;
        let beat = now.saturating_sub(Duration::from_nanos(u64::try_from(late).ok()?));
        self.next = beat.saturating_add(self.period);
        Some(beat)
    }

    /// Whether a whole period has passed; the next one counts from `now`, not from a fixed grid.
    fn rearm(&mut self, now: Duration) -> bool {
        let due = now >= self.next;
        if due {
            self.next = now.saturating_add(self.period);
        }
        due
    }
}

/// What a monster remembers between pulses.
pub(super) struct Routine {
    pub(super) roaming: Roaming,
    move_interval: Duration,
    pub(super) acted_at: Duration,
    pub(super) wait: Duration,
    pub(super) path: VecDeque<Direction>,
    /// When the path was prepared or last walked.
    path_time: Duration,
    /// Whether it has set off on a route since its last swing.
    pub(super) marched: bool,
}

impl Routine {
    pub(super) fn new(spawn: &Spawn, kind: &MonsterKind, birthplace: Cell) -> Self {
        Self {
            roaming: Roaming {
                attribute: kind.attribute,
                birthplace,
                distance: spawn.distance,
                move_range: kind.move_range,
            },
            move_interval: kind.move_interval,
            acted_at: Duration::ZERO,
            wait: Duration::ZERO,
            path: VecDeque::new(),
            path_time: Duration::ZERO,
            marched: false,
        }
    }

    /// Starts over from a new birthplace. The clock of the last action is not renewed, as in 1.02i.
    pub(super) fn reborn(&mut self, birthplace: Cell) {
        self.roaming.birthplace = birthplace;
        self.wait = Duration::ZERO;
        self.path.clear();
        self.marched = false;
    }

    pub(super) fn birthplace(&self) -> Cell {
        self.roaming.birthplace
    }

    /// The next step, once more than its interval has passed.
    fn take_step(&mut self, now: Duration, diagonal_percent: NonZeroU16) -> Option<Direction> {
        let &next = self.path.front()?;
        let diagonal = next.number().is_multiple_of(2);
        let interval = if diagonal {
            let slowed = self
                .move_interval
                .as_millis()
                .saturating_mul(diagonal_percent.get().into())
                / 100;
            Duration::from_millis(u64::try_from(slowed).unwrap_or(u64::MAX))
        } else {
            self.move_interval
        };
        if now.saturating_sub(self.path_time) <= interval {
            return None;
        }
        self.path_time = now;
        self.path.pop_front()
    }
}

impl World {
    pub(super) fn due_pulses(&mut self, now: Duration) -> Beats {
        self.wandering.as_mut().map_or_else(Beats::default, |wandering| Beats {
            step: wandering.steps.due(now),
            decision: wandering.decisions.rearm(now),
        })
    }

    pub(super) fn decide_monsters(&mut self, now: Duration, dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        let Some(wandering) = &self.wandering else {
            return;
        };
        let mut turn = Turn {
            now,
            rules: wandering.rules,
            rest_one_in: self.engagement.rest_one_in,
            dice: &mut *dice,
            facts: &mut *facts,
            clashes: Vec::new(),
        };
        for map in self.maps.values_mut() {
            map.decide(&mut self.monsters, &mut turn);
        }
        let clashes = turn.clashes;
        self.settle_clashes(clashes, now, dice, facts);
    }

    /// Moves the monsters and the players due at the same `beat` before anyone's view is compared.
    pub(super) fn step_monsters(&mut self, (beat, now): (Duration, Duration), facts: &mut Vec<Fact>) {
        let Some(rules) = self.wandering.as_ref().map(|wandering| wandering.rules) else {
            return;
        };
        let turn = (beat, now, rules.diagonal_percent);
        for map in self.maps.values_mut() {
            map.step_monsters(&mut self.monsters, turn, facts);
        }
    }
}

impl Map {
    /// Decisions follow object number order and include players retained during reconnection grace.
    fn decide(&mut self, monsters: &mut SlotMap<MonsterId, Monster>, turn: &mut Turn<'_>) {
        let mut awake: BTreeSet<u16> = self.watched.keys().copied().collect();
        awake.extend(self.held_views());
        awake.extend(self.summons.keys());
        for key in awake {
            let Some(monster) = monsters.get_mut(self.monsters[&key].monster) else {
                continue;
            };
            self.hunt(key, monster, turn);
        }
    }

    /// What a monster with nobody to go after does: rest where it is or wander off.
    pub(super) fn roam(&mut self, key: u16, routine: &mut Routine, turn: &mut Turn<'_>) {
        let at = self.monsters[&key].cell;
        let attempts = turn.rules.destination_attempts;
        match idle(
            &routine.roaming,
            at,
            &self.rules.terrain,
            (attempts, turn.rest_one_in),
            turn.dice,
        ) {
            Idle::Rest => routine.wait = turn.rules.rest,
            Idle::Immobile => {}
            Idle::NowhereToGo => routine.wait = turn.rules.stuck_rest,
            Idle::Head(to) => {
                routine.wait = turn.rules.rest;
                self.set_off(key, routine, (to, SafeGround::Crossed), turn);
            }
        }
    }

    /// Replaces the route and tells the watchers; without a route the previous one goes on.
    pub(super) fn set_off(
        &mut self,
        key: u16,
        routine: &mut Routine,
        (to, safe): (Cell, SafeGround),
        turn: &mut Turn<'_>,
    ) {
        let at = self.monsters[&key].cell;
        let limits = path::Limits {
            nodes: turn.rules.path_nodes,
            retreats: turn.rules.path_retreats,
        };
        let Some(route) = path::route(&self.rules.terrain, at, to, limits, safe) else {
            return;
        };
        let target = route
            .steps
            .iter()
            .fold(at, |cell, &direction| cell.step(direction).unwrap_or(cell));
        routine.path = route.steps.into();
        routine.path_time = turn.now;
        routine.marched = true;
        self.walking.insert(key);
        if let Some(monster) = self.monsters.get_mut(&key) {
            monster.target = target;
            monster.facing = route.facing.number();
        }
        for to in self.monster_watchers(key) {
            turn.facts.push(Fact::MonsterWalking {
                to,
                key,
                target,
                facing: route.facing,
            });
        }
    }

    /// Every player with the monster on screen, in object number order.
    pub(super) fn monster_watchers(&self, key: u16) -> Vec<PlayerId> {
        let cell = self.monsters[&key].cell;
        let mut players: Vec<_> = self
            .grid
            .in_view(cell, self.rules.view_cells)
            .filter(|&id| self.players[id].view.contains(super::viewport::Subject::Monster(key)))
            .collect();
        self.order_players(&mut players);
        players
    }

    fn step_monsters(
        &mut self,
        monsters: &mut SlotMap<MonsterId, Monster>,
        (beat, now, diagonal_percent): (Duration, Duration, NonZeroU16),
        facts: &mut Vec<Fact>,
    ) {
        let together = self.visibility_update == VisibilityUpdate::Simultaneous;
        let moved = if together {
            self.take_steps(beat)
        } else {
            self.advance(beat, facts);
            Vec::new()
        };
        let mut affected = BTreeSet::new();
        for key in self.walking.clone() {
            let Some(monster) = monsters.get_mut(self.monsters[&key].monster) else {
                continue;
            };
            self.stop_ineligible_guard(key, monster, facts);
            let Some(direction) = monster.routine.take_step(now, diagonal_percent) else {
                continue;
            };
            if monster.routine.path.is_empty() {
                self.walking.remove(&key);
            }
            self.move_monster(key, direction, &mut affected);
            if !together {
                self.update_visibility(&[], std::mem::take(&mut affected), facts);
            }
        }
        if together {
            self.update_visibility(&moved, affected, facts);
        }
    }

    /// Moves the monster one cell and collects the players whose view it entered or left.
    fn move_monster(&mut self, key: u16, direction: Direction, affected: &mut BTreeSet<PlayerId>) {
        let Some(monster) = self.monsters.get_mut(&key) else {
            return;
        };
        let from = monster.cell;
        let Some(to) = from.step(direction) else {
            return;
        };
        monster.cell = to;
        monster.facing = direction.number();
        self.monster_grid.remove(from, key);
        self.monster_grid.insert(to, key);
        let radius = self.rules.view_cells;
        affected.extend(
            self.grid
                .near_boundary(from, radius, 1)
                .filter_map(|(player, at)| (from.within(at, radius) != to.within(at, radius)).then_some(player)),
        );
    }
}

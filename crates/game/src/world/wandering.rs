//! The two monster pulses: deciding where to go and walking there.

use std::collections::{BTreeSet, VecDeque};
use std::time::Duration;

use slotmap::SlotMap;

use super::monsters::Monster;
use super::{Map, MonsterId, World};
use crate::monster::behavior::{Idle, NOWHERE_TO_GO, REST, Roaming, idle};
use crate::{Cell, Dice, Direction, Fact, MonsterKind, MonsterRules, PlayerId, Spawn, path};

pub(super) struct Wandering {
    decisions: Pulse,
    steps: Pulse,
    path_nodes: u8,
}

impl Wandering {
    pub(super) fn new(rules: MonsterRules) -> Self {
        Self {
            decisions: Pulse::new(rules.decision),
            steps: Pulse::new(rules.path_step),
            path_nodes: rules.path_nodes,
        }
    }
}

/// A timer on the world's clock that drops the beats it missed.
struct Pulse {
    period: Duration,
    next: Duration,
}

impl Pulse {
    fn new(period: Duration) -> Self {
        Self { period, next: period }
    }

    /// The latest beat up to `now` that has not run yet.
    fn due(&mut self, now: Duration) -> Option<Duration> {
        let behind = now.checked_sub(self.next)?;
        let late = behind.as_nanos().checked_rem(self.period.as_nanos())?;
        let beat = now.saturating_sub(Duration::from_nanos(u64::try_from(late).ok()?));
        self.next = beat.saturating_add(self.period);
        Some(beat)
    }
}

/// What a monster remembers between pulses.
pub(super) struct Routine {
    roaming: Roaming,
    move_interval: Duration,
    acted_at: Duration,
    wait: Duration,
    path: VecDeque<Direction>,
    /// When the path was prepared or last walked.
    path_time: Duration,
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
        }
    }

    /// The next step, once more than its interval has passed.
    fn take_step(&mut self, now: Duration) -> Option<Direction> {
        let &next = self.path.front()?;
        let diagonal = next.number().is_multiple_of(2);
        let interval = if diagonal {
            let slowed = self.move_interval.as_millis().saturating_mul(13) / 10;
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
    pub(super) fn advance_monsters(&mut self, now: Duration, dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        let Some(wandering) = &mut self.wandering else {
            return;
        };
        let (step, decision) = (wandering.steps.due(now), wandering.decisions.due(now));
        let path_nodes = wandering.path_nodes;
        let decides_first = matches!((decision, step), (Some(decision), Some(step)) if decision < step);
        if let Some(beat) = step.filter(|_| !decides_first) {
            self.step_monsters(beat, facts);
        }
        if let Some(beat) = decision {
            for map in self.maps.values_mut() {
                map.decide(&mut self.monsters, (beat, path_nodes), dice, facts);
            }
        }
        if let Some(beat) = step.filter(|_| decides_first) {
            self.step_monsters(beat, facts);
        }
    }

    fn step_monsters(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        for map in self.maps.values_mut() {
            map.step_monsters(&mut self.monsters, now, facts);
        }
    }
}

impl Map {
    /// Only monsters on somebody's screen decide, in object number order.
    fn decide(
        &mut self,
        monsters: &mut SlotMap<MonsterId, Monster>,
        (now, path_nodes): (Duration, u8),
        dice: &mut dyn Dice,
        facts: &mut Vec<Fact>,
    ) {
        let watched: Vec<u16> = self.watched.keys().copied().collect();
        for key in watched {
            let Some(monster) = monsters.get_mut(self.monsters[&key].monster) else {
                continue;
            };
            let routine = &mut monster.routine;
            if now.saturating_sub(routine.acted_at) < routine.wait {
                continue;
            }
            routine.acted_at = now;
            let at = self.monsters[&key].cell;
            match idle(&routine.roaming, at, &self.rules.terrain, dice) {
                Idle::Rest => routine.wait = REST,
                Idle::Immobile => {}
                Idle::NowhereToGo => routine.wait = NOWHERE_TO_GO,
                Idle::Head(to) => {
                    routine.wait = REST;
                    self.set_off(key, routine, (to, path_nodes), facts);
                }
            }
        }
    }

    /// Replaces the route and tells the watchers; without a route the previous one goes on.
    fn set_off(&mut self, key: u16, routine: &mut Routine, (to, path_nodes): (Cell, u8), facts: &mut Vec<Fact>) {
        let at = self.monsters[&key].cell;
        let Some(route) = path::walk(&self.rules.terrain, at, to, path_nodes) else {
            return;
        };
        let target = route
            .steps
            .iter()
            .fold(at, |cell, &direction| cell.step(direction).unwrap_or(cell));
        routine.path = route.steps.into();
        routine.path_time = routine.acted_at;
        self.walking.insert(key);
        if let Some(monster) = self.monsters.get_mut(&key) {
            monster.target = target;
            monster.facing = route.facing.number();
        }
        for to in self.monster_watchers(key) {
            facts.push(Fact::MonsterWalking {
                to,
                key,
                target,
                facing: route.facing,
            });
        }
    }

    /// Every player with the monster on screen, in object number order.
    fn monster_watchers(&self, key: u16) -> Vec<PlayerId> {
        let cell = self.monsters[&key].cell;
        let mut players: Vec<_> = self
            .grid
            .in_view(cell, self.rules.view_cells)
            .filter(|&id| self.players[id].view.contains(super::viewport::Subject::Monster(key)))
            .collect();
        self.order_players(&mut players);
        players
    }

    fn step_monsters(&mut self, monsters: &mut SlotMap<MonsterId, Monster>, now: Duration, facts: &mut Vec<Fact>) {
        let mut affected = BTreeSet::new();
        for key in self.walking.clone() {
            let Some(monster) = monsters.get_mut(self.monsters[&key].monster) else {
                continue;
            };
            let Some(direction) = monster.routine.take_step(now) else {
                continue;
            };
            if monster.routine.path.is_empty() {
                self.walking.remove(&key);
            }
            self.move_monster(key, direction, &mut affected);
        }
        let mut affected: Vec<_> = affected.into_iter().collect();
        self.order_players(&mut affected);
        for player in affected {
            self.refresh_view(player, None, facts);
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

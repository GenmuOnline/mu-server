use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use slotmap::{SlotMap, new_key_type};
use thiserror::Error;

use crate::view::Grid;
use crate::walk::Walk;
use crate::{Cell, Direction, Fact, Path, Sighting, Terrain};

/// Identifies a map within the world.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MapNumber(pub u8);

/// Identifies a character class.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClassKey(pub String);

/// Terrain and movement settings owned by a map.
#[derive(Debug)]
pub struct MapRules {
    /// Cell attributes.
    pub terrain: Terrain,
    /// Inclusive range along each axis for seeing other players.
    pub view_cells: u8,
    /// Time between steps.
    pub step: Duration,
    /// Inclusive straight-line distance allowed for a reported starting cell.
    pub start_tolerance_cells: u8,
}

new_key_type! {
    pub(crate) struct LocalPlayerId;
}

/// Identifies a player until they leave the world.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PlayerId {
    map: MapNumber,
    local: LocalPlayerId,
}

/// The state of a player entering the world.
#[derive(Debug)]
pub struct Arrival {
    /// Name shown to other players.
    pub name: String,
    /// Character class.
    pub class: ClassKey,
    /// Destination map.
    pub map: MapNumber,
    /// Starting cell.
    pub cell: Cell,
    /// Starting facing.
    pub facing: Direction,
}

/// A player could not be placed in the world.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum EnterError {
    /// The map number has no matching map.
    #[error("unknown map {0:?}")]
    UnknownMap(MapNumber),
    /// The destination cell cannot be walked on.
    #[error("blocked arrival cell {cell:?} on map {map:?}")]
    BlockedCell {
        /// Requested map.
        map: MapNumber,
        /// Requested cell.
        cell: Cell,
    },
}

/// Players, movement and visibility for a set of maps.
pub struct World {
    maps: BTreeMap<MapNumber, Map>,
}

impl World {
    /// Creates a world with empty maps and the supplied rules.
    pub fn new(maps: BTreeMap<MapNumber, MapRules>) -> Self {
        Self {
            maps: maps
                .into_iter()
                .map(|(number, rules)| (number, Map::new(number, rules)))
                .collect(),
        }
    }

    /// Adds a player and appends mutual sightings with players in view.
    pub fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        self.maps
            .get_mut(&arrival.map)
            .ok_or(EnterError::UnknownMap(arrival.map))?
            .enter(arrival, facts)
    }

    /// Replaces a player's walk using their current state after the caller's latest advance.
    pub fn walk(&mut self, player: PlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>) {
        if let Some(map) = self.maps.get_mut(&player.map) {
            map.walk(player.local, path, now, facts);
        }
    }

    /// Applies every scheduled step due by the supplied time and appends visibility changes.
    pub fn advance(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        for map in self.maps.values_mut() {
            map.advance(now, facts);
        }
    }

    /// Removes a player and notifies players who could see them.
    pub fn leave(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(map) = self.maps.get_mut(&player.map) {
            map.leave(player.local, facts);
        }
    }

    /// Looks up a player's current position.
    pub fn where_is(&self, player: PlayerId) -> Option<(MapNumber, Cell)> {
        let map = self.maps.get(&player.map)?;
        Some((player.map, map.players.get(player.local)?.cell))
    }

    /// Reports whether a player is standing in a safe zone.
    pub fn is_in_a_safe_zone(&self, player: PlayerId) -> bool {
        let Some(map) = self.maps.get(&player.map) else {
            return false;
        };
        map.players
            .get(player.local)
            .is_some_and(|player| map.rules.terrain.is_safe(player.cell))
    }
}

struct Player {
    name: String,
    class: ClassKey,
    cell: Cell,
    facing: Direction,
    walk: Walk,
}

struct Map {
    number: MapNumber,
    rules: MapRules,
    players: SlotMap<LocalPlayerId, Player>,
    grid: Grid,
    due: BTreeSet<(Duration, LocalPlayerId)>,
}

impl Map {
    fn new(number: MapNumber, rules: MapRules) -> Self {
        Self {
            number,
            rules,
            players: SlotMap::with_key(),
            grid: Grid::default(),
            due: BTreeSet::new(),
        }
    }

    fn id(&self, local: LocalPlayerId) -> PlayerId {
        PlayerId {
            map: self.number,
            local,
        }
    }

    fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        let cell = arrival.cell;
        if !self.rules.terrain.can_walk(cell) {
            return Err(EnterError::BlockedCell { map: self.number, cell });
        }
        let local = self.players.insert(Player {
            name: arrival.name,
            class: arrival.class,
            cell,
            facing: arrival.facing,
            walk: Walk::default(),
        });
        self.grid.insert(cell, local);
        self.appear(local, self.visible(local, cell), facts);
        Ok(self.id(local))
    }

    fn leave(&mut self, local: LocalPlayerId, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.remove(local) else {
            return;
        };
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, local));
        }
        self.grid.remove(player.cell, local);
        for observer in self.visible(local, player.cell) {
            facts.push(Fact::Disappeared {
                to: self.id(observer),
                who: vec![self.id(local)],
            });
        }
    }

    fn walk(&mut self, local: LocalPlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>) {
        let id = self.id(local);
        let Some(player) = self.players.get_mut(local) else {
            return;
        };
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, local));
        }
        let cell = player.cell;
        let Some((origin, walk)) = Walk::plan(&path, cell, &self.rules, now) else {
            player.walk = Walk::default();
            facts.push(Fact::WalkRefused { player: id, at: cell });
            return;
        };
        if let Some(due) = walk.due() {
            self.due.insert((due, local));
        }
        let target = walk.target().unwrap_or(origin);
        player.walk = walk;
        player.facing = path.facing;
        self.move_player(local, cell, origin, facts);
        for to in std::iter::once(local).chain(self.visible(local, origin)) {
            facts.push(Fact::Walking {
                to: self.id(to),
                who: id,
                target,
                facing: path.facing,
            });
        }
        if self.rules.step.is_zero() {
            self.advance(now, facts);
        }
    }

    fn advance(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        while let Some(&(due, local)) = self.due.first() {
            if due > now {
                return;
            }
            self.due.remove(&(due, local));
            self.step(local, facts);
        }
    }

    fn step(&mut self, local: LocalPlayerId, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.get_mut(local) else {
            return;
        };
        let Some(step) = player.walk.take_step() else {
            return;
        };
        let from = player.cell;
        player.facing = step.facing;
        if let Some(due) = player.walk.due() {
            self.due.insert((due, local));
        }
        self.move_player(local, from, step.cell, facts);
    }

    fn move_player(&mut self, local: LocalPlayerId, from: Cell, next: Cell, facts: &mut Vec<Fact>) {
        if from == next {
            return;
        }
        self.players[local].cell = next;
        self.grid.move_player(from, next, local);

        let before = self.visible(local, from);
        let after = self.visible(local, next);
        self.disappear(local, before.difference(&after).copied(), facts);
        self.appear(local, after.difference(&before).copied(), facts);
    }

    fn visible(&self, local: LocalPlayerId, cell: Cell) -> BTreeSet<LocalPlayerId> {
        let radius = self.rules.view_cells;
        self.grid
            .candidates(cell, radius)
            .filter(|&candidate| candidate != local && cell.within(self.players[candidate].cell, radius))
            .collect()
    }

    fn sighting(&self, local: LocalPlayerId) -> Sighting {
        let player = &self.players[local];
        Sighting {
            player: self.id(local),
            name: player.name.clone(),
            class: player.class.clone(),
            cell: player.cell,
            target: player.walk.target().unwrap_or(player.cell),
            facing: player.facing,
        }
    }

    fn appear(&self, local: LocalPlayerId, players: impl IntoIterator<Item = LocalPlayerId>, facts: &mut Vec<Fact>) {
        let visible: Vec<_> = players.into_iter().map(|other| self.sighting(other)).collect();
        if visible.is_empty() {
            return;
        }
        let sighting = self.sighting(local);
        for other in &visible {
            facts.push(Fact::Appeared {
                to: other.player,
                who: vec![sighting.clone()],
            });
        }
        facts.push(Fact::Appeared {
            to: self.id(local),
            who: visible,
        });
    }

    fn disappear(&self, local: LocalPlayerId, players: impl IntoIterator<Item = LocalPlayerId>, facts: &mut Vec<Fact>) {
        let who: Vec<_> = players.into_iter().map(|other| self.id(other)).collect();
        if who.is_empty() {
            return;
        }
        let player = self.id(local);
        for &other in &who {
            facts.push(Fact::Disappeared {
                to: other,
                who: vec![player],
            });
        }
        facts.push(Fact::Disappeared { to: player, who });
    }
}

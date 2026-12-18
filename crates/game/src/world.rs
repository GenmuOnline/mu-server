use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use slotmap::{SlotMap, new_key_type};
use thiserror::Error;

use crate::view::Grid;
use crate::walk::Walk;
use crate::{Cell, Direction, Fact, Path, Sighting, Terrain, VisibilityUpdate};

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
    /// Maximum number of steps in a single walk request.
    pub longest_path_steps: u8,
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
    /// Creates a world that updates visibility simultaneously for steps with equal deadlines.
    pub fn new(maps: BTreeMap<MapNumber, MapRules>) -> Self {
        Self::with_visibility(maps, VisibilityUpdate::Simultaneous)
    }

    /// Creates a world with empty maps and the selected visibility update mode.
    pub fn with_visibility(maps: BTreeMap<MapNumber, MapRules>, visibility_update: VisibilityUpdate) -> Self {
        Self {
            maps: maps
                .into_iter()
                .map(|(number, rules)| (number, Map::new(number, rules, visibility_update)))
                .collect(),
        }
    }

    /// Checks whether the map and cell allow arrival without changing the world.
    pub fn validate_arrival(&self, map: MapNumber, cell: Cell) -> Result<(), EnterError> {
        self.maps
            .get(&map)
            .ok_or(EnterError::UnknownMap(map))?
            .validate_arrival(cell)
    }

    /// Adds a player and appends mutual sightings with players in view.
    pub fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        self.maps
            .get_mut(&arrival.map)
            .ok_or(EnterError::UnknownMap(arrival.map))?
            .enter(arrival, facts)
    }

    /// Applies due steps on the player's map before replacing their walk.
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

    /// Cancels a walk at the last completed step and tells nearby observers.
    pub fn stop_walking(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(map) = self.maps.get_mut(&player.map) {
            map.stop_walking(player.local, facts);
        }
    }

    /// Returns the players currently visible to a connection joining this player.
    pub fn sightings(&self, player: PlayerId) -> Vec<Sighting> {
        let Some(map) = self.maps.get(&player.map) else {
            return Vec::new();
        };
        let Some(character) = map.players.get(player.local) else {
            return Vec::new();
        };
        map.visible(player.local, character.cell)
            .into_iter()
            .map(|other| map.sighting(other))
            .collect()
    }

    /// Looks up a player's current position.
    pub fn where_is(&self, player: PlayerId) -> Option<(MapNumber, Cell)> {
        let map = self.maps.get(&player.map)?;
        Some((player.map, map.players.get(player.local)?.cell))
    }

    /// Looks up a player's current facing.
    pub fn facing(&self, player: PlayerId) -> Option<Direction> {
        let map = self.maps.get(&player.map)?;
        Some(map.players.get(player.local)?.facing)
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
    visibility_update: VisibilityUpdate,
}

impl Map {
    fn new(number: MapNumber, rules: MapRules, visibility_update: VisibilityUpdate) -> Self {
        Self {
            number,
            rules,
            players: SlotMap::with_key(),
            grid: Grid::default(),
            due: BTreeSet::new(),
            visibility_update,
        }
    }

    fn id(&self, local: LocalPlayerId) -> PlayerId {
        PlayerId {
            map: self.number,
            local,
        }
    }

    fn validate_arrival(&self, cell: Cell) -> Result<(), EnterError> {
        if self.rules.terrain.can_walk(cell) {
            Ok(())
        } else {
            Err(EnterError::BlockedCell { map: self.number, cell })
        }
    }

    fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        let cell = arrival.cell;
        self.validate_arrival(cell)?;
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
        if !self.players.contains_key(local) {
            return;
        }
        self.advance(now, facts);
        let id = self.id(local);
        let player = &mut self.players[local];
        let cell = player.cell;
        let Some((origin, walk)) = Walk::plan(&path, cell, &self.rules, now) else {
            self.refuse_walk(local, facts);
            return;
        };
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, local));
        }
        if let Some(due) = walk.due() {
            self.due.insert((due, local));
        }
        let target = walk.target().unwrap_or(origin);
        player.walk = walk;
        player.facing = path.facing;
        if cell != origin {
            self.relocate(local, cell, origin);
            self.update_visibility(&[(local, cell)], facts);
        }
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

    fn refuse_walk(&mut self, local: LocalPlayerId, facts: &mut Vec<Fact>) {
        facts.push(Fact::WalkRefused {
            player: self.id(local),
            at: self.players[local].cell,
        });
        self.stop_walking(local, facts);
    }

    fn stop_walking(&mut self, local: LocalPlayerId, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.get_mut(local) else {
            return;
        };
        let Some(due) = player.walk.due() else {
            return;
        };
        self.due.remove(&(due, local));
        player.walk = Walk::default();
        let (cell, facing) = (player.cell, player.facing);
        for to in self.visible(local, cell) {
            facts.push(Fact::Walking {
                to: self.id(to),
                who: self.id(local),
                target: cell,
                facing,
            });
        }
    }

    fn advance(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        while let Some(&(due, local)) = self.due.first() {
            if due > now {
                return;
            }
            if self.visibility_update == VisibilityUpdate::Simultaneous {
                self.advance_together(due, facts);
                continue;
            }
            if let Some(from) = self.step(due, local) {
                self.update_visibility(&[(local, from)], facts);
            }
        }
    }

    fn advance_together(&mut self, deadline: Duration, facts: &mut Vec<Fact>) {
        let mut moved = Vec::new();
        while let Some(&(due, local)) = self.due.first().filter(|(due, _)| *due == deadline) {
            if let Some(from) = self.step(due, local) {
                moved.push((local, from));
            }
        }

        // The scheduler orders a deadline by player, including repeated steps at zero step time.
        moved.dedup_by_key(|(local, _)| *local);
        self.update_visibility(&moved, facts);
    }

    fn step(&mut self, due: Duration, local: LocalPlayerId) -> Option<Cell> {
        self.due.remove(&(due, local));
        let player = self.players.get_mut(local)?;
        let step = player.walk.take_step()?;
        let from = player.cell;
        player.facing = step.facing;
        if let Some(due) = player.walk.due() {
            self.due.insert((due, local));
        }
        self.relocate(local, from, step.cell);
        Some(from)
    }

    fn relocate(&mut self, local: LocalPlayerId, from: Cell, next: Cell) {
        self.players[local].cell = next;
        self.grid.remove(from, local);
        self.grid.insert(next, local);
    }

    fn update_visibility(&self, moved: &[(LocalPlayerId, Cell)], facts: &mut Vec<Fact>) {
        let largest_move = moved
            .iter()
            .map(|&(local, from)| {
                let cell = self.players[local].cell;
                from.x.abs_diff(cell.x).max(from.y.abs_diff(cell.y))
            })
            .max()
            .unwrap_or(0);

        for &(local, from) in moved {
            let (lost, gained) = self.visibility_changes(local, from, largest_move, moved);
            self.disappear(local, lost, facts);
            self.appear(local, gained, facts);
        }
    }

    fn visibility_changes(
        &self,
        local: LocalPlayerId,
        from: Cell,
        largest_move: u8,
        moved: &[(LocalPlayerId, Cell)],
    ) -> (Vec<LocalPlayerId>, Vec<LocalPlayerId>) {
        let radius = self.rules.view_cells;
        let to = self.players[local].cell;
        let mut lost = Vec::new();
        let mut gained = Vec::new();
        // Only players near the old boundary could have crossed it, even if both moved.
        for other in self.grid.near_boundary(from, radius, largest_move) {
            let previous = moved
                .binary_search_by_key(&other, |&(id, _)| id)
                .ok()
                .map(|index| moved[index].1);
            if other == local || (other < local && previous.is_some()) {
                continue;
            }
            let current = self.players[other].cell;
            let before = from.within(previous.unwrap_or(current), radius);
            match (before, to.within(current, radius)) {
                (true, false) => lost.push(other),
                (false, true) => gained.push(other),
                _ => {}
            }
        }
        lost.sort_unstable();
        gained.sort_unstable();
        (lost, gained)
    }

    fn visible(&self, local: LocalPlayerId, cell: Cell) -> Vec<LocalPlayerId> {
        let mut players: Vec<_> = self
            .grid
            .in_view(cell, self.rules.view_cells)
            .filter(|&candidate| candidate != local)
            .collect();
        players.sort_unstable();
        players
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

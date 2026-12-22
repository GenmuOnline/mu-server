use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasherDefault, DefaultHasher};
use std::time::Duration;

use slotmap::{SlotMap, SparseSecondaryMap, new_key_type};
use thiserror::Error;

use crate::view::Grid;
use crate::walk::Walk;
use crate::{Cell, Dice, Direction, Fact, GroundIndex, GroundSighting, Path, Sighting, Terrain, VisibilityUpdate};

/// Identifies a map within the world.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct MapNumber(pub u8);

/// A pending ground placement and its generation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GroundDropReservation {
    /// Map containing the key.
    pub map: MapNumber,
    /// Map-local wire key.
    pub key: u16,
    /// Unique reservation ticket.
    pub ticket: u64,
    /// Stable item identity.
    pub item: u128,
}

/// A pending pickup of an exact ground placement.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GroundPickupReservation {
    /// Map containing the placement.
    pub map: MapNumber,
    /// Map-local wire key.
    pub key: u16,
    /// Unique reservation ticket.
    pub ticket: u64,
    /// Stable item identity.
    pub item: u128,
    /// Cell at which the item was reserved.
    pub cell: Cell,
}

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
    /// Identifies a player until they leave the world.
    pub struct PlayerId;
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

/// The position and facing of a player after relocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Location {
    /// Destination map.
    pub map: MapNumber,
    /// Destination cell.
    pub cell: Cell,
    /// Facing on arrival.
    pub facing: Direction,
}

/// A player could not be relocated.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum RelocateError {
    /// The player is absent from the world.
    #[error("unknown player {0:?}")]
    UnknownPlayer(PlayerId),
    /// The destination does not allow arrival.
    #[error(transparent)]
    InvalidDestination(#[from] EnterError),
}

/// Players, movement and visibility for a set of maps.
pub struct World {
    maps: BTreeMap<MapNumber, Map>,
    player_maps: SlotMap<PlayerId, MapNumber>,
    npcs: BTreeMap<u16, crate::Npc>,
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
            player_maps: SlotMap::with_key(),
            npcs: BTreeMap::new(),
        }
    }

    /// Installs stationary NPCs before any players enter the world.
    pub fn set_npcs(&mut self, npcs: Vec<crate::Npc>) -> bool {
        if npcs.len() > 4799 || !self.player_maps.is_empty() || npcs.iter().any(|npc| !self.maps.contains_key(&npc.map))
        {
            return false;
        }
        self.npcs.clear();
        for map in self.maps.values_mut() {
            map.npcs.clear();
        }
        for (index, npc) in (1_u16..).zip(npcs) {
            self.maps
                .get_mut(&npc.map)
                .unwrap_or_else(|| unreachable!())
                .npcs
                .insert(index, (npc.cell, npc.interaction_range));
            self.npcs.insert(index, npc);
        }
        true
    }

    /// Looks up a stationary NPC by its wire index.
    pub fn npc(&self, index: u16) -> Option<&crate::Npc> {
        self.npcs.get(&index)
    }

    /// Stationary NPC indexes currently visible to a player.
    pub fn npc_sightings(&self, player: PlayerId) -> Vec<u16> {
        let Some(map) = self.player_maps.get(player).and_then(|map| self.maps.get(map)) else {
            return Vec::new();
        };
        let Some(character) = map.players.get(player) else {
            return Vec::new();
        };
        map.npcs_at(character.cell)
    }

    /// Checks whether the map and cell allow arrival without changing the world.
    pub fn validate_arrival(&self, map: MapNumber, cell: Cell) -> Result<(), EnterError> {
        self.maps
            .get(&map)
            .ok_or(EnterError::UnknownMap(map))?
            .validate_arrival(cell)
    }

    /// Sets the per-map ground capacity while all maps are empty.
    pub fn set_ground_capacity(&mut self, capacity: u16) -> bool {
        if GroundIndex::<u128>::new(capacity).is_none() || self.maps.values().any(|map| !map.ground.is_empty()) {
            return false;
        }
        for map in self.maps.values_mut() {
            let Some(ground) = GroundIndex::new(capacity) else {
                return false;
            };
            map.ground = ground;
        }
        true
    }

    /// Adds a player and appends mutual sightings with players in view.
    pub fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        let map = self
            .maps
            .get_mut(&arrival.map)
            .ok_or(EnterError::UnknownMap(arrival.map))?;
        map.validate_arrival(arrival.cell)?;
        let id = self.player_maps.insert(arrival.map);
        map.enter(
            id,
            Player {
                name: arrival.name,
                class: arrival.class,
                cell: arrival.cell,
                facing: arrival.facing,
                walk: Walk::default(),
            },
            facts,
        );
        Ok(id)
    }

    /// Relocates without changing identity and emits sightings for clients after a viewport reset.
    pub fn relocate(
        &mut self,
        player: PlayerId,
        destination: Location,
        facts: &mut Vec<Fact>,
    ) -> Result<(), RelocateError> {
        let map_number = self
            .player_maps
            .get_mut(player)
            .ok_or(RelocateError::UnknownPlayer(player))?;
        let map = self
            .maps
            .get(&destination.map)
            .ok_or(EnterError::UnknownMap(destination.map))?;
        map.validate_arrival(destination.cell)?;

        let mut character = self
            .maps
            .get_mut(map_number)
            .and_then(|map| map.leave(player, facts))
            .ok_or(RelocateError::UnknownPlayer(player))?;
        character.cell = destination.cell;
        character.facing = destination.facing;
        character.walk = Walk::default();
        let Some(map) = self.maps.get_mut(&destination.map) else {
            unreachable!("validated destination map must still exist");
        };
        map.enter(player, character, facts);
        *map_number = destination.map;
        Ok(())
    }

    /// Applies due steps on the player's map before replacing their walk.
    pub fn walk(&mut self, player: PlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.walk(player, path, now, facts);
        }
    }

    /// Changes a standing player's facing and notifies their observers without an echo.
    pub fn turn(&mut self, player: PlayerId, facing: Direction, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.turn(player, facing, facts);
        }
    }

    /// Advances due steps and reports visibility changes. The dice for monster wandering are not rolled yet.
    pub fn advance(&mut self, now: Duration, _dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        for map in self.maps.values_mut() {
            map.advance(now, facts);
        }
    }

    /// Removes a player and notifies players who could see them.
    pub fn leave(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.remove(player)
            && let Some(map) = self.maps.get_mut(&number)
        {
            map.leave(player, facts);
        }
    }

    /// Cancels a walk at the last completed step and tells nearby observers.
    pub fn stop_walking(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.stop_walking(player, facts);
        }
    }

    /// Returns the players currently visible to a connection joining this player.
    pub fn sightings(&self, player: PlayerId) -> Vec<Sighting> {
        let Some(map) = self.player_maps.get(player).and_then(|number| self.maps.get(number)) else {
            return Vec::new();
        };
        let Some(character) = map.players.get(player) else {
            return Vec::new();
        };
        map.visible(player, character.cell)
            .into_iter()
            .map(|other| map.sighting(other))
            .collect()
    }

    /// Looks up a player's current position.
    pub fn where_is(&self, player: PlayerId) -> Option<(MapNumber, Cell)> {
        let &number = self.player_maps.get(player)?;
        let map = self.maps.get(&number)?;
        Some((number, map.players.get(player)?.cell))
    }

    /// Reports whether the player has a scheduled movement step.
    pub fn is_walking(&self, player: PlayerId) -> bool {
        self.player_maps
            .get(player)
            .and_then(|number| self.maps.get(number))
            .and_then(|map| map.players.get(player))
            .is_some_and(|player| player.walk.due().is_some())
    }

    /// Checks the requested ground cell against the player's current map terrain.
    pub fn can_drop_at(&self, player: PlayerId, cell: Cell) -> bool {
        self.player_maps
            .get(player)
            .and_then(|number| self.maps.get(number))
            .is_some_and(|map| map.rules.terrain.can_walk(cell))
    }

    /// Checks the last reached cell and map for a ground pickup.
    pub fn can_pick_up_at(&self, player: PlayerId, map: MapNumber, cell: Cell) -> bool {
        self.where_is(player)
            .is_some_and(|(current, at)| current == map && at.within(cell, 2))
    }

    /// Reserves a key at a traversable cell on the player's current map.
    pub fn reserve_ground_drop(&mut self, player: PlayerId, item: u128, cell: Cell) -> Option<GroundDropReservation> {
        if !self.can_drop_at(player, cell) {
            return None;
        }
        let map = *self.player_maps.get(player)?;
        let (key, ticket) = self.maps.get_mut(&map)?.ground.reserve_drop(item, cell)?;
        Some(GroundDropReservation { map, key, ticket, item })
    }

    /// Publishes a confirmed placement to nearby players.
    pub fn confirm_ground_drop(&mut self, reservation: GroundDropReservation, facts: &mut Vec<Fact>) -> bool {
        let Some(map) = self.maps.get_mut(&reservation.map) else {
            return false;
        };
        if !map
            .ground
            .confirm_drop(reservation.key, reservation.ticket, &reservation.item)
        {
            return false;
        }
        let Some(sighting) = map.ground_sighting(reservation.key) else {
            return false;
        };
        for to in map.grid.in_view(sighting.cell, map.rules.view_cells) {
            facts.push(Fact::GroundAppeared {
                to,
                items: vec![sighting.clone()],
                new: true,
            });
        }
        true
    }

    /// Cancels an uncommitted drop reservation.
    pub fn cancel_ground_drop(&mut self, reservation: GroundDropReservation) -> bool {
        self.maps.get_mut(&reservation.map).is_some_and(|map| {
            map.ground
                .cancel_drop(reservation.key, reservation.ticket, &reservation.item)
        })
    }

    /// Reserves a visible item within pickup distance of the last reached cell.
    pub fn reserve_ground_pickup(&mut self, player: PlayerId, key: u16) -> Option<GroundPickupReservation> {
        let (map, at) = self.where_is(player)?;
        let target = self.maps.get_mut(&map)?;
        let (cell, _) = target.ground.get(key)?;
        if !at.within(cell, 2) || !at.within(cell, target.rules.view_cells) {
            return None;
        }
        let (item, cell, ticket) = target.ground.reserve_pickup(key)?;
        Some(GroundPickupReservation {
            map,
            key,
            ticket,
            item,
            cell,
        })
    }

    /// Reserves the exact original drop for expiration, excluding concurrent pickups.
    pub fn reserve_ground_expiration(&mut self, dropped: GroundDropReservation) -> Option<GroundPickupReservation> {
        let map = self.maps.get_mut(&dropped.map)?;
        let (item, cell, ticket) = map
            .ground
            .reserve_expiration(dropped.key, dropped.ticket, &dropped.item)?;
        Some(GroundPickupReservation {
            map: dropped.map,
            key: dropped.key,
            ticket,
            item,
            cell,
        })
    }

    /// Resolves a pickup and notifies observers only after a confirmed transfer.
    pub fn finish_ground_pickup(
        &mut self,
        reservation: GroundPickupReservation,
        committed: bool,
        facts: &mut Vec<Fact>,
    ) -> bool {
        let Some(map) = self.maps.get_mut(&reservation.map) else {
            return false;
        };
        if !map
            .ground
            .finish_pickup(reservation.key, reservation.ticket, &reservation.item, committed)
        {
            return false;
        }
        if committed {
            for to in map.grid.in_view(reservation.cell, map.rules.view_cells) {
                facts.push(Fact::GroundDisappeared {
                    to,
                    keys: vec![reservation.key],
                });
            }
        }
        true
    }

    /// Returns confirmed placements currently visible to a player.
    pub fn ground_sightings(&self, player: PlayerId) -> Vec<GroundSighting> {
        let Some((number, cell)) = self.where_is(player) else {
            return Vec::new();
        };
        self.maps.get(&number).map_or_else(Vec::new, |map| map.ground_at(cell))
    }

    /// Looks up a player's current facing.
    pub fn facing(&self, player: PlayerId) -> Option<Direction> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        Some(map.players.get(player)?.facing)
    }

    /// Reports whether a player is standing in a safe zone.
    pub fn is_in_a_safe_zone(&self, player: PlayerId) -> bool {
        let Some(map) = self.player_maps.get(player).and_then(|number| self.maps.get(number)) else {
            return false;
        };
        map.players
            .get(player)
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
    players: SparseSecondaryMap<PlayerId, Player, BuildHasherDefault<DefaultHasher>>,
    grid: Grid,
    ground: GroundIndex<u128>,
    npcs: BTreeMap<u16, (Cell, u8)>,
    due: BTreeSet<(Duration, PlayerId)>,
    visibility_update: VisibilityUpdate,
}

impl Map {
    fn new(number: MapNumber, rules: MapRules, visibility_update: VisibilityUpdate) -> Self {
        Self {
            number,
            rules,
            players: SparseSecondaryMap::default(),
            grid: Grid::default(),
            ground: GroundIndex::default(),
            npcs: BTreeMap::new(),
            due: BTreeSet::new(),
            visibility_update,
        }
    }

    fn validate_arrival(&self, cell: Cell) -> Result<(), EnterError> {
        if self.rules.terrain.can_walk(cell) {
            Ok(())
        } else {
            Err(EnterError::BlockedCell { map: self.number, cell })
        }
    }

    fn enter(&mut self, id: PlayerId, player: Player, facts: &mut Vec<Fact>) {
        let cell = player.cell;
        self.players.insert(id, player);
        self.grid.insert(cell, id);
        self.appear(id, self.visible(id, cell), facts);
        self.show_ground(id, cell, facts);
        let npcs = self.npcs_at(cell);
        if !npcs.is_empty() {
            facts.push(Fact::NpcsAppeared { to: id, npcs });
        }
    }

    fn leave(&mut self, id: PlayerId, facts: &mut Vec<Fact>) -> Option<Player> {
        let player = self.players.remove(id)?;
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, id));
        }
        self.grid.remove(player.cell, id);
        for observer in self.visible(id, player.cell) {
            facts.push(Fact::Disappeared {
                to: observer,
                who: vec![id],
            });
        }
        Some(player)
    }

    fn walk(&mut self, id: PlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>) {
        if !self.players.contains_key(id) {
            return;
        }
        self.advance(now, facts);
        let player = &mut self.players[id];
        let cell = player.cell;
        let Some((origin, walk)) = Walk::plan(&path, cell, &self.rules, now) else {
            self.refuse_walk(id, facts);
            return;
        };
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, id));
        }
        if let Some(due) = walk.due() {
            self.due.insert((due, id));
        }
        let target = walk.target().unwrap_or(origin);
        player.walk = walk;
        player.facing = path.facing;
        if cell != origin {
            self.move_cell(id, cell, origin);
            self.update_visibility(&[(id, cell)], facts);
        }
        for to in std::iter::once(id).chain(self.visible(id, origin)) {
            facts.push(Fact::Walking {
                to,
                who: id,
                target,
                facing: path.facing,
            });
        }
        if self.rules.step.is_zero() {
            self.advance(now, facts);
        }
    }

    fn turn(&mut self, id: PlayerId, facing: Direction, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.get_mut(id) else {
            return;
        };
        if player.walk.due().is_some() {
            return;
        }
        player.facing = facing;
        let cell = player.cell;
        for to in self.visible(id, cell) {
            facts.push(Fact::Turned { to, who: id, facing });
        }
    }

    fn refuse_walk(&mut self, id: PlayerId, facts: &mut Vec<Fact>) {
        facts.push(Fact::WalkRefused {
            player: id,
            at: self.players[id].cell,
        });
        self.stop_walking(id, facts);
    }

    fn stop_walking(&mut self, id: PlayerId, facts: &mut Vec<Fact>) {
        let Some(player) = self.players.get_mut(id) else {
            return;
        };
        let Some(due) = player.walk.due() else {
            return;
        };
        self.due.remove(&(due, id));
        player.walk = Walk::default();
        let (cell, facing) = (player.cell, player.facing);
        for to in self.visible(id, cell) {
            facts.push(Fact::Walking {
                to,
                who: id,
                target: cell,
                facing,
            });
        }
    }

    fn advance(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        while let Some(&(due, id)) = self.due.first() {
            if due > now {
                return;
            }
            if self.visibility_update == VisibilityUpdate::Simultaneous {
                self.advance_together(due, facts);
                continue;
            }
            if let Some(from) = self.step(due, id) {
                self.update_visibility(&[(id, from)], facts);
            }
        }
    }

    fn advance_together(&mut self, deadline: Duration, facts: &mut Vec<Fact>) {
        let mut moved = Vec::new();
        while let Some(&(due, id)) = self.due.first().filter(|(due, _)| *due == deadline) {
            if let Some(from) = self.step(due, id) {
                moved.push((id, from));
            }
        }

        // The scheduler orders a deadline by player, including repeated steps at zero step time.
        moved.dedup_by_key(|(id, _)| *id);
        self.update_visibility(&moved, facts);
    }

    fn step(&mut self, due: Duration, id: PlayerId) -> Option<Cell> {
        self.due.remove(&(due, id));
        let player = self.players.get_mut(id)?;
        let step = player.walk.take_step()?;
        let from = player.cell;
        player.facing = step.facing;
        if let Some(due) = player.walk.due() {
            self.due.insert((due, id));
        }
        self.move_cell(id, from, step.cell);
        Some(from)
    }

    fn move_cell(&mut self, id: PlayerId, from: Cell, next: Cell) {
        self.players[id].cell = next;
        self.grid.remove(from, id);
        self.grid.insert(next, id);
    }

    fn update_visibility(&self, moved: &[(PlayerId, Cell)], facts: &mut Vec<Fact>) {
        let largest_move = moved
            .iter()
            .map(|&(id, from)| {
                let cell = self.players[id].cell;
                from.x.abs_diff(cell.x).max(from.y.abs_diff(cell.y))
            })
            .max()
            .unwrap_or(0);

        for &(id, from) in moved {
            let (lost, gained) = self.visibility_changes(id, from, largest_move, moved);
            self.disappear(id, lost, facts);
            self.appear(id, gained, facts);
            self.ground_visibility_changes(id, from, facts);
            self.npc_visibility_changes(id, from, facts);
        }
    }

    fn npcs_at(&self, cell: Cell) -> Vec<u16> {
        self.npcs
            .iter()
            .filter_map(|(&key, &(at, _))| at.within(cell, self.rules.view_cells).then_some(key))
            .collect()
    }

    fn npc_visibility_changes(&self, player: PlayerId, from: Cell, facts: &mut Vec<Fact>) {
        let old = self.npcs_at(from);
        let new = self.npcs_at(self.players[player].cell);
        let keys: Vec<_> = old
            .iter()
            .copied()
            .filter(|key| new.binary_search(key).is_err())
            .collect();
        let npcs: Vec<_> = new.into_iter().filter(|key| old.binary_search(key).is_err()).collect();
        let current = self.players[player].cell;
        let out_of_range: Vec<_> = self
            .npcs
            .iter()
            .filter_map(|(&key, &(cell, range))| {
                (cell.within(from, range) && !cell.within(current, range)).then_some(key)
            })
            .collect();
        if !out_of_range.is_empty() {
            facts.push(Fact::NpcRangeLost {
                to: player,
                keys: out_of_range,
            });
        }
        if !keys.is_empty() {
            facts.push(Fact::NpcsDisappeared { to: player, keys });
        }
        if !npcs.is_empty() {
            facts.push(Fact::NpcsAppeared { to: player, npcs });
        }
    }

    fn ground_sighting(&self, key: u16) -> Option<GroundSighting> {
        let (cell, item) = self.ground.get(key)?;
        Some(GroundSighting { key, cell, item: *item })
    }

    fn ground_at(&self, cell: Cell) -> Vec<GroundSighting> {
        self.ground
            .visible(cell, self.rules.view_cells)
            .into_iter()
            .map(|(key, cell, item)| GroundSighting { key, cell, item: *item })
            .collect()
    }

    fn show_ground(&self, player: PlayerId, cell: Cell, facts: &mut Vec<Fact>) {
        let items = self.ground_at(cell);
        if !items.is_empty() {
            facts.push(Fact::GroundAppeared {
                to: player,
                items,
                new: false,
            });
        }
    }

    fn ground_visibility_changes(&self, player: PlayerId, from: Cell, facts: &mut Vec<Fact>) {
        let old = self.ground_at(from);
        let new = self.ground_at(self.players[player].cell);
        let lost = old
            .iter()
            .filter(|item| new.binary_search_by_key(&item.key, |other| other.key).is_err())
            .map(|item| item.key)
            .collect::<Vec<_>>();
        let gained = new
            .into_iter()
            .filter(|item| old.binary_search_by_key(&item.key, |other| other.key).is_err())
            .collect::<Vec<_>>();
        if !lost.is_empty() {
            facts.push(Fact::GroundDisappeared { to: player, keys: lost });
        }
        if !gained.is_empty() {
            facts.push(Fact::GroundAppeared {
                to: player,
                items: gained,
                new: false,
            });
        }
    }

    fn visibility_changes(
        &self,
        id: PlayerId,
        from: Cell,
        largest_move: u8,
        moved: &[(PlayerId, Cell)],
    ) -> (Vec<PlayerId>, Vec<PlayerId>) {
        let radius = self.rules.view_cells;
        let to = self.players[id].cell;
        let mut lost = Vec::new();
        let mut gained = Vec::new();
        // Only players near the old boundary could have crossed it, even if both moved.
        for (other, current) in self.grid.near_boundary(from, radius, largest_move) {
            let previous = moved
                .binary_search_by_key(&other, |&(id, _)| id)
                .ok()
                .map(|index| moved[index].1);
            if other == id || (other < id && previous.is_some()) {
                continue;
            }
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

    fn visible(&self, id: PlayerId, cell: Cell) -> Vec<PlayerId> {
        let mut players: Vec<_> = self
            .grid
            .in_view(cell, self.rules.view_cells)
            .filter(|&candidate| candidate != id)
            .collect();
        players.sort_unstable();
        players
    }

    fn sighting(&self, id: PlayerId) -> Sighting {
        let player = &self.players[id];
        Sighting {
            player: id,
            name: player.name.clone(),
            class: player.class.clone(),
            cell: player.cell,
            target: player.walk.target().unwrap_or(player.cell),
            facing: player.facing,
        }
    }

    fn appear(&self, id: PlayerId, players: impl IntoIterator<Item = PlayerId>, facts: &mut Vec<Fact>) {
        let visible: Vec<_> = players.into_iter().map(|other| self.sighting(other)).collect();
        if visible.is_empty() {
            return;
        }
        let sighting = self.sighting(id);
        for other in &visible {
            facts.push(Fact::Appeared {
                to: other.player,
                who: vec![sighting.clone()],
            });
        }
        facts.push(Fact::Appeared { to: id, who: visible });
    }

    fn disappear(&self, player: PlayerId, who: Vec<PlayerId>, facts: &mut Vec<Fact>) {
        if who.is_empty() {
            return;
        }
        for &other in &who {
            facts.push(Fact::Disappeared {
                to: other,
                who: vec![player],
            });
        }
        facts.push(Fact::Disappeared { to: player, who });
    }
}

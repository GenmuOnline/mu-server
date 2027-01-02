use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasherDefault, DefaultHasher};
use std::time::Duration;

use slotmap::{SlotMap, SparseSecondaryMap, new_key_type};
use thiserror::Error;

mod area;
mod cast;
mod combat;
mod experience;
mod guard;
mod held;
mod hunting;
mod kills;
mod monsters;
mod stats;
mod summon_target;
mod summons;
mod support;
mod teleport;
mod versus;
mod viewport;
mod wandering;

use crate::party::Parties;
use crate::view::Grid;
use crate::walk::{Walk, WalkControl};
use crate::{
    Buffs, Cell, Dice, Direction, Fact, GroundClaim, GroundIdentity, GroundIndex, GroundSighting, Path, Sighting,
    Terrain, VisibilityUpdate,
};
pub use area::{AreaBlow, AreaCast, AreaHits, AreaHits as ListedArea, AreaList, AreaOutcome};
pub use cast::{Cast, CastOutcome, CastRefusal, Caster};
pub use combat::{AttackJudges, AttackOrder, AttackRefusal, SwingPace};
pub use experience::{ExperienceAnswer, ExperienceWaiting, Settlement};
pub use held::Released;
pub use hunting::Victim;
pub use kills::{Finisher, Kill, KillId, KillRates, MonsterTarget, ShareMode, Strike, StrikeOutcome, StrikeRefusal};
pub use monsters::{MonsterId, MonsterSighting, OmittedBirth, SpawnError};
pub use stats::{Stat, StatAdded, StatRefusal, Stats};
pub use summon_target::SummonTarget;
pub use summons::{SummonBlow, SummonOrder, SummonOutcome, SummonRefusal};
pub use support::{Aid, Aided, Bearer, PlayerTarget, SupportCast, SupportOrder, SupportRefusal};
pub use teleport::{TeleportOrder, TeleportRefusal};
pub use versus::{Combatants, PlayerCombatTarget, PlayerDefense, Target};
use viewport::{Subject, Viewport};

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
    pub item: GroundIdentity,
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
    pub item: GroundIdentity,
    /// Cell at which the item was reserved.
    pub cell: Cell,
}

/// Identifies a character class.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ClassKey(pub String);

/// Terrain and movement settings owned by a map.
#[derive(Debug, Clone)]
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

/// Where a drop of a monster landed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlacedLoot {
    /// Map-local wire key.
    pub key: u16,
    /// Names the drop to whoever holds what it is.
    pub identity: GroundIdentity,
}

/// Why a drop of a monster was not left.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum LootRefusal {
    /// The cell is outside any floor that can be walked on.
    #[error("the cell cannot hold anything")]
    Blocked,
    /// The floor of the map holds all it can.
    #[error("the floor of the map is full")]
    Full,
    /// The drop named a map the world does not run.
    #[error("the world has no such map")]
    UnknownMap,
    /// Every identity a drop can take has been used.
    #[error("no identity is left for another drop")]
    Exhausted,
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
    monsters: SlotMap<MonsterId, monsters::Monster>,
    summoning: summons::Summoning,
    wandering: Option<wandering::Wandering>,
    reflections: BTreeMap<Duration, Vec<hunting::Reflection>>,
    /// Dead monsters by the instant their wait must exceed.
    respawns: BTreeSet<(Duration, MonsterId)>,
    states: wandering::Pulse,
    lifecycle: crate::LifecycleRules,
    monster_limits: Option<crate::monster::MonsterLimits>,
    hits: crate::HitRules,
    engagement: crate::engagement::EngagementRules,
    kill_rates: KillRates,
    confirmed_kills: u64,
    /// Numbers the loot, so its identity never repeats until restart.
    next_loot: u64,
    experience: Option<experience::Ledger>,
    maximum_stat_value: Option<u16>,
    versus: Option<crate::VersusRules>,
}

impl World {
    /// Creates a world that updates visibility simultaneously for steps with equal deadlines.
    pub fn new(
        maps: BTreeMap<MapNumber, MapRules>,
        hits: crate::HitRules,
        engagement: crate::engagement::EngagementRules,
    ) -> Self {
        Self::with_visibility(maps, VisibilityUpdate::Simultaneous, hits, engagement)
    }

    /// Creates a world with empty maps and the selected visibility update mode.
    pub fn with_visibility(
        maps: BTreeMap<MapNumber, MapRules>,
        visibility_update: VisibilityUpdate,
        hits: crate::HitRules,
        engagement: crate::engagement::EngagementRules,
    ) -> Self {
        let lifecycle = crate::LifecycleRules::default();
        Self {
            maps: maps
                .into_iter()
                .map(|(number, rules)| (number, Map::new(number, rules, visibility_update)))
                .collect(),
            player_maps: SlotMap::with_key(),
            npcs: BTreeMap::new(),
            monsters: SlotMap::with_key(),
            summoning: summons::Summoning::default(),
            wandering: None,
            reflections: BTreeMap::new(),
            respawns: BTreeSet::new(),
            states: wandering::Pulse::new(lifecycle.state_pulse),
            lifecycle,
            monster_limits: None,
            hits,
            engagement,
            kill_rates: KillRates::NEUTRAL,
            confirmed_kills: 0,
            next_loot: 0,
            experience: None,
            maximum_stat_value: None,
            versus: None,
        }
    }

    /// Installs stationary NPCs before any players enter the world.
    pub fn set_npcs(&mut self, npcs: Vec<crate::Npc>) -> bool {
        if !self.monsters.is_empty()
            || npcs.len() > 4799
            || !self.player_maps.is_empty()
            || npcs.iter().any(|npc| !self.maps.contains_key(&npc.map))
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

    /// Sets how monsters wander; without it they stand where they were born.
    pub fn set_monster_rules(&mut self, rules: crate::MonsterRules) {
        self.wandering = Some(wandering::Wandering::new(rules));
    }

    /// Sets the timings of death and return; call it before the world first advances.
    pub fn set_lifecycle_rules(&mut self, rules: crate::LifecycleRules) {
        self.states = wandering::Pulse::new(rules.state_pulse);
        self.lifecycle = rules;
    }

    /// Installs the percentages used when resolving or validating hits.
    pub fn set_hit_rules(&mut self, rules: crate::HitRules) {
        self.hits = rules;
    }

    /// Looks up a stationary NPC by its wire index.
    pub fn npc(&self, index: u16) -> Option<&crate::Npc> {
        self.npcs.get(&index)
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
        if GroundIndex::<GroundIdentity>::new(capacity).is_none()
            || self.maps.values().any(|map| !map.ground.is_empty())
        {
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

    /// Adds a player, ordering peers by identity when no wire indices are assigned.
    pub fn enter(&mut self, arrival: Arrival, facts: &mut Vec<Fact>) -> Result<PlayerId, EnterError> {
        self.enter_indexed(arrival, u16::MAX, facts)
    }

    /// Adds a player using the greeting index for viewport admission.
    pub fn enter_indexed(
        &mut self,
        arrival: Arrival,
        index: u16,
        facts: &mut Vec<Fact>,
    ) -> Result<PlayerId, EnterError> {
        let map = self
            .maps
            .get_mut(&arrival.map)
            .ok_or(EnterError::UnknownMap(arrival.map))?;
        map.validate_arrival(arrival.cell)?;
        let id = self.player_maps.insert(arrival.map);
        map.enter(
            id,
            Player {
                index,
                view: Viewport::default(),
                name: arrival.name,
                class: arrival.class,
                cell: arrival.cell,
                facing: arrival.facing,
                walk: Walk::default(),
                walk_control: WalkControl::default(),
                connected: true,
                fallen: false,
                life: 0,
                departures: 0,
                game_master: false,
                reputation: None,
                visibility: Visibility::Visible,
                last_swing: None,
                area: None,
                area_revision: 0,
                held: None,
                held_swing: None,
                buffs: Buffs::default(),
                progress: None,
                stats: None,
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
        let local = (*map_number == destination.map).then_some(destination.cell);
        let mut character = self
            .maps
            .get_mut(map_number)
            .and_then(|map| map.leave(player, local, facts))
            .ok_or(RelocateError::UnknownPlayer(player))?;
        character.cell = destination.cell;
        character.facing = destination.facing;
        character.walk = Walk::default();
        character.walk_control.forget_previous_cell();
        character.area = None;
        character.held = None;
        character.held_swing = None;
        if *map_number != destination.map {
            character.departures = character.departures.wrapping_add(1);
        }
        let Some(map) = self.maps.get_mut(&destination.map) else {
            unreachable!("validated destination map must still exist");
        };
        map.enter(player, character, facts);
        if local.is_some() {
            map.check_relocated_guard_views(player, facts);
        }
        *map_number = destination.map;
        self.follow_owner(player, facts);
        Ok(())
    }

    /// Applies due steps on the player's map before replacing their walk.
    pub fn walk(&mut self, player: PlayerId, path: Path, now: Duration, facts: &mut Vec<Fact>) {
        self.walk_received(player, path, (now, now), facts);
    }

    /// Replaces a walk using the time it arrived and the current world turn.
    pub fn walk_received(&mut self, player: PlayerId, path: Path, timing: (Duration, Duration), facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.walk(player, path, timing, facts);
        }
    }

    /// Projects the appearance at a due final step when a timely walk continues from it.
    pub fn arrival_with_replacement(
        &self,
        player: PlayerId,
        path: &Path,
        (received, now): (Duration, Duration),
    ) -> Option<(Cell, Cell, Direction)> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        let walk = &map.players.get(player)?.walk;
        walk.arrival_with_replacement(path, &map.rules, (received, now, map.walk_arrival_margin))
    }

    /// Allows one configured simulation turn of timing variation when changing paths.
    pub fn set_walk_arrival_margin(&mut self, margin: Duration) {
        for map in self.maps.values_mut() {
            map.walk_arrival_margin = margin;
        }
    }

    /// Rejected walk requests in the current stay.
    pub fn walk_refusals(&self, player: PlayerId) -> u64 {
        self.player_maps
            .get(player)
            .and_then(|map| self.maps.get(map))
            .and_then(|map| map.players.get(player))
            .map_or(0, |player| player.walk_control.refusals)
    }

    /// Changes a standing player's facing and notifies their observers without an echo.
    pub fn turn(&mut self, player: PlayerId, facing: Direction, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.turn(player, facing, facts);
        }
    }

    /// Advances due steps, brings back due monsters, lets those in view wander and reports what players see.
    pub fn advance(&mut self, now: Duration, dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        self.begin_advance(now, facts);
        self.finish_advance(now, dice, facts);
    }

    /// Settles reflections so their kills can be read before players take another step.
    pub fn begin_advance(&mut self, now: Duration, facts: &mut Vec<Fact>) {
        self.retire_orphans(facts);
        self.settle_monster_reflections(now, facts);
    }

    /// Advances movement, decisions and respawns after [`World::begin_advance`] in the same turn.
    pub fn finish_advance(&mut self, now: Duration, dice: &mut dyn Dice, facts: &mut Vec<Fact>) {
        let pulses = self.due_pulses(now);
        if let Some(beat) = pulses.step {
            self.advance_players(beat.saturating_sub(Duration::from_nanos(1)), facts);
            self.step_monsters((beat, now), facts);
        }
        self.advance_players(now, facts);
        // A decision looks at the views as they stand when it runs, so every step comes first.
        if pulses.decision {
            self.decide_monsters(now, dice, facts);
        }
        self.respawn_monsters(now, dice, facts);
        self.expire_experience(now, facts);
    }

    fn advance_players(&mut self, until: Duration, facts: &mut Vec<Fact>) {
        for map in self.maps.values_mut() {
            map.advance(until, facts);
        }
    }

    /// Removes a player and notifies players who could see them.
    pub fn leave(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.remove(player)
            && let Some(map) = self.maps.get_mut(&number)
        {
            map.leave(player, None, facts);
        }
        self.dismiss(player, facts);
    }

    /// Cancels a walk at the last completed step and tells nearby observers.
    pub fn stop_walking(&mut self, player: PlayerId, facts: &mut Vec<Fact>) {
        if let Some(number) = self.player_maps.get(player)
            && let Some(map) = self.maps.get_mut(number)
        {
            map.stop_walking(player, facts);
        }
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
        let map = *self.player_maps.get(player)?;
        self.reserve_ground_drop_on(map, item, cell)
    }

    /// Reserves a key at a traversable cell of a map, for an item no player there has to be holding.
    pub fn reserve_ground_drop_on(&mut self, map: MapNumber, item: u128, cell: Cell) -> Option<GroundDropReservation> {
        let target = self.maps.get_mut(&map)?;
        if !target.rules.terrain.can_walk(cell) {
            return None;
        }
        let item = GroundIdentity::Stored(item);
        let (key, ticket) = target.ground.reserve_drop(item, cell)?;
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
        map.ground_changed(sighting.cell, Some(reservation.key), facts);
        true
    }

    /// Cancels an uncommitted drop reservation.
    pub fn cancel_ground_drop(&mut self, reservation: GroundDropReservation) -> bool {
        self.maps.get_mut(&reservation.map).is_some_and(|map| {
            map.ground
                .cancel_drop(reservation.key, reservation.ticket, &reservation.item)
        })
    }

    /// Leaves what a monster dropped, seen at once; it never displaces what is already there.
    pub fn place_loot(
        &mut self,
        map: MapNumber,
        cell: Cell,
        claim: GroundClaim,
        facts: &mut Vec<Fact>,
    ) -> Result<PlacedLoot, LootRefusal> {
        let target = self.maps.get_mut(&map).ok_or(LootRefusal::UnknownMap)?;
        if !target.rules.terrain.can_walk(cell) {
            return Err(LootRefusal::Blocked);
        }
        let serial = self.next_loot.checked_add(1).ok_or(LootRefusal::Exhausted)?;
        let identity = GroundIdentity::Loot(serial);
        let key = target.ground.place(identity, cell, claim).ok_or(LootRefusal::Full)?;
        self.next_loot = serial;
        target.ground_changed(cell, Some(key), facts);
        Ok(PlacedLoot { key, identity })
    }

    /// Removes the loot whose life is over and tells whoever saw it.
    pub fn expire_loot(&mut self, now: Duration, facts: &mut Vec<Fact>) -> Vec<GroundIdentity> {
        let mut gone = Vec::new();
        for map in self.maps.values_mut() {
            for (cell, identity) in map.ground.expire(now) {
                map.ground_changed(cell, None, facts);
                gone.push(identity);
            }
        }
        gone
    }

    /// Reserves a visible item within pickup distance of the last reached cell.
    pub fn reserve_ground_pickup(
        &mut self,
        player: PlayerId,
        key: u16,
        now: Duration,
        parties: Option<&Parties>,
    ) -> Option<GroundPickupReservation> {
        let (map, at) = self.where_is(player)?;
        let target = self.maps.get_mut(&map)?;
        if !target.players[player].view.contains(Subject::Ground(key)) {
            return None;
        }
        let (cell, _) = target.ground.get(key)?;
        if !at.within(cell, 2) || !at.within(cell, target.rules.view_cells) {
            return None;
        }
        if target
            .ground
            .claim(key)
            .is_some_and(|claim| !claim.allows(player, now, parties))
        {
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
            map.ground_changed(reservation.cell, None, facts);
        }
        true
    }

    /// The class the player entered with.
    pub fn class_of(&self, player: PlayerId) -> Option<&ClassKey> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        Some(&map.players.get(player)?.class)
    }

    /// The direction in which a player is facing.
    pub fn facing(&self, player: PlayerId) -> Option<Direction> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        Some(map.players.get(player)?.facing)
    }

    /// The terrain of a map, to choose cells on it.
    pub fn terrain(&self, map: MapNumber) -> Option<&Terrain> {
        self.maps.get(&map).map(|map| &map.rules.terrain)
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
    index: u16,
    view: Viewport,
    name: String,
    class: ClassKey,
    cell: Cell,
    facing: Direction,
    walk: Walk,
    walk_control: WalkControl,
    /// False while a character outlives its connection.
    connected: bool,
    last_swing: Option<Duration>,
    fallen: bool,
    life: u64,
    /// Times the player stopped being there to aim at: a death, a lost connection or another map.
    departures: u32,
    game_master: bool,
    reputation: Option<crate::Reputation>,
    visibility: Visibility,
    /// The announcement whose lists of targets still count.
    area: Option<area::AreaWindow>,
    area_revision: u64,
    /// A skill accepted and waiting for its ammunition.
    held: Option<held::Held>,
    held_swing: Option<held::HeldSwing>,
    buffs: Buffs,
    progress: Option<crate::experience::Progress>,
    stats: Option<Stats>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Visible,
    Hidden,
}

impl Player {
    fn set_area(&mut self, window: Option<area::AreaWindow>) {
        if window.is_some() {
            self.area_revision = self.area_revision.wrapping_add(1);
        }
        self.area = window;
    }

    fn watches_monsters(&self) -> bool {
        self.connected && !self.is_hidden()
    }

    fn is_hidden(&self) -> bool {
        self.visibility == Visibility::Hidden
    }
}

struct Map {
    number: MapNumber,
    rules: MapRules,
    enforcement: guard::Enforcement,
    players: SparseSecondaryMap<PlayerId, Player, BuildHasherDefault<DefaultHasher>>,
    grid: Grid<PlayerId>,
    monster_grid: Grid<u16>,
    ground: GroundIndex<GroundIdentity>,
    npcs: BTreeMap<u16, (Cell, u8)>,
    monsters: BTreeMap<u16, MonsterSighting>,
    /// Players who have each monster on screen; the inverse list is too short to tell.
    watched: BTreeMap<u16, usize>,
    /// Who each summon on this map belongs to.
    summons: BTreeMap<u16, PlayerId>,
    /// Monsters with steps left to take.
    walking: BTreeSet<u16>,
    observers: BTreeMap<Subject, Vec<Option<PlayerId>>>,
    due: BTreeSet<(Duration, PlayerId)>,
    visibility_update: VisibilityUpdate,
    walk_arrival_margin: Duration,
}

impl Map {
    fn new(number: MapNumber, rules: MapRules, visibility_update: VisibilityUpdate) -> Self {
        Self {
            number,
            rules,
            enforcement: guard::Enforcement::default(),
            players: SparseSecondaryMap::default(),
            grid: Grid::default(),
            monster_grid: Grid::default(),
            ground: GroundIndex::default(),
            npcs: BTreeMap::new(),
            monsters: BTreeMap::new(),
            watched: BTreeMap::new(),
            summons: BTreeMap::new(),
            walking: BTreeSet::new(),
            observers: BTreeMap::new(),
            due: BTreeSet::new(),
            visibility_update,
            walk_arrival_margin: Duration::ZERO,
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
        let visible = !player.is_hidden();
        self.players.insert(id, player);
        self.grid.insert(cell, id);
        if visible {
            for observer in self.nearby_players(id, cell) {
                self.admit_player(observer, id, facts);
            }
        }
        self.refresh_view(id, None, facts);
    }

    fn leave(&mut self, id: PlayerId, local: Option<Cell>, facts: &mut Vec<Fact>) -> Option<Player> {
        let mut player = self.players.remove(id)?;
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, id));
        }
        self.grid.remove(player.cell, id);
        self.release_view(id, &mut player, local, facts);
        for observer in self.nearby_players(id, player.cell) {
            if !self.players[observer].view.contains(Subject::Player(id)) {
                continue;
            }
            // A relocation resets the sprite, but an observer of both cells keeps the slot.
            if local.is_some_and(|at| self.players[observer].cell.within(at, self.rules.view_cells)) {
                facts.push(Fact::Disappeared {
                    to: observer,
                    who: vec![id],
                });
            } else {
                self.refresh_view(observer, None, facts);
            }
        }
        Some(player)
    }

    fn walk(&mut self, id: PlayerId, path: Path, (received, now): (Duration, Duration), facts: &mut Vec<Fact>) {
        if !self.players.contains_key(id) {
            return;
        }
        self.advance(now, facts);
        let player = &mut self.players[id];
        let cell = player.cell;
        let facing = path.facing;
        let timing = (received.min(now), now, self.walk_arrival_margin);
        let Some((origin, walk)) = player
            .walk_control
            .replan((path, cell), &player.walk, &self.rules, timing)
        else {
            self.refuse_walk(id, facts);
            return;
        };
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, id));
        }
        if let Some(due) = walk.due() {
            player.walk_control.begin(now, cell != origin);
            self.due.insert((due, id));
        }
        let target = walk.target().unwrap_or(origin);
        player.walk = walk;
        player.facing = facing;
        if cell != origin {
            self.move_cell(id, cell, origin);
            self.update_visibility(&[(id, cell)], BTreeSet::new(), facts);
        }
        for to in std::iter::once(id).chain(self.player_observers(id, origin)) {
            facts.push(Fact::Walking {
                to,
                who: id,
                target,
                facing,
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
        for to in self.player_observers(id, cell) {
            facts.push(Fact::Turned { to, who: id, facing });
        }
    }

    fn refuse_walk(&mut self, id: PlayerId, facts: &mut Vec<Fact>) {
        let player = &mut self.players[id];
        player.walk_control.refusals = player.walk_control.refusals.saturating_add(1);
        facts.push(Fact::WalkRefused {
            player: id,
            at: player.cell,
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
        for to in self.player_observers(id, cell) {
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
                self.update_visibility(&[(id, from)], BTreeSet::new(), facts);
            }
        }
    }

    fn advance_together(&mut self, deadline: Duration, facts: &mut Vec<Fact>) {
        let moved = self.take_steps(deadline);
        self.update_visibility(&moved, BTreeSet::new(), facts);
    }

    /// Takes every player step due at `deadline`, leaving their views to the caller.
    fn take_steps(&mut self, deadline: Duration) -> Vec<(PlayerId, Cell)> {
        let mut moved = Vec::new();
        while let Some(&(due, id)) = self.due.first().filter(|(due, _)| *due == deadline) {
            if let Some(from) = self.step(due, id) {
                moved.push((id, from));
            }
        }

        // The scheduler orders a deadline by player, including repeated steps at zero step time.
        moved.dedup_by_key(|(id, _)| *id);
        moved
    }

    fn step(&mut self, due: Duration, id: PlayerId) -> Option<Cell> {
        self.due.remove(&(due, id));
        let player = self.players.get_mut(id)?;
        let step = player.walk.take_step()?;
        let from = player.cell;
        player.walk_control.stepped(from, due);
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

    /// Refreshes the views of the walkers, their neighbors and the players already `affected`.
    fn update_visibility(
        &mut self,
        moved: &[(PlayerId, Cell)],
        mut affected: BTreeSet<PlayerId>,
        facts: &mut Vec<Fact>,
    ) {
        let radius = self.rules.view_cells;
        for &(id, from) in moved {
            let to = self.players[id].cell;
            let distance = from.x.abs_diff(to.x).max(from.y.abs_diff(to.y));
            self.report_range_loss(id, from, to, facts);

            // Other movers already refresh their views at this deadline.
            affected.extend(
                self.grid
                    .near_boundary(from, radius, distance)
                    .filter_map(|(other, at)| (from.within(at, radius) != to.within(at, radius)).then_some(other)),
            );
        }
        let observers = affected
            .into_iter()
            .filter(|id| moved.binary_search_by_key(id, |step| step.0).is_err());
        self.refresh_movement(observers, moved, facts);
    }

    fn report_range_loss(&self, player: PlayerId, from: Cell, to: Cell, facts: &mut Vec<Fact>) {
        let keys: Vec<_> = self
            .npcs
            .iter()
            .filter_map(|(&key, &(cell, range))| (cell.within(from, range) && !cell.within(to, range)).then_some(key))
            .collect();
        if !keys.is_empty() {
            facts.push(Fact::NpcRangeLost { to: player, keys });
        }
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
}

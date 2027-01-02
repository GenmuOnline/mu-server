use std::collections::BTreeSet;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::time::Duration;

use slotmap::new_key_type;
use thiserror::Error;

use super::hunting::Hunt;
use super::summons::Summoning;
use super::wandering::Routine;
use super::{Map, MapNumber, World};
use crate::monster::{Contributions, Life};
use crate::{Ailments, Cell, Defender, Dice, MonsterKind, Resistances, Spawn, Terrain};

/// Object numbers from 4800 on belong to players.
pub(super) const LAST_OBJECT: u16 = 4799;

new_key_type! {
    /// Identifies an installed monster.
    pub struct MonsterId;
}

/// The public state of a monster in view.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterSighting {
    /// The monster's identity.
    pub monster: MonsterId,
    /// Object number on the wire.
    pub index: u16,
    /// Client monster type.
    pub number: u16,
    /// Current position.
    pub cell: Cell,
    /// End of the current walk, or the current position when standing.
    pub target: Cell,
    /// The configured byte, which may lie outside the eight directions, until a route turns it.
    pub facing: u8,
    /// Set only in the appearance that announces a return to life; views never keep it.
    pub newborn: bool,
}

/// A monster that found no cell to be born on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct OmittedBirth {
    /// Position of its spawn in the catalog, from 1.
    pub row: usize,
    /// Position of the monster within its spawn, from 1.
    pub ordinal: u16,
}

/// The monster configuration could not be installed.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum SpawnError {
    /// Players are already in the world.
    #[error("monsters cannot be installed while players are in the world")]
    OccupiedWorld,
    /// Two species share a key.
    #[error("monster key {0:?} is repeated")]
    DuplicateMonster(String),
    /// Two spawns share a key.
    #[error("spawn key {0:?} is repeated")]
    DuplicateZone(String),
    /// A spawn names a species that is not in the catalog.
    #[error("spawn row {row} names unknown monster {monster:?}")]
    UnknownMonster {
        /// Position of the spawn, from 1.
        row: usize,
        /// Missing species key.
        monster: String,
    },
    /// A spawn lies on a map the world does not have.
    #[error("spawn row {row} is on unknown map {map:?}")]
    UnknownMap {
        /// Position of the spawn, from 1.
        row: usize,
        /// Missing map.
        map: MapNumber,
    },
    /// NPCs and monsters do not fit in the object numbers below the players.
    #[error("{0} NPCs and monsters exceed the 4799 object numbers")]
    TooManyObjects(usize),
}

pub(super) struct Monster {
    pub(super) map: MapNumber,
    pub(super) index: u16,
    pub(super) number: u16,
    /// Level of the species in the boot catalog.
    pub(super) level: u16,
    pub(super) life: Life,
    pub(super) defender: Defender,
    // Only the wear of a staff reads it.
    pub(super) magic_defense: u32,
    pub(super) respawn: Duration,
    /// The spawn it returns to, shared by all its monsters.
    pub(super) spawn: Arc<Spawn>,
    ordinal: u16,
    pub(super) routine: Routine,
    /// Direction byte kept while dead.
    pub(super) facing: u8,
    pub(super) contributions: Contributions,
    pub(super) hunt: Hunt,
}

pub(super) struct Birth<'a> {
    pub(super) spawn: &'a Arc<Spawn>,
    pub(super) kind: &'a Arc<MonsterKind>,
    pub(super) ordinal: u16,
    pub(super) index: u16,
    pub(super) facing: u8,
}

impl World {
    /// The species of an installed monster, alive or dead.
    pub fn monster_kind(&self, monster: MonsterId) -> Option<&MonsterKind> {
        Some(self.monsters.get(monster)?.hunt.kind())
    }

    /// Replaces the monsters of an empty world and returns omitted births, whose object numbers stay unused.
    pub fn set_monsters(
        &mut self,
        kinds: &[MonsterKind],
        spawns: &[Spawn],
        dice: &mut dyn Dice,
        limits: crate::MonsterLimits,
    ) -> Result<Vec<OmittedBirth>, SpawnError> {
        let rows = self.checked_rows(kinds, spawns)?;
        self.monster_limits = Some(limits);
        self.monsters.clear();
        self.respawns.clear();
        self.reflections.clear();
        for map in self.maps.values_mut() {
            map.monsters.clear();
            map.summons.clear();
            map.walking.clear();
            map.enforcement.quarries.clear();
            map.monster_grid = crate::view::Grid::default();
        }

        let births: usize = spawns.iter().map(|spawn| usize::from(spawn.count.get())).sum();
        self.summoning = Summoning::new(kinds, self.npcs.len().saturating_add(births));
        let mut omitted = Vec::new();
        // The capacity check keeps every object number within u16.
        let mut indexes = (1_u16..).skip(self.npcs.len());
        for (row, (spawn, kind)) in (1..).zip(rows) {
            let facings: Vec<u8> = spawn.birth_facings(dice).collect();
            let spawn = Arc::new(spawn.clone());
            let kind = Arc::new(kind.clone());
            for ((ordinal, facing), index) in (1..).zip(facings).zip(indexes.by_ref()) {
                let birth = Birth {
                    spawn: &spawn,
                    kind: &kind,
                    ordinal,
                    index,
                    facing,
                };
                let born = self.give_birth(birth, dice, limits.birth_attempts);
                omitted.extend((!born).then_some(OmittedBirth { row, ordinal }));
            }
        }
        Ok(omitted)
    }

    /// Maximum life the monster was born with.
    pub fn monster_life(&self, monster: MonsterId) -> Option<NonZeroU32> {
        Some(self.monsters.get(monster)?.life.max())
    }

    /// The key of the monster's spawn, if it has one, and the monster's position within it, from 1.
    pub fn monster_zone(&self, monster: MonsterId) -> Option<(Option<&str>, u16)> {
        let monster = self.monsters.get(monster)?;
        Some((monster.spawn.id.as_deref(), monster.ordinal))
    }

    fn checked_rows<'a>(
        &self,
        kinds: &'a [MonsterKind],
        spawns: &'a [Spawn],
    ) -> Result<Vec<(&'a Spawn, &'a MonsterKind)>, SpawnError> {
        if !self.player_maps.is_empty() {
            return Err(SpawnError::OccupiedWorld);
        }
        let mut keys = BTreeSet::new();
        if let Some(kind) = kinds.iter().find(|kind| !keys.insert(kind.key.as_str())) {
            return Err(SpawnError::DuplicateMonster(kind.key.clone()));
        }
        let mut zones = BTreeSet::new();
        if let Some(zone) = spawns
            .iter()
            .filter_map(|spawn| spawn.id.as_ref())
            .find(|id| !zones.insert(id.as_str()))
        {
            return Err(SpawnError::DuplicateZone(zone.clone()));
        }
        let births: usize = spawns.iter().map(|spawn| usize::from(spawn.count.get())).sum();
        let objects = self.npcs.len() + births;
        if objects > usize::from(LAST_OBJECT) {
            return Err(SpawnError::TooManyObjects(objects));
        }
        (1..)
            .zip(spawns)
            .map(|(row, spawn)| self.checked_row(row, spawn, kinds))
            .collect()
    }

    fn checked_row<'a>(
        &self,
        row: usize,
        spawn: &'a Spawn,
        kinds: &'a [MonsterKind],
    ) -> Result<(&'a Spawn, &'a MonsterKind), SpawnError> {
        let Some(kind) = kinds.iter().find(|kind| kind.key == spawn.monster) else {
            let monster = spawn.monster.clone();
            return Err(SpawnError::UnknownMonster { row, monster });
        };
        if !self.maps.contains_key(&spawn.map) {
            return Err(SpawnError::UnknownMap { row, map: spawn.map });
        }
        Ok((spawn, kind))
    }

    fn give_birth(&mut self, birth: Birth<'_>, dice: &mut dyn Dice, attempts: NonZeroU16) -> bool {
        let Some(map) = self.maps.get(&birth.spawn.map) else {
            return false;
        };
        let Some(cell) = birth_cell(birth.spawn, &map.rules.terrain, attempts, dice) else {
            return false;
        };
        self.install(birth, cell);
        true
    }

    /// Stands a new monster on its cell; showing it is up to the caller.
    pub(super) fn install(&mut self, birth: Birth<'_>, cell: Cell) -> MonsterId {
        let monster = self.monsters.insert(Monster {
            map: birth.spawn.map,
            index: birth.index,
            number: birth.kind.number,
            level: birth.kind.level,
            life: Life::full(birth.spawn.life(birth.kind)),
            defender: defender(birth.kind),
            magic_defense: birth.kind.magic_defense,
            respawn: birth.spawn.respawn(birth.kind),
            spawn: Arc::clone(birth.spawn),
            ordinal: birth.ordinal,
            routine: Routine::new(birth.spawn, birth.kind, cell),
            facing: birth.facing,
            contributions: Contributions::default(),
            hunt: Hunt::new(Arc::clone(birth.kind), self.engagement),
        });
        if let Some(map) = self.maps.get_mut(&birth.spawn.map) {
            map.place_monster(MonsterSighting {
                monster,
                index: birth.index,
                number: birth.kind.number,
                cell,
                target: cell,
                facing: birth.facing,
                newborn: false,
            });
        }
        monster
    }
}

impl Map {
    pub(super) fn place_monster(&mut self, sighting: MonsterSighting) {
        self.monster_grid.insert(sighting.cell, sighting.index);
        self.monsters.insert(sighting.index, sighting);
    }
}

fn defender(kind: &MonsterKind) -> Defender {
    // The catalog order is ice, poison, lightning and fire.
    let [ice, poison, ..] = kind.resistances;
    Defender {
        evasion: kind.evasion,
        defense: kind.defense,
        resistances: Resistances { ice, poison },
        running: Ailments::default(),
    }
}

/// A point is tried once without rolling. An area rolls both axes for every attempt.
pub(super) fn birth_cell(spawn: &Spawn, terrain: &Terrain, attempts: NonZeroU16, dice: &mut dyn Dice) -> Option<Cell> {
    if spawn.start == spawn.end {
        return Some(spawn.start).filter(|&cell| terrain.can_spawn(cell));
    }
    std::iter::repeat_with(|| Cell {
        x: roll_axis(spawn.start.x, spawn.end.x, dice),
        y: roll_axis(spawn.start.y, spawn.end.y, dice),
    })
    .take(usize::from(attempts.get()))
    .find(|&cell| terrain.can_spawn(cell))
}

fn roll_axis(start: u8, end: u8, dice: &mut dyn Dice) -> u8 {
    let sides = NonZeroU32::MIN.saturating_add(u32::from(start.abs_diff(end)));
    // A roll over at most 256 sides lives entirely in the low byte.
    start.min(end) + dice.roll(sides).to_le_bytes()[0]
}

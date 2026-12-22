use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use crate::{Cell, Dice, MapNumber};

const ROLLED_FACING: u8 = 0xFF;
const DIRECTIONS: NonZeroU32 = NonZeroU32::MIN.saturating_add(7);

/// Species attribute used for reactions and fleeing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Attribute(pub u8);

/// The catalog values shared by every monster of one species.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MonsterKind {
    /// Stable generation key.
    pub key: String,
    /// Client monster type.
    pub number: u16,
    /// Species attribute.
    pub attribute: Attribute,
    /// Monster level.
    pub level: u16,
    /// Maximum life.
    pub life: NonZeroU32,
    /// Lowest physical damage.
    pub min_damage: u32,
    /// Highest physical damage.
    pub max_damage: u32,
    /// Physical defense.
    pub defense: u32,
    /// Magic defense.
    pub magic_defense: u32,
    /// Attack success rate.
    pub accuracy: u32,
    /// Block success rate.
    pub evasion: u32,
    /// Cells a single wandering decision may cover per axis.
    pub move_range: u8,
    /// Attack mode used to select a skill and determine its reach.
    pub attack_type: u16,
    /// Cells an attack reaches.
    pub attack_range: u8,
    /// Cells at which a target is noticed.
    pub view_range: u8,
    /// Time between two steps.
    pub move_interval: Duration,
    /// Time between two attacks.
    pub attack_interval: Duration,
    /// Time a dead monster waits to reappear.
    pub respawn: Duration,
    /// Divisor of the item drop chance.
    pub item_rate: NonZeroU32,
    /// Divisor of the Zen drop chance.
    pub money_rate: NonZeroU32,
    /// Highest item level it drops.
    pub max_item_level: u8,
    /// Skill it casts, zero for none.
    pub skill: u16,
    /// Resistances in catalog order.
    pub resistances: [u8; 4],
}

/// The direction byte monsters of a spawn are born with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpawnFacing {
    /// Each birth rolls one of the eight directions.
    Rolled,
    /// Every birth keeps this byte, even outside the eight directions.
    Fixed(u8),
}

impl From<u8> for SpawnFacing {
    fn from(byte: u8) -> Self {
        if byte == ROLLED_FACING {
            Self::Rolled
        } else {
            Self::Fixed(byte)
        }
    }
}

/// Monsters of one species born in a cell or an area.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spawn {
    /// Key of the species.
    pub monster: String,
    /// Map containing the area.
    pub map: MapNumber,
    /// First corner of the area.
    pub start: Cell,
    /// Exclusive opposite corner; an axis that does not exceed `start` covers only `start`.
    pub end: Cell,
    /// How far from its birthplace a monster wanders.
    pub distance: u8,
    /// Direction byte at birth.
    pub facing: SpawnFacing,
    /// Number of monsters.
    pub count: NonZeroU16,
}

impl Spawn {
    /// Every cell a birth can be placed on, before looking at the terrain.
    pub fn birth_cells(&self) -> impl Iterator<Item = Cell> + use<> {
        let columns = axis(self.start.x, self.end.x);
        axis(self.start.y, self.end.y).flat_map(move |y| columns.clone().map(move |x| Cell { x, y }))
    }

    /// The direction byte of each monster, rolling once per monster only for rolled facings.
    pub fn birth_facings(&self, dice: &mut dyn Dice) -> impl Iterator<Item = u8> {
        (0..self.count.get()).map(move |_| match self.facing {
            // A roll below eight lives entirely in the low byte.
            SpawnFacing::Rolled => dice.roll(DIRECTIONS).to_le_bytes()[0],
            SpawnFacing::Fixed(byte) => byte,
        })
    }
}

fn axis(start: u8, end: u8) -> std::ops::RangeInclusive<u8> {
    start..=start.max(end.saturating_sub(1))
}

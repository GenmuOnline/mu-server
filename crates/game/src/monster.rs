mod contributions;
mod life;

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use crate::{Cell, Dice, MapNumber};

pub(crate) mod behavior;
pub mod path;

pub(crate) use behavior::within_leash;
pub use behavior::{Emotion, MonsterRules, SummonRules, accepts_destination};
pub use contributions::Contribution;
pub(crate) use contributions::{Contributions, Moment};
pub(crate) use life::Life;
pub use life::LifecycleRules;

/// The attribute a summoned monster takes, whatever its species has.
pub(crate) const SUMMON: Attribute = Attribute(100);

const ROLLED_FACING: u8 = 0xFF;
const DIRECTIONS: NonZeroU32 = NonZeroU32::MIN.saturating_add(7);

/// Species attribute used for reactions and fleeing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Attribute(pub u8);

/// Bounds on the search for a birth cell and the messages of a monster life.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterLimits {
    /// Most pairs of coordinates tried at a birth or respawn in an area.
    pub birth_attempts: NonZeroU16,
    /// Most delayed reactions and interruptions held by a monster.
    pub pending_messages: NonZeroU8,
}

impl Default for MonsterLimits {
    fn default() -> Self {
        Self {
            birth_attempts: NonZeroU16::MIN.saturating_add(99),
            pending_messages: NonZeroU8::MIN.saturating_add(9),
        }
    }
}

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
pub struct SpawnFacing(u8);

impl From<u8> for SpawnFacing {
    fn from(byte: u8) -> Self {
        Self(byte)
    }
}

impl SpawnFacing {
    /// A fixed spawn keeps the original byte, even outside the eight movement directions.
    pub fn fixed(self) -> Option<u8> {
        (self.0 != ROLLED_FACING).then_some(self.0)
    }
}

/// Monsters of one species born in a cell or an area.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Spawn {
    /// Stable key of this spawn, if it was given one.
    pub id: Option<String>,
    /// Key of the species.
    pub monster: String,
    /// Map containing the area.
    pub map: MapNumber,
    /// First corner of the area.
    pub start: Cell,
    /// Inclusive opposite corner, which may be lower than `start` on either axis.
    pub end: Cell,
    /// How far from its birthplace a monster wanders.
    pub distance: u8,
    /// Direction byte at birth.
    pub facing: SpawnFacing,
    /// Number of monsters.
    pub count: NonZeroU16,
    /// Maximum life in this spawn, replacing the species value.
    pub life: Option<NonZeroU32>,
    /// Time to reappear in this spawn, replacing the species value.
    pub respawn: Option<Duration>,
}

impl Spawn {
    /// Maximum life of the monsters born here; `kind` is the species named by `monster`.
    pub fn life(&self, kind: &MonsterKind) -> NonZeroU32 {
        self.life.unwrap_or(kind.life)
    }

    /// Time a monster born here waits to reappear; `kind` is the species named by `monster`.
    pub fn respawn(&self, kind: &MonsterKind) -> Duration {
        self.respawn.unwrap_or(kind.respawn)
    }

    /// Every cell a birth can be placed on, before looking at the terrain.
    pub fn birth_cells(&self) -> impl Iterator<Item = Cell> + use<> {
        let columns = axis(self.start.x, self.end.x);
        axis(self.start.y, self.end.y).flat_map(move |y| columns.clone().map(move |x| Cell { x, y }))
    }

    /// The direction byte of each monster, rolling once per monster only for rolled facings.
    pub fn birth_facings(&self, dice: &mut dyn Dice) -> impl Iterator<Item = u8> {
        (0..self.count.get()).map(move |_| match self.facing.fixed() {
            // A roll below eight lives entirely in the low byte.
            None => dice.roll(DIRECTIONS).to_le_bytes()[0],
            Some(byte) => byte,
        })
    }
}

fn axis(start: u8, end: u8) -> std::ops::RangeInclusive<u8> {
    start.min(end)..=start.max(end)
}

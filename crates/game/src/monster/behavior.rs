//! What an idle monster decides to do.

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use crate::{Attribute, Cell, Dice, Terrain};

const NEVER_ACTS: Attribute = Attribute(0);
const SUMMON: Attribute = Attribute(100);

/// The pulses and limits a world's monsters wander with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterRules {
    /// Time between two chances to decide.
    pub decision: Duration,
    /// Time between two checks of the walks in progress.
    pub path_step: Duration,
    /// Most cells a route may hold, counting both ends.
    pub path_nodes: u8,
    /// Most times a route search may step back out of a dead end.
    pub path_retreats: u8,
    /// Wait after resting or choosing a destination.
    pub rest: Duration,
    /// Wait after finding no acceptable destination.
    pub stuck_rest: Duration,
    /// Destinations drawn before giving up.
    pub destination_attempts: NonZeroU8,
    /// How long a diagonal step takes, as a percentage of a straight one.
    pub diagonal_percent: NonZeroU16,
}

/// Whether a monster is still tied to its birthplace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Emotion {
    /// Stays within its spawn distance.
    Calm,
    /// Ignores the spawn distance.
    Provoked,
}

/// Whether a monster born at `birthplace` with a spawn `distance` may head for `cell`.
pub fn accepts_destination(terrain: &Terrain, birthplace: Cell, distance: u8, cell: Cell, emotion: Emotion) -> bool {
    // A truncated square root is within the limit while the square stays below the next one.
    let reach = u32::from(distance) + 1;
    let near = distance > 0 && birthplace.distance_squared(cell) < reach * reach;
    (near || emotion == Emotion::Provoked) && terrain.is_open(cell)
}

/// The values that bound where an idle monster goes.
pub(crate) struct Roaming {
    pub(crate) attribute: Attribute,
    pub(crate) birthplace: Cell,
    pub(crate) distance: u8,
    pub(crate) move_range: u8,
}

/// What an idle monster chose.
pub(crate) enum Idle {
    Rest,
    /// It does not act or cannot move, so its previous wait stands.
    Immobile,
    NowhereToGo,
    Head(Cell),
}

pub(crate) fn idle(roaming: &Roaming, at: Cell, terrain: &Terrain, attempts: NonZeroU8, dice: &mut dyn Dice) -> Idle {
    if roaming.attribute == NEVER_ACTS {
        return Idle::Immobile;
    }
    let rest = dice.roll(NonZeroU32::MIN.saturating_add(1)) == 0;
    // The original sends a summon only after its owner, and no monster has one yet.
    if roaming.attribute == SUMMON {
        return Idle::Immobile;
    }
    if rest {
        return Idle::Rest;
    }
    if roaming.move_range == 0 {
        return Idle::Immobile;
    }
    let range = roaming.move_range;
    let sides = NonZeroU32::MIN.saturating_add(u32::from(range) * 2);
    // The original keeps the low byte, so an offset past the edge of the map wraps around.
    let mut axis = |from: u8| from.wrapping_add(dice.roll(sides).to_le_bytes()[0]).wrapping_sub(range);
    std::iter::repeat_with(|| Cell {
        x: axis(at.x),
        y: axis(at.y),
    })
    .take(attempts.get().into())
    .find(|&cell| accepts_destination(terrain, roaming.birthplace, roaming.distance, cell, Emotion::Calm))
    .map_or(Idle::NowhereToGo, Idle::Head)
}

//! What an idle monster decides to do.

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use crate::monster::SUMMON;
use crate::{Attribute, Cell, Dice, Terrain};

const NEVER_ACTS: Attribute = Attribute(0);

/// The pulses and limits a world's monsters wander with.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MonsterRules {
    /// Whether a visible game master is eligible as ordinary prey.
    pub hunt_game_masters: bool,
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
    /// Wait after setting off towards a quarry.
    pub chase: Duration,
    /// Wait when the way to a quarry is blocked.
    pub blocked: Duration,
    /// Wait after running from an attacker.
    pub flee: Duration,
    /// Delay between a hit and the monster's answer to it.
    pub reaction: Duration,
    /// How long after a monster blow its reflected damage is due.
    pub reflect_delay: Duration,
    /// How a summon keeps by its owner.
    pub summon: SummonRules,
}

/// The distances and waits of a summon, the same for every species.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SummonRules {
    /// A summon farther than this from its owner is brought back.
    pub leash_cells: NonZeroU8,
    /// Roaming range it arrives with, in place of its species'.
    pub roam_cells: NonZeroU8,
    /// Time of one step, in place of its species'.
    pub step: Duration,
    /// Wait between an idle summon's steps after its owner.
    pub follow_wait: Duration,
}

/// Whether a monster is still tied to its birthplace.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Emotion {
    /// Stays within its spawn distance.
    Calm,
    /// Ignores the spawn distance.
    Provoked,
}

/// Whether `cell` is as close to `birthplace` as the spawn lets a calm monster go.
pub(crate) fn within_leash(birthplace: Cell, distance: u8, cell: Cell) -> bool {
    // A truncated square root is within the limit while the square stays below the next one.
    let reach = u32::from(distance) + 1;
    distance > 0 && birthplace.distance_squared(cell) < reach * reach
}

/// Whether a monster born at `birthplace` with a spawn `distance` may head for `cell`.
pub fn accepts_destination(terrain: &Terrain, birthplace: Cell, distance: u8, cell: Cell, emotion: Emotion) -> bool {
    let near = within_leash(birthplace, distance, cell);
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

pub(crate) fn idle(
    roaming: &Roaming,
    at: Cell,
    terrain: &Terrain,
    (attempts, rest_one_in): (NonZeroU8, NonZeroU32),
    dice: &mut dyn Dice,
) -> Idle {
    if roaming.attribute == NEVER_ACTS {
        return Idle::Immobile;
    }
    let rest = dice.roll(rest_one_in) == 0;
    // The original sends a summon only after its owner, and a monster of the map has none.
    if roaming.attribute == SUMMON {
        return Idle::Immobile;
    }
    if rest {
        return Idle::Rest;
    }
    if roaming.move_range == 0 {
        return Idle::Immobile;
    }
    let draw = Draw {
        emotion: Emotion::Calm,
        attempts,
    };
    wander(roaming, at, terrain, draw, dice)
}

/// How a destination is drawn.
pub(crate) struct Draw {
    pub(crate) emotion: Emotion,
    pub(crate) attempts: NonZeroU8,
}

/// Draws a destination without the rest toss, as a monster that found no way to its quarry does.
pub(crate) fn wander(roaming: &Roaming, at: Cell, terrain: &Terrain, draw: Draw, dice: &mut dyn Dice) -> Idle {
    let range = roaming.move_range;
    let sides = NonZeroU32::MIN.saturating_add(u32::from(range) * 2);
    // The original keeps the low byte, so an offset past the edge of the map wraps around.
    let mut axis = |from: u8| from.wrapping_add(dice.roll(sides).to_le_bytes()[0]).wrapping_sub(range);
    std::iter::repeat_with(|| Cell {
        x: axis(at.x),
        y: axis(at.y),
    })
    .take(draw.attempts.get().into())
    .find(|&cell| accepts_destination(terrain, roaming.birthplace, roaming.distance, cell, draw.emotion))
    .map_or(Idle::NowhereToGo, Idle::Head)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Script(std::vec::IntoIter<u32>);

    impl Dice for Script {
        fn roll(&mut self, sides: NonZeroU32) -> u32 {
            self.0.next().expect("unscripted roll") % sides
        }
    }

    #[test]
    fn a_detour_draws_its_destination_without_tossing_for_rest() {
        let roaming = Roaming {
            attribute: Attribute(2),
            birthplace: Cell { x: 180, y: 127 },
            distance: 5,
            move_range: 3,
        };
        let terrain = Terrain::new(Box::new([0; 65_536]));
        let mut dice = Script(vec![0, 3].into_iter());

        let draw = Draw {
            emotion: Emotion::Provoked,
            attempts: NonZeroU8::MIN,
        };

        let chosen = wander(&roaming, roaming.birthplace, &terrain, draw, &mut dice);

        assert!(matches!(chosen, Idle::Head(Cell { x: 177, y: 127 })));
    }
}

//! Where a monster heads when chasing or fleeing; the route there is the walker's business.

use super::{Candidate, Hunter, Standing, reach, sight};
use crate::monster::within_leash;
use crate::path::DIRECTIONS;
use crate::{Cell, Emotion, Terrain, accepts_destination};

// Cells backed away, for each axis, when fleeing.
const RETREAT: u8 = 3;
// The eighth neighbor of the quarry is never tried.
const NEIGHBORS_TRIED: usize = 7;
/// The cell to walk to so as to have the quarry within reach, if the monster may go there.
pub(super) fn goal(hunter: &Hunter<'_>, terrain: &Terrain, quarry: Candidate, emotion: Emotion) -> Option<Cell> {
    if quarry.standing == Standing::Teleporting {
        return None;
    }
    let short = short_of(quarry.cell, hunter.cell, reach(hunter.kind));
    if terrain.can_walk(short) && !terrain.is_reserved(short) {
        // The original measures the leash to the quarry here, not to the cell chosen.
        let leashed =
            emotion == Emotion::Provoked || within_leash(hunter.birthplace, hunter.spawn_distance, quarry.cell);
        return (terrain.is_open(short) && leashed).then_some(short);
    }
    beside(hunter, terrain, short, quarry.cell, emotion)
}

/// Where a summon heads to stay by its owner, who may stand on safe ground.
pub(crate) fn heel(hunter: &Hunter<'_>, terrain: &Terrain, owner: Cell) -> Option<Cell> {
    let short = short_of(owner, hunter.cell, reach(hunter.kind));
    if terrain.can_walk(short) && !terrain.is_reserved(short) {
        return Some(short);
    }
    beside(hunter, terrain, short, owner, Emotion::Provoked)
}

/// The cell `range` short of the quarry on each axis where the two differ.
fn short_of(quarry: Cell, monster: Cell, range: u8) -> Cell {
    let axis = |quarry: u8, monster: u8| match monster.cmp(&quarry) {
        std::cmp::Ordering::Less => quarry.saturating_sub(range),
        std::cmp::Ordering::Equal => quarry,
        std::cmp::Ordering::Greater => quarry.saturating_add(range),
    };
    Cell {
        x: axis(quarry.x, monster.x),
        y: axis(quarry.y, monster.y),
    }
}

/// Neighbors of the quarry, starting on the side that looks from the blocked cell toward it.
fn beside(hunter: &Hunter<'_>, terrain: &Terrain, blocked: Cell, quarry: Cell, emotion: Emotion) -> Option<Cell> {
    let toward = Cell {
        x: sight::toward(blocked.x, quarry.x),
        y: sight::toward(blocked.y, quarry.y),
    };
    let first = DIRECTIONS.iter().position(|&side| blocked.step(side) == Some(toward))?;
    DIRECTIONS
        .iter()
        .cycle()
        .skip(first)
        .take(NEIGHBORS_TRIED)
        .filter_map(|&side| quarry.step(side))
        .find(|&cell| accepts_destination(terrain, hunter.birthplace, hunter.spawn_distance, cell, emotion))
}

/// Three cells the other way from the quarry, counted from where the monster was last headed.
pub(super) fn retreat(hunter: &Hunter<'_>, quarry: Cell) -> Cell {
    let axis = |destination: u8, monster: u8, quarry: u8| match quarry.cmp(&monster) {
        std::cmp::Ordering::Less => destination.saturating_add(RETREAT),
        std::cmp::Ordering::Equal => destination,
        std::cmp::Ordering::Greater => destination.saturating_sub(RETREAT),
    };
    Cell {
        x: axis(hunter.destination.x, hunter.cell.x, quarry.x),
        y: axis(hunter.destination.y, hunter.cell.y, quarry.y),
    }
}

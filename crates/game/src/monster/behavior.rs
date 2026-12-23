//! What an idle monster decides to do.

use crate::{Cell, Terrain};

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

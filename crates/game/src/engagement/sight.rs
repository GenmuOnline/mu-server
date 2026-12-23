//! Distances and straight lines, as monsters measure them.

use crate::{Cell, Terrain};

/// Straight-line distance, truncated.
pub(super) fn distance(from: Cell, to: Cell) -> u32 {
    from.distance_squared(to).isqrt()
}

/// Whether a hit or a chase may cross from one cell to the other.
pub(super) fn no_wall(terrain: &Terrain, from: Cell, to: Cell) -> bool {
    line(from, to).all(|cell| !terrain.is_wall(cell))
}

/// The stricter rule for turning on a distant attacker, which fixed blocked cells also stop.
pub(super) fn no_obstacle(terrain: &Terrain, from: Cell, to: Cell) -> bool {
    line(from, to).all(|cell| !terrain.is_wall(cell) && !terrain.is_reserved(cell))
}

/// Cells of the original line, both ends included; it differs from the walker's segment.
fn line(from: Cell, to: Cell) -> impl Iterator<Item = Cell> {
    let across = i32::from(from.x.abs_diff(to.x));
    let down = i32::from(from.y.abs_diff(to.y));
    let wide = across >= down;
    let (major, minor) = if wide { (across, down) } else { (down, across) };
    let mut cell = from;
    let mut error = 0;
    std::iter::once(from).chain((0..major).map(move |_| {
        error += minor;
        let drift = error > major / 2;
        if drift {
            error -= major;
        }
        if wide || drift {
            cell.x = toward(cell.x, to.x);
        }
        if !wide || drift {
            cell.y = toward(cell.y, to.y);
        }
        cell
    }))
}

/// One cell closer on an axis.
pub(super) fn toward(value: u8, target: u8) -> u8 {
    match value.cmp(&target) {
        std::cmp::Ordering::Less => value + 1,
        std::cmp::Ordering::Equal => value,
        std::cmp::Ordering::Greater => value - 1,
    }
}

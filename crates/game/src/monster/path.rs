//! The greedy walker monsters use to cross fixed terrain.

use std::collections::BTreeSet;

use crate::{Cell, Direction, Path, Terrain};

pub(crate) const DIRECTIONS: [Direction; 8] = [
    Direction::NorthWest,
    Direction::North,
    Direction::NorthEast,
    Direction::East,
    Direction::SouthEast,
    Direction::South,
    Direction::SouthWest,
    Direction::West,
];

/// What bounds a route search.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    /// Most cells a route may hold, counting both ends.
    pub nodes: u8,
    /// Most times the search may step back out of a dead end.
    pub retreats: u8,
}

/// Whether a route may pass over safe ground.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SafeGround {
    Crossed,
    Avoided,
}

/// A route of at most `limits.nodes` cells, both ends included; it may stop short of `to` where it gets stuck.
pub fn walk(terrain: &Terrain, from: Cell, to: Cell, limits: Limits) -> Option<Path> {
    route(terrain, from, to, limits, SafeGround::Crossed)
}

/// The route of `walk`, with the choice of keeping out of safe ground.
pub(crate) fn route(terrain: &Terrain, from: Cell, to: Cell, limits: Limits, safe: SafeGround) -> Option<Path> {
    let search = |retreats| {
        Search {
            terrain,
            safe,
            to,
            marked: BTreeSet::new(),
            cells: Vec::new(),
            headings: Vec::new(),
        }
        .run(from, limits, retreats)
    };
    let steps = search(true).or_else(|| search(false))?;
    let facing = *steps.last()?;
    Some(Path { from, steps, facing })
}

struct Search<'a> {
    terrain: &'a Terrain,
    safe: SafeGround,
    to: Cell,
    marked: BTreeSet<Cell>,
    /// Cells left behind, one for each heading taken.
    cells: Vec<Cell>,
    headings: Vec<Direction>,
}

impl Search<'_> {
    fn run(mut self, from: Cell, limits: Limits, may_retreat: bool) -> Option<Vec<Direction>> {
        let limit = usize::from(limits.nodes);
        let mut at = from;
        // Only the first step looks all around.
        let mut ahead = None;
        let mut retreats = 0;
        while at != self.to {
            if let Some((direction, cell)) = self.step(at, ahead, may_retreat) {
                ahead = Some(index(direction));
                self.cells.push(at);
                self.headings.push(direction);
                at = cell;
                // The search may hold one cell more than the route it returns.
                (self.cells.len() <= limit).then_some(())?;
            } else if may_retreat {
                // After a failed step the original counts its turns from the one before north west.
                ahead = Some(DIRECTIONS.len() - 1);
                at = self.cells.pop()?;
                self.headings.pop();
                (retreats < limits.retreats).then_some(())?;
                retreats += 1;
            } else {
                break;
            }
        }
        (self.cells.len() < limit).then_some(self.headings)
    }

    /// Picks the next cell, forgetting any loop that led back to `at`.
    fn step(&mut self, at: Cell, ahead: Option<usize>, beside: bool) -> Option<(Direction, Cell)> {
        let best = self.nearest(at, ahead)?;
        let sides: &[usize] = if beside { &[0, 7, 1] } else { &[0] };
        let found = sides.iter().find_map(|&turn| {
            let direction = turned(best, turn);
            Some((direction, self.enter(at.step(direction)?)?))
        });
        match found {
            Some(_) => self.forget_loop(at),
            None => {
                self.marked.insert(at);
            }
        }
        found
    }

    /// The unmarked neighbor closest to the destination, looking ahead first.
    fn nearest(&self, at: Cell, ahead: Option<usize>) -> Option<Direction> {
        let Some(ahead) = ahead else {
            return self.closest(at, DIRECTIONS);
        };
        let turns = |offsets: std::ops::RangeInclusive<usize>| offsets.map(move |turn| DIRECTIONS[(ahead + turn) % 8]);
        self.closest(at, turns(7..=9))
            .or_else(|| self.closest(at, turns(2..=6)))
    }

    fn closest(&self, at: Cell, directions: impl IntoIterator<Item = Direction>) -> Option<Direction> {
        directions
            .into_iter()
            .filter(|&direction| at.step(direction).is_some_and(|cell| !self.marked.contains(&cell)))
            .min_by_key(|&direction| self.distance(at, direction))
    }

    /// Squared distance left after one step, even a step off the map.
    fn distance(&self, at: Cell, direction: Direction) -> i32 {
        let (x, y) = direction.offset();
        let x = i32::from(at.x) + i32::from(x) - i32::from(self.to.x);
        let y = i32::from(at.y) + i32::from(y) - i32::from(self.to.y);
        x * x + y * y
    }

    fn enter(&mut self, cell: Cell) -> Option<Cell> {
        let kept_out = self.safe == SafeGround::Avoided && self.terrain.is_safe(cell);
        if self.terrain.can_be_crossed_by_monsters(cell) && !kept_out && !self.marked.contains(&cell) {
            return Some(cell);
        }
        self.marked.insert(cell);
        None
    }

    fn forget_loop(&mut self, at: Cell) {
        if let Some(index) = self.cells.iter().position(|&cell| cell == at) {
            self.marked.insert(at);
            self.cells.truncate(index);
            self.headings.truncate(index);
        }
    }
}

fn index(direction: Direction) -> usize {
    usize::from(direction.number())
}

fn turned(direction: Direction, turn: usize) -> Direction {
    DIRECTIONS[(index(direction) + turn) % 8]
}

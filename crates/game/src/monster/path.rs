//! The greedy walker monsters use to cross fixed terrain.

use std::collections::BTreeSet;

use crate::{Cell, Direction, Path, Terrain};

const DIRECTIONS: [Direction; 8] = [
    Direction::NorthWest,
    Direction::North,
    Direction::NorthEast,
    Direction::East,
    Direction::SouthEast,
    Direction::South,
    Direction::SouthWest,
    Direction::West,
];
const MAX_RETREATS: usize = 9;
// Squared distances this close to the previous heading keep it, once still far from the end.
const HEADING_SLACK: i32 = 6;
const HEADING_FROM: i32 = 25;

/// A route of at most `limit` cells, counting both ends, or nothing if the walker cannot leave.
///
/// It first backs out of dead ends and, failing that, returns the way up to where it gets stuck.
pub fn walk(terrain: &Terrain, from: Cell, to: Cell, limit: u8) -> Option<Path> {
    let search = |retreats| {
        Search {
            terrain,
            to,
            marked: BTreeSet::new(),
            cells: Vec::new(),
            headings: Vec::new(),
        }
        .run(from, usize::from(limit), retreats)
    };
    let steps = search(true).or_else(|| search(false))?;
    let facing = *steps.last()?;
    Some(Path { from, steps, facing })
}

struct Search<'a> {
    terrain: &'a Terrain,
    to: Cell,
    marked: BTreeSet<Cell>,
    /// Cells left behind, one for each heading taken.
    cells: Vec<Cell>,
    headings: Vec<Direction>,
}

impl Search<'_> {
    fn run(mut self, from: Cell, limit: usize, may_retreat: bool) -> Option<Vec<Direction>> {
        let mut at = from;
        // The original remembers no heading after a failed step, and starts off remembering the first one.
        let mut heading = Some(Direction::NorthWest);
        let mut first = true;
        let mut retreats = 0;
        while at != self.to {
            let next = self.step(at, heading, first, may_retreat);
            first = false;
            heading = next.map(|(direction, _)| direction);
            if let Some((direction, cell)) = next {
                self.cells.push(at);
                self.headings.push(direction);
                at = cell;
                (self.cells.len() < limit).then_some(())?;
            } else if may_retreat {
                at = self.cells.pop()?;
                self.headings.pop();
                (retreats < MAX_RETREATS).then_some(())?;
                retreats += 1;
            } else {
                break;
            }
        }
        (self.cells.len() < limit).then_some(self.headings)
    }

    /// Picks the next cell, forgetting any loop that led back to `at`.
    fn step(&mut self, at: Cell, heading: Option<Direction>, first: bool, beside: bool) -> Option<(Direction, Cell)> {
        let (mut best, distance) = self.nearest(at, heading, first)?;
        if let Some(heading) = heading
            && (self.distance(at, heading) - distance).abs() < HEADING_SLACK
            && distance >= HEADING_FROM
        {
            best = heading;
        }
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

    /// The unmarked neighbor closest to the destination, looking ahead of the heading first.
    fn nearest(&self, at: Cell, heading: Option<Direction>, first: bool) -> Option<(Direction, i32)> {
        if first {
            return self.closest(at, DIRECTIONS);
        }
        // Without a heading the turns count from the one before north west.
        let ahead = heading.map_or(7, index);
        let turns = |offsets: std::ops::RangeInclusive<usize>| offsets.map(move |turn| DIRECTIONS[(ahead + turn) % 8]);
        self.closest(at, turns(7..=9))
            .or_else(|| self.closest(at, turns(2..=6)))
    }

    fn closest(&self, at: Cell, directions: impl IntoIterator<Item = Direction>) -> Option<(Direction, i32)> {
        directions
            .into_iter()
            .filter(|&direction| at.step(direction).is_some_and(|cell| !self.marked.contains(&cell)))
            .map(|direction| (direction, self.distance(at, direction)))
            .min_by_key(|&(_, distance)| distance)
    }

    /// Squared distance left after one step, even a step off the map.
    fn distance(&self, at: Cell, direction: Direction) -> i32 {
        let (x, y) = direction.offset();
        let x = i32::from(at.x) + i32::from(x) - i32::from(self.to.x);
        let y = i32::from(at.y) + i32::from(y) - i32::from(self.to.y);
        x * x + y * y
    }

    fn enter(&mut self, cell: Cell) -> Option<Cell> {
        if self.terrain.can_be_crossed_by_monsters(cell) && !self.marked.contains(&cell) {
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

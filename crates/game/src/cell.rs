/// A cell on a 256 by 256 map.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Cell {
    /// Column, increasing to the east.
    pub x: u8,
    /// Row, increasing to the south.
    pub y: u8,
}

impl Cell {
    pub(crate) fn step(self, direction: Direction) -> Option<Self> {
        let (x, y) = direction.offset();
        Some(Self {
            x: self.x.checked_add_signed(x)?,
            y: self.y.checked_add_signed(y)?,
        })
    }

    pub(crate) fn distance_squared(self, other: Self) -> u32 {
        let x = u32::from(self.x.abs_diff(other.x));
        let y = u32::from(self.y.abs_diff(other.y));
        x * x + y * y
    }

    pub(crate) fn within(self, other: Self, radius: u8) -> bool {
        self.x.abs_diff(other.x) <= radius && self.y.abs_diff(other.y) <= radius
    }

    pub(crate) fn within_distance(self, other: Self, radius: u8) -> bool {
        let radius = u32::from(radius);
        self.distance_squared(other) <= radius * radius
    }

    /// Straight line distance against a reach in tenths of a cell.
    pub(crate) fn within_tenths(self, other: Self, reach: u8) -> bool {
        let reach = u32::from(reach);
        self.distance_squared(other) * 100 <= reach * reach
    }

    pub(crate) fn cells_to(self, end: Self) -> impl Iterator<Item = Self> {
        let mut cell = self;
        let width = u32::from(cell.x.abs_diff(end.x));
        let height = u32::from(cell.y.abs_diff(end.y));
        let mut next_column = height;
        let mut next_row = width;
        std::iter::from_fn(move || {
            if cell == end {
                return None;
            }
            // Compare boundary crossing times on a common integer scale.
            let crossing = next_column.cmp(&next_row);
            if crossing.is_le() {
                cell.x = step_toward(cell.x, end.x);
                next_column += height * 2;
            }
            if crossing.is_ge() {
                cell.y = step_toward(cell.y, end.y);
                next_row += width * 2;
            }
            Some(cell)
        })
    }
}

fn step_toward(value: u8, target: u8) -> u8 {
    match value.cmp(&target) {
        std::cmp::Ordering::Less => value + 1,
        std::cmp::Ordering::Equal => value,
        std::cmp::Ordering::Greater => value - 1,
    }
}

/// A direction of movement or facing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Direction {
    /// Up and left.
    NorthWest = 0,
    /// Up.
    North = 1,
    /// Up and right.
    NorthEast = 2,
    /// Right.
    East = 3,
    /// Down and right.
    SouthEast = 4,
    /// Down.
    South = 5,
    /// Down and left.
    SouthWest = 6,
    /// Left.
    West = 7,
}

impl Direction {
    pub(crate) fn offset(self) -> (i8, i8) {
        match self {
            Self::NorthWest => (-1, -1),
            Self::North => (0, -1),
            Self::NorthEast => (1, -1),
            Self::East => (1, 0),
            Self::SouthEast => (1, 1),
            Self::South => (0, 1),
            Self::SouthWest => (-1, 1),
            Self::West => (-1, 0),
        }
    }

    /// The number the client gives this direction.
    pub(crate) fn number(self) -> u8 {
        match self {
            Self::NorthWest => 0,
            Self::North => 1,
            Self::NorthEast => 2,
            Self::East => 3,
            Self::SouthEast => 4,
            Self::South => 5,
            Self::SouthWest => 6,
            Self::West => 7,
        }
    }
}

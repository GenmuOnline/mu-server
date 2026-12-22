use crate::Cell;

const SAFE: u8 = 0x01;
const WALL_OR_WATER: u8 = 0x04 | 0x08;

/// The fixed terrain attributes for one map.
#[derive(Debug)]
pub struct Terrain {
    cells: Box<[u8; 65_536]>,
}

impl Terrain {
    /// Takes ownership of 256 rows of 256 attribute bytes.
    pub fn new(cells: Box<[u8; 65_536]>) -> Self {
        Self { cells }
    }

    /// Reports whether a cell has neither the wall nor water bit.
    pub fn can_walk(&self, cell: Cell) -> bool {
        self.attribute(cell) & WALL_OR_WATER == 0
    }

    /// The birth search excludes safe zones, walls and water, but permits occupied cells.
    pub fn can_spawn(&self, cell: Cell) -> bool {
        self.attribute(cell) & (SAFE | WALL_OR_WATER) == 0
    }

    /// Reports whether a cell has the safe-zone bit.
    pub fn is_safe(&self, cell: Cell) -> bool {
        self.attribute(cell) & SAFE != 0
    }

    fn attribute(&self, cell: Cell) -> u8 {
        self.cells[usize::from(cell.y) * 256 + usize::from(cell.x)]
    }
}

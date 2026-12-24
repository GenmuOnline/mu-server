use crate::Cell;

const SAFE: u8 = 0x01;
const HIGHEST_CROSSABLE: u8 = SAFE;
const WALL_OR_WATER: u8 = 0x04 | 0x08;

/// The fixed terrain attributes for one map.
#[derive(Debug, Clone)]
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

    /// Monster births require a fixed terrain attribute of zero.
    pub fn can_spawn(&self, cell: Cell) -> bool {
        self.is_open(cell)
    }

    /// Whether the cell has no attribute at all.
    pub(crate) fn is_open(&self, cell: Cell) -> bool {
        self.attribute(cell) == 0
    }

    /// A monster's route may pass through open and safe cells only.
    pub(crate) fn can_be_crossed_by_monsters(&self, cell: Cell) -> bool {
        self.attribute(cell) <= HIGHEST_CROSSABLE
    }

    /// Reports whether a cell has the safe-zone bit.
    pub fn is_safe(&self, cell: Cell) -> bool {
        self.attribute(cell) & SAFE != 0
    }

    pub(crate) fn is_wall(&self, cell: Cell) -> bool {
        const WALL: u8 = 0x04;
        self.attribute(cell) & WALL != 0
    }

    /// Cells the map marks as taken from the start.
    pub(crate) fn is_reserved(&self, cell: Cell) -> bool {
        const RESERVED: u8 = 0x02;
        self.attribute(cell) & RESERVED != 0
    }

    fn attribute(&self, cell: Cell) -> u8 {
        self.cells[usize::from(cell.y) * 256 + usize::from(cell.x)]
    }
}

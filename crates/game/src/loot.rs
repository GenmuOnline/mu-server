//! What one death leaves on the floor: the draws made at once and the Zen priced later.

mod zen;
#[cfg(test)]
mod zen_tests;

pub use zen::{ZenAmounts, ZenLoss, zen_amount};

use std::num::{NonZeroU8, NonZeroU32};

use crate::{Cell, ExactDecimal};

/// The configured numbers of monster drops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LootRules {
    /// The common chance is this over the species divisor, before rates and bonuses.
    pub common_threshold: u32,
    /// One death in this many takes the Excellent route; without it there is none.
    pub excellent_one_in: Option<NonZeroU32>,
    /// A death without an item leaves its ordinary pile when a roll of the money divisor is below this.
    pub zen_threshold: u32,
    /// Zen added to the ordinary pile after its percent.
    pub zen_extra: ExactDecimal,
    /// The chance of extra piles; without it there are none.
    pub extra_zen: Option<ExtraZenRules>,
}

/// How often the extra piles come out and where they land.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExtraZenRules {
    /// Sides of the roll.
    pub one_in: NonZeroU32,
    /// The face that drops the piles.
    pub remainder: u32,
    /// Lowest offset from the cell of the death on each axis.
    pub offset_from: i8,
    /// How many consecutive offsets each axis can take, starting at `offset_from`.
    pub offset_count: NonZeroU8,
}

/// The piles that wait for the base experience of their death.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ZenRoll {
    /// Whether the ordinary pile was drawn.
    pub ordinary: bool,
    /// Where the four extra piles land, if they were drawn.
    pub extra_offsets: Option<[CellOffset; 4]>,
}

/// A displacement from the cell of a death.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellOffset {
    /// Columns.
    pub x: i8,
    /// Rows.
    pub y: i8,
}

impl CellOffset {
    /// The cell this far from `cell`, or `None` outside the map.
    pub fn from_cell(self, cell: Cell) -> Option<Cell> {
        Some(Cell {
            x: cell.x.checked_add_signed(self.x)?,
            y: cell.y.checked_add_signed(self.y)?,
        })
    }
}

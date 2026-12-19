//! Rectangular item placement for inventory containers.
pub mod equipment;
pub mod movement;

use std::collections::HashMap;

use thiserror::Error;

/// A rectangular container measured in cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grid {
    width: u8,
    height: u8,
}

impl Grid {
    /// Creates a grid with nonzero dimensions.
    pub fn new(width: u8, height: u8) -> Result<Self, InventoryError> {
        if width == 0 || height == 0 {
            return Err(InventoryError::InvalidSize);
        }
        Ok(Self { width, height })
    }

    /// Converts a zero-based container offset into the top-left cell of a placement.
    pub fn position(self, offset: u8) -> Result<Position, InventoryError> {
        let position = Position {
            x: offset % self.width,
            y: offset / self.width,
        };
        (position.y < self.height)
            .then_some(position)
            .ok_or(InventoryError::OutOfBounds)
    }

    /// Character backpack geometry (8 by 8).
    pub fn backpack() -> Self {
        Self { width: 8, height: 8 }
    }

    /// Vault geometry (8 by 15).
    pub fn vault() -> Self {
        Self { width: 8, height: 15 }
    }

    /// Trade offer geometry (8 by 4).
    pub fn offer() -> Self {
        Self { width: 8, height: 4 }
    }
}

/// An item's occupied rectangle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size {
    /// Horizontal cell count.
    pub width: u8,
    /// Vertical cell count.
    pub height: u8,
}

/// Cell coordinate of an item's top-left corner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position {
    /// Horizontal coordinate.
    pub x: u8,
    /// Vertical coordinate.
    pub y: u8,
}

/// Character slots with zero-based offsets in their respective containers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CharacterSlot {
    /// Equipment slots 0 through 11.
    Equipment(u8),
    /// Backpack slots 12 through 75.
    Backpack(u8),
}

impl CharacterSlot {
    /// Converts an absolute character slot index.
    pub fn from_index(index: u8) -> Option<Self> {
        match index {
            0..=11 => Some(Self::Equipment(index)),
            12..=75 => Some(Self::Backpack(index - 12)),
            _ => None,
        }
    }
}

/// Placement failure.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum InventoryError {
    /// A dimension is zero.
    #[error("dimensions must be nonzero")]
    InvalidSize,
    /// The rectangle exceeds the container.
    #[error("item is outside the grid")]
    OutOfBounds,
    /// Another item occupies one or more cells.
    #[error("item overlaps another item")]
    Overlap,
    /// The same item cannot occupy two locations.
    #[error("item identity already present")]
    Duplicate,
    /// The identity does not exist.
    #[error("item identity not found")]
    Missing,
}

/// A grid and its item rectangles, keyed by stable identity.
#[derive(Clone, Debug)]
pub struct Inventory<I> {
    grid: Grid,
    items: HashMap<I, (Position, Size)>,
}

impl<I: Copy + Eq + std::hash::Hash> Inventory<I> {
    /// Creates an empty container.
    pub fn new(grid: Grid) -> Self {
        Self {
            grid,
            items: HashMap::new(),
        }
    }

    /// Rebuilds a container, rejecting invalid or overlapping stored rows.
    pub fn from_rows(grid: Grid, rows: impl IntoIterator<Item = (I, Position, Size)>) -> Result<Self, InventoryError> {
        let mut result = Self::new(grid);
        for (id, pos, size) in rows {
            result.place(id, pos, size)?;
        }
        Ok(result)
    }

    /// Returns the identities intersecting a valid rectangle, in unspecified order.
    pub fn overlapping(&self, origin: Position, size: Size) -> Result<impl Iterator<Item = I> + '_, InventoryError> {
        if size.width == 0 || size.height == 0 {
            return Err(InventoryError::InvalidSize);
        }
        if origin.x.checked_add(size.width).is_none_or(|end| end > self.grid.width)
            || origin
                .y
                .checked_add(size.height)
                .is_none_or(|end| end > self.grid.height)
        {
            return Err(InventoryError::OutOfBounds);
        }
        Ok(self
            .items
            .iter()
            .filter_map(move |(&other, &(cell, extent))| overlaps(origin, size, cell, extent).then_some(other)))
    }

    fn validate(&self, id: I, origin: Position, size: Size) -> Result<(), InventoryError> {
        if self.overlapping(origin, size)?.any(|other| other != id) {
            return Err(InventoryError::Overlap);
        }
        Ok(())
    }

    /// Places a new item if every cell is available.
    pub fn place(&mut self, id: I, origin: Position, size: Size) -> Result<(), InventoryError> {
        if self.items.contains_key(&id) {
            return Err(InventoryError::Duplicate);
        }
        self.validate(id, origin, size)?;
        self.items.insert(id, (origin, size));
        Ok(())
    }

    /// Removes an item and returns its rectangle.
    pub fn remove(&mut self, id: I) -> Result<(Position, Size), InventoryError> {
        self.items.remove(&id).ok_or(InventoryError::Missing)
    }

    /// Moves an item, allowing it to overlap its own original cells.
    pub fn move_to(&mut self, id: I, destination: Position) -> Result<(), InventoryError> {
        let (_, size) = *self.items.get(&id).ok_or(InventoryError::Missing)?;
        self.validate(id, destination, size)?;
        self.items.insert(id, (destination, size));
        Ok(())
    }

    /// Tests both placements before publishing an exchange.
    pub fn swap(&mut self, first: I, second: I) -> Result<(), InventoryError> {
        let mut proposed = self.clone();
        let (first_origin, first_size) = proposed.remove(first)?;
        if first == second {
            return Ok(());
        }
        let (second_origin, second_size) = proposed.remove(second)?;
        proposed.place(first, second_origin, first_size)?;
        proposed.place(second, first_origin, second_size)?;
        *self = proposed;
        Ok(())
    }

    /// Number of placed items.
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns whether the container is empty.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Returns an item's position and size.
    pub fn get(&self, id: I) -> Option<(Position, Size)> {
        self.items.get(&id).copied()
    }
}

// Both rectangles have already passed the grid bounds check.
fn overlaps(left: Position, left_size: Size, right: Position, right_size: Size) -> bool {
    left.x < right.x + right_size.width
        && right.x < left.x + left_size.width
        && left.y < right.y + right_size.height
        && right.y < left.y + left_size.height
}

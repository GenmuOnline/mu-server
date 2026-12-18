//! Rectangular item placement for inventory containers.
use std::collections::HashMap;
use thiserror::Error;

/// A rectangular container measured in cells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Grid { width: u8, height: u8 }
impl Grid {
    /// Creates a grid with nonzero dimensions.
    pub fn new(width: u8, height: u8) -> Result<Self, InventoryError> {
        if width == 0 || height == 0 { return Err(InventoryError::InvalidSize); }
        Ok(Self { width, height })
    }
}

/// An item's occupied rectangle.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Size { pub width: u8, pub height: u8 }

/// Cell coordinate of an item's top-left corner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Position { pub x: u8, pub y: u8 }

/// Placement failure.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum InventoryError {
    /// A dimension is zero.
    #[error("dimensions must be nonzero")] InvalidSize,
    /// The rectangle exceeds the container.
    #[error("item is outside the grid")] OutOfBounds,
    /// Another item occupies one or more cells.
    #[error("item overlaps another item")] Overlap,
    /// The identity does not exist.
    #[error("item identity not found")] Missing,
}

/// A grid and its item rectangles, keyed by stable identity.
#[derive(Clone, Debug)]
pub struct Inventory<I> { grid: Grid, items: HashMap<I, (Position, Size)> }
impl<I: Copy + Eq + std::hash::Hash> Inventory<I> {
    /// Creates an empty container.
    pub fn new(grid: Grid) -> Self { Self { grid, items: HashMap::new() } }
    /// Rebuilds a container, rejecting invalid or overlapping stored rows.
    pub fn from_rows(grid: Grid, rows: impl IntoIterator<Item=(I, Position, Size)>) -> Result<Self, InventoryError> {
        let mut result = Self::new(grid);
        for (id, pos, size) in rows { result.place(id, pos, size)?; }
        Ok(result)
    }
    fn valid(&self, p: Position, s: Size) -> bool { s.width > 0 && s.height > 0 && p.x < self.grid.width && p.y < self.grid.height && u16::from(p.x)+u16::from(s.width)<=u16::from(self.grid.width) && u16::from(p.y)+u16::from(s.height)<=u16::from(self.grid.height) }
    fn overlaps(a: Position, x: Size, b: Position, y: Size) -> bool { u16::from(a.x)<u16::from(b.x)+u16::from(y.width) && u16::from(b.x)<u16::from(a.x)+u16::from(x.width) && u16::from(a.y)<u16::from(b.y)+u16::from(y.height) && u16::from(b.y)<u16::from(a.y)+u16::from(x.height) }
    /// Places an item if every cell is available.
    pub fn place(&mut self, id:I, p:Position, s:Size)->Result<(),InventoryError>{ if !self.valid(p,s){return Err(if s.width==0||s.height==0{InventoryError::InvalidSize}else{InventoryError::OutOfBounds})} if self.items.iter().any(|(other,(q,t))|*other!=id&&Self::overlaps(p,s,*q,*t)){return Err(InventoryError::Overlap)} self.items.insert(id,(p,s)); Ok(()) }
    /// Removes an item and returns its rectangle.
    pub fn remove(&mut self,id:I)->Result<(Position,Size),InventoryError>{self.items.remove(&id).ok_or(InventoryError::Missing)}
    /// Moves an item atomically.
    pub fn move_to(&mut self,id:I,p:Position)->Result<(),InventoryError>{let (_,s)=*self.items.get(&id).ok_or(InventoryError::Missing)?;self.place(id,p,s)}
    /// Number of placed items.
    pub fn len(&self)->usize{self.items.len()}
    /// Returns an item's position and size.
    pub fn get(&self,id:I)->Option<(Position,Size)>{self.items.get(&id).copied()}
}

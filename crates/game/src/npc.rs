use crate::{Cell, Direction, MapNumber};

/// The kind of window an NPC can open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum NpcKind {
    /// A shop, associated with a shop definition.
    Shop(String),
    /// A personal vault.
    Vault,
}

/// A stationary actor configured by the generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Npc {
    /// Stable generation key.
    pub key: String,
    /// Window offered by the actor.
    pub kind: NpcKind,
    /// Map containing the actor.
    pub map: MapNumber,
    /// Stationary position.
    pub cell: Cell,
    /// Direction the actor faces.
    pub facing: Direction,
    /// Client actor class.
    pub class: u16,
    /// Maximum inclusive distance along each axis for interaction.
    pub interaction_range: u8,
}

impl Npc {
    /// Whether a player at the given position can reach this NPC.
    pub fn reachable(&self, map: MapNumber, cell: Cell) -> bool {
        self.map == map && self.cell.within(cell, self.interaction_range)
    }
}

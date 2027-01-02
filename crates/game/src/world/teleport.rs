//! A jump within one map that keeps what the traveller already has on screen.

use std::collections::BTreeSet;

use thiserror::Error;

use super::{Map, PlayerId, Subject, World};
use crate::walk::Walk;
use crate::{Cell, Fact};

/// A requested jump.
#[derive(Clone, Copy, Debug)]
pub struct TeleportOrder {
    /// Destination on the same map.
    pub to: Cell,
    /// Longest allowed jump along each axis.
    pub reach: u8,
}

/// Why a character stays where it is.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum TeleportRefusal {
    /// The player is absent from the world.
    #[error("the player is not in the world")]
    UnknownPlayer,
    /// The character is dead.
    #[error("a dead character cannot teleport")]
    Dead,
    /// The character stands in a safe zone.
    #[error("cannot teleport out of a safe zone")]
    FromSafeZone,
    /// The destination is too far along one axis.
    #[error("the destination is out of reach")]
    OutOfReach,
    /// The destination has some terrain attribute.
    #[error("the destination is not an open cell")]
    ClosedCell,
}

impl World {
    /// Moves a player within its map; views report only changes, and observers who keep it see it again.
    pub fn teleport(
        &mut self,
        player: PlayerId,
        order: TeleportOrder,
        facts: &mut Vec<Fact>,
    ) -> Result<(), TeleportRefusal> {
        let map = self
            .player_maps
            .get(player)
            .and_then(|number| self.maps.get_mut(number))
            .ok_or(TeleportRefusal::UnknownPlayer)?;
        map.judge_teleport(player, order)?;
        map.jump(player, order.to, facts);
        Ok(())
    }
}

impl Map {
    fn judge_teleport(&self, id: PlayerId, order: TeleportOrder) -> Result<(), TeleportRefusal> {
        let player = self.players.get(id).ok_or(TeleportRefusal::UnknownPlayer)?;
        if player.fallen {
            Err(TeleportRefusal::Dead)
        } else if self.rules.terrain.is_safe(player.cell) {
            Err(TeleportRefusal::FromSafeZone)
        } else if !player.cell.within(order.to, order.reach) {
            Err(TeleportRefusal::OutOfReach)
        } else if !self.rules.terrain.is_open(order.to) {
            Err(TeleportRefusal::ClosedCell)
        } else {
            Ok(())
        }
    }

    fn jump(&mut self, id: PlayerId, to: Cell, facts: &mut Vec<Fact>) {
        let player = &mut self.players[id];
        let from = player.cell;
        if let Some(due) = player.walk.due() {
            self.due.remove(&(due, id));
        }
        player.walk = Walk::default();
        player.walk_control.forget_previous_cell();
        let holders = self.player_observers(id, from);
        self.move_cell(id, from, to);
        self.update_visibility(&[(id, from)], BTreeSet::new(), facts);
        // Those who keep the traveller on screen learn the new cell from a removal and a fresh sighting.
        for observer in holders {
            if self.players[observer].view.contains(Subject::Player(id)) {
                facts.push(Fact::Disappeared {
                    to: observer,
                    who: vec![id],
                });
                self.admit_player(observer, id, facts);
            }
        }
    }
}

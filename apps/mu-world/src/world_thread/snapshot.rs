//! What a save reads from the simulation in one turn.

use game::PlayerId;
use storage::CharacterCondition;
use tokio::sync::oneshot;

use super::{PlayerPosition, Simulation, ToWorld, WorldHandle};

/// Where a character stands and the values it has, read together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SaveSnapshot {
    pub position: PlayerPosition,
    /// Absent for a player who entered without a character session.
    pub condition: Option<CharacterCondition>,
}

impl WorldHandle {
    /// With `exiting`, freezes the player first, as the final save needs.
    pub async fn save_snapshot(&self, player: PlayerId, exiting: bool) -> Option<SaveSnapshot> {
        let (reply, snapshot) = oneshot::channel();
        self.send(ToWorld::Snapshot { player, exiting, reply }).ok()?;
        snapshot.await.ok()
    }
}

impl Simulation {
    pub(super) fn save_snapshot(&mut self, player: PlayerId, exiting: bool) -> Option<SaveSnapshot> {
        let position = if exiting {
            self.stop_for_exit(player)
        } else {
            self.position(player)
        }?;
        let condition = self
            .clients
            .get(&player)
            .and_then(|client| client.combat.as_ref().map(super::PlayerCombat::condition));
        Some(SaveSnapshot { position, condition })
    }
}

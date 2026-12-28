//! What a save reads from the simulation in one turn.

use game::PlayerId;
use storage::{CharacterCondition, StatPoints};
use tokio::sync::oneshot;

use super::{PlayerPosition, Simulation, ToWorld, WorldHandle};

/// Where a character stands and the values it has, read together.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SaveSnapshot {
    pub position: PlayerPosition,
    pub(crate) fallen: bool,
    /// Absent for a player who entered without a character session.
    pub condition: Option<CharacterCondition>,
    /// Level and points not yet stored, of the same turn as the condition they are written with.
    pub growth: Option<StatPoints>,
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
    /// An exit stops the character at once, and is answered after the experience it is owed.
    pub(super) fn answer_snapshot(&mut self, player: PlayerId, exiting: bool, reply: oneshot::Sender<SaveSnapshot>) {
        if exiting && self.owes_experience(player) {
            self.stop_for_exit(player);
            self.exiting.push((player, reply));
        } else {
            super::reply_if_present(reply, self.save_snapshot(player, exiting));
        }
    }

    pub(super) fn release_exits(&mut self) {
        for (player, reply) in std::mem::take(&mut self.exiting) {
            self.answer_snapshot(player, true, reply);
        }
    }

    fn owes_experience(&self, player: PlayerId) -> bool {
        self.experience
            .as_ref()
            .is_some_and(|experience| experience.owes(player))
    }

    pub(super) fn save_snapshot(&mut self, player: PlayerId, exiting: bool) -> Option<SaveSnapshot> {
        let position = if exiting {
            self.stop_for_exit(player)
        } else {
            self.position(player)
        }?;
        let growth = self.gear.get(&player).and_then(|gear| gear.inventory.live.unsaved());
        if let Some((position, condition)) = self.fallen_snapshot(player) {
            return Some(SaveSnapshot {
                position,
                fallen: true,
                condition: Some(condition),
                growth,
            });
        }
        let condition = self
            .clients
            .get(&player)
            .and_then(|client| client.combat.as_ref().map(super::PlayerCombat::condition));
        Some(SaveSnapshot {
            position,
            fallen: false,
            condition,
            growth,
        })
    }
}

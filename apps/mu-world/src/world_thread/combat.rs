//! Keeps each player's combat values in step with what they wear.

use std::time::Instant;

use game::{CombatAttributes, PlayerId};

use super::movement::Movement;
use super::{PlayerCombat, PlayerPosition, Simulation};

/// What a confirmed change of equipment means for the player and for those who see them.
pub struct EquipmentChange {
    pub equipment: [u8; 17],
    pub changes: Vec<[u8; 7]>,
    pub attributes: CombatAttributes,
}

/// What the world kept of a player who is coming back.
pub struct Reentry {
    pub position: PlayerPosition,
    /// Absent for a player who entered without a character session.
    pub combat: Option<PlayerCombat>,
}

impl Simulation {
    pub(super) fn change_equipment(&mut self, player: PlayerId, change: EquipmentChange) {
        self.refit_player(player, change.attributes);
        self.show_equipment(player, change.equipment, change.changes);
    }

    /// A detached player is refitted too, so that the return shows the current values.
    fn refit_player(&mut self, player: PlayerId, attributes: CombatAttributes) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let Some(combat) = client.combat.as_mut() else {
            return;
        };
        let oldest = self.pending.get(&player).and_then(|queue| {
            queue.iter().find_map(|movement| match movement {
                Movement::Attack(swing) => Some(swing.received),
                _ => None,
            })
        });
        self.attacks
            .before_refit(player, combat.attributes().attack_interval_speed, oldest);
        self.attacks.retime(player, &attributes, Instant::now());
        match combat.refit(attributes) {
            Ok(packets) => {
                if let Some(connection) = client.connection() {
                    let _ = connection.outbox.push_all(packets);
                }
            }
            Err(error) => tracing::warn!(%error, "cannot send the new combat values"),
        }
    }
}

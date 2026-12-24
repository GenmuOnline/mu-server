//! Keeps each player's combat values in step with what they wear.

use std::time::Instant;

use game::skills::SkillKey;
use game::{CombatAttributes, PlayerId};

use super::movement::Movement;
use super::{PlayerCombat, PlayerPosition, Simulation, Swing};

/// What a confirmed change of equipment means for the player and for those who see them.
pub struct EquipmentChange {
    pub equipment: [u8; 17],
    pub changes: Vec<[u8; 7]>,
    pub attributes: CombatAttributes,
    /// Key and level of each skill the worn items give.
    pub skills: Vec<(SkillKey, u8)>,
}

/// What the world kept of a player who is coming back.
pub struct Reentry {
    pub position: PlayerPosition,
    /// Absent for a player who entered without a character session.
    pub combat: Option<PlayerCombat>,
}

impl Simulation {
    pub(super) fn change_equipment(&mut self, player: PlayerId, change: EquipmentChange) {
        // The session may have calculated them a moment before a level was reached.
        let level = self.world.progress(player).map(|progress| progress.level);
        let attributes = match level {
            Some(level) if change.attributes.level < level => self.gear_attributes(player).unwrap_or(change.attributes),
            _ => change.attributes,
        };
        self.refit_player(player, attributes);
        self.wear_skills(player, &change.skills);
        self.show_equipment(player, change.equipment, change.changes);
    }

    fn wear_skills(&mut self, player: PlayerId, worn: &[(SkillKey, u8)]) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let Some(combat) = client.combat.as_mut() else {
            return;
        };
        match combat.wear_skills(worn) {
            Ok(packets) => {
                if let Some(connection) = client.connection() {
                    let _ = connection.outbox.push_all(packets);
                }
            }
            Err(error) => tracing::warn!(%error, "cannot send the new skills"),
        }
    }

    /// Applies the change at once, but the shots already paid for keep the loaded values.
    pub(super) fn empty_hand(&mut self, player: PlayerId, swing: &mut Swing, change: EquipmentChange) {
        let armed = self.combat_of(player).map(|combat| *combat.attributes());
        self.change_equipment(player, change);
        let (Some(armed), Some(revision)) = (armed, self.combat_of(player).map(PlayerCombat::revision)) else {
            return;
        };
        swing.keep(armed, revision);
        for queued in self.pending.get_mut(&player).into_iter().flatten() {
            if let Movement::Attack(queued) = queued {
                queued.keep(armed, revision);
            }
        }
    }

    fn combat_of(&self, player: PlayerId) -> Option<&PlayerCombat> {
        self.clients.get(&player)?.combat.as_ref()
    }

    /// A detached player is refitted too, so that the return shows the current values.
    pub(super) fn refit_player(&mut self, player: PlayerId, attributes: CombatAttributes) {
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        let Some(combat) = client.combat.as_mut() else {
            return;
        };
        let oldest = self.pending.get(&player).and_then(|queue| {
            queue.iter().find_map(|movement| match movement {
                Movement::Attack(swing) => Some(swing.received),
                Movement::Cast(queued) => Some(queued.received),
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

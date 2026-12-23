//! Spends a free point in the simulation and answers with the values that follow.

use std::sync::Arc;

use game::{CombatAttributes, PlayerId, Stat, StatAdded};
use protocol::profiles::custom_1_02_09::game::AddStatPointResult;
use storage::StatPoints;
use tokio::sync::oneshot;
use tracing::warn;

use super::{Attachment, Simulation, ToWorld, WorldHandle};
use crate::combat::{ag_word, resource_word};

/// What tells the client that nothing was spent.
pub(crate) const REFUSED_STAT: AddStatPointResult = AddStatPointResult {
    result: 0,
    max_vitality_or_energy: 0,
    max_ag: 0,
};
// The high half of the result says that the point was spent, the low half on which attribute.
const SPENT: u8 = 0x10;

pub struct StatRequest {
    pub player: PlayerId,
    pub player_index: u16,
    pub stat: Stat,
    pub reply: oneshot::Sender<Option<StatPoints>>,
}

impl WorldHandle {
    /// The values to store once a point is spent; nothing when the player was told otherwise.
    pub(crate) async fn add_stat_point(&self, player: PlayerId, player_index: u16, stat: Stat) -> Option<StatPoints> {
        let (reply, spent) = oneshot::channel();
        let request = StatRequest {
            player,
            player_index,
            stat,
            reply,
        };
        self.send(ToWorld::AddStatPoint(request)).ok()?;
        spent.await.ok().flatten()
    }
}

impl Simulation {
    pub(super) fn handle_stat_point(&mut self, request: StatRequest) {
        let spent = self.spend_stat_point(request.player, request.player_index, request.stat);
        // A point the session no longer waits for is stored by the final save of its character.
        let _ = request.reply.send(spent);
    }

    fn spend_stat_point(&mut self, player: PlayerId, index: u16, stat: Stat) -> Option<StatPoints> {
        let client = self.clients.get(&player)?;
        if !matches!(&client.attachment, Attachment::Online(connection) if connection.index == index) {
            return None;
        }
        let Ok(added) = self.world.add_stat_point(player, stat) else {
            self.answer_stat_point(player, REFUSED_STAT);
            return None;
        };
        let points = stored_points(added);
        self.apply_stat_point(player, added, points);
        Some(points)
    }

    // The answer leaves before the notices of whatever else the new values change.
    fn apply_stat_point(&mut self, player: PlayerId, added: StatAdded, points: StatPoints) {
        let Some((attributes, bare)) = self.recalculate(player, points) else {
            return;
        };
        let max_vitality_or_energy = match added.stat {
            Stat::Vitality => resource_word(attributes.max_health),
            Stat::Energy => resource_word(attributes.max_mana),
            Stat::Strength | Stat::Agility => 0,
        };
        self.answer_stat_point(
            player,
            AddStatPointResult {
                result: SPENT | added.stat.code(),
                max_vitality_or_energy,
                max_ag: ag_word(attributes.max_ag),
            },
        );
        if let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) {
            combat.rebase(&bare);
        }
        self.refit_player(player, attributes);
    }

    /// The values with and without equipment, from the character the gear rules read.
    fn recalculate(&mut self, player: PlayerId, points: StatPoints) -> Option<(CombatAttributes, CombatAttributes)> {
        let gear = self.gear.get_mut(&player)?;
        let character = Arc::make_mut(&mut gear.character);
        character.strength = points.strength;
        character.agility = points.agility;
        character.vitality = points.vitality;
        character.energy = points.energy;
        character.unspent_stat_points = points.unspent_stat_points;
        let state = gear.inventory.state.lock().ok()?;
        let class = &gear.inventory.class;
        state
            .combat_attributes(class, &gear.character)
            .and_then(|worn| Ok((worn, state.bare_attributes(class, &gear.character)?)))
            .inspect_err(|error| warn!(%error, "cannot recompute the values of a spent point"))
            .ok()
    }

    fn answer_stat_point(&self, player: PlayerId, answer: AddStatPointResult) {
        let Some(connection) = self.clients.get(&player).and_then(super::Client::connection) else {
            return;
        };
        match answer.write() {
            // A full outbox closes the connection on its own.
            Ok(packet) => drop(connection.outbox.push_all(vec![packet])),
            Err(error) => warn!(%error, "cannot answer a stat point request"),
        }
    }
}

fn stored_points(added: StatAdded) -> StatPoints {
    StatPoints {
        strength: added.stats.strength,
        agility: added.stats.agility,
        vitality: added.stats.vitality,
        energy: added.stats.energy,
        unspent_stat_points: added.unspent_stat_points,
    }
}

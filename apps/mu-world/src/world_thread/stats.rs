//! Spends a free point in the simulation and answers with the values that follow.

use std::sync::Arc;

use game::{CombatAttributes, PlayerId, Stat, StatAdded};
use protocol::profiles::custom_1_02_09::game::AddStatPointResult;
use runtime::{CloseReason, Flow};
use storage::{StatPoints, StoredCharacter};
use tokio::sync::oneshot;
use tracing::warn;

use super::{Attachment, Simulation, ToWorld, WorldHandle};
use crate::combat::{ag_word, resource_word};

/// What tells the client that nothing was spent.
const REFUSED_STAT: AddStatPointResult = AddStatPointResult {
    result: 0,
    max_vitality_or_energy: 0,
    max_ag: 0,
};
// The high half of the result says that the point was spent, the low half on which attribute.
const SPENT: u8 = 0x10;

/// What became of a request, and whether the client already heard about it.
pub enum StatOutcome {
    /// Spent and answered; these values have to be stored.
    Spent(StatPoints),
    /// Nothing was spent, and the client was told.
    Refused,
    /// Nothing was spent and nobody was told.
    Unanswered,
}

/// Tells the client that nothing was spent.
pub(crate) fn refused_stat() -> Flow {
    REFUSED_STAT
        .write()
        .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

/// The character with a point added, and its values with and without equipment.
struct Raised {
    character: StoredCharacter,
    worn: CombatAttributes,
    bare: CombatAttributes,
}

pub struct StatRequest {
    pub player: PlayerId,
    pub player_index: u16,
    pub stat: Stat,
    pub reply: oneshot::Sender<StatOutcome>,
}

impl WorldHandle {
    pub(crate) async fn add_stat_point(&self, player: PlayerId, player_index: u16, stat: Stat) -> StatOutcome {
        let (reply, outcome) = oneshot::channel();
        let request = StatRequest {
            player,
            player_index,
            stat,
            reply,
        };
        if self.send(ToWorld::AddStatPoint(request)).is_err() {
            return StatOutcome::Unanswered;
        }
        outcome.await.unwrap_or(StatOutcome::Unanswered)
    }
}

impl Simulation {
    pub(super) fn handle_stat_point(&mut self, request: StatRequest) {
        let outcome = self.spend_stat_point(request.player, request.player_index, request.stat);
        // The presence job that asked outlives its connection and stores what this carries.
        let _ = request.reply.send(outcome);
    }

    fn spend_stat_point(&mut self, player: PlayerId, index: u16, stat: Stat) -> StatOutcome {
        let online = self.clients.get(&player).is_some_and(
            |client| matches!(&client.attachment, Attachment::Online(connection) if connection.index == index),
        );
        if !online {
            return StatOutcome::Unanswered;
        }
        // Computed before the point is spent: a failure here must not cost the player anything.
        let Some(raised) = self.values_after(player, stat) else {
            self.answer_stat_point(player, REFUSED_STAT);
            return StatOutcome::Refused;
        };
        let Ok(added) = self.world.add_stat_point(player, stat) else {
            self.answer_stat_point(player, REFUSED_STAT);
            return StatOutcome::Refused;
        };
        StatOutcome::Spent(self.apply_stat_point(player, added, raised))
    }

    fn values_after(&self, player: PlayerId, stat: Stat) -> Option<Raised> {
        let gear = self.gear.get(&player)?;
        let mut character = StoredCharacter::clone(&gear.character);
        let value = match stat {
            Stat::Strength => &mut character.strength,
            Stat::Agility => &mut character.agility,
            Stat::Vitality => &mut character.vitality,
            Stat::Energy => &mut character.energy,
            Stat::Command => &mut character.command,
        };
        *value = value.saturating_add(1);
        let state = gear.inventory.state.lock().ok()?;
        let class = &gear.inventory.class;
        state
            .combat_attributes(class, &character)
            .and_then(|worn| Ok((worn, state.bare_attributes(class, &character)?)))
            .inspect_err(|error| warn!(%error, "cannot compute the values of a new point"))
            .ok()
            .map(|(worn, bare)| Raised { character, worn, bare })
    }

    // As the original: the new totals leave first, and the answer carries the maximum without equipment.
    fn apply_stat_point(&mut self, player: PlayerId, added: StatAdded, mut raised: Raised) -> StatPoints {
        raised.character.unspent_stat_points = added.unspent_stat_points;
        let points = stored_points(&raised.character);
        if let Some(gear) = self.gear.get_mut(&player) {
            gear.inventory.live.spend(points);
            gear.character = Arc::new(raised.character);
        }
        if let Some(combat) = self.clients.get_mut(&player).and_then(|client| client.combat.as_mut()) {
            combat.rebase(&raised.bare);
        }
        self.refit_player(player, raised.worn);
        let max_vitality_or_energy = match added.stat {
            Stat::Vitality => resource_word(raised.bare.max_health),
            Stat::Energy => resource_word(raised.bare.max_mana),
            Stat::Strength | Stat::Agility | Stat::Command => 0,
        };
        let answer = AddStatPointResult {
            result: SPENT | added.stat.code(),
            max_vitality_or_energy,
            max_ag: ag_word(raised.worn.max_ag),
        };
        self.answer_stat_point(player, answer);
        points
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

pub(super) fn stored_points(character: &StoredCharacter) -> StatPoints {
    StatPoints {
        level: character.level,
        strength: character.strength,
        agility: character.agility,
        vitality: character.vitality,
        energy: character.energy,
        command: character.command,
        unspent_stat_points: character.unspent_stat_points,
    }
}

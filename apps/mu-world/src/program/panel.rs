use std::num::NonZeroU32;

use runtime::{CloseReason, Panel, Stats};
use tokio::sync::watch;

use crate::registry::{Presence, Registration};
use crate::world_thread::WorldHandle;

use super::Program;

pub(super) struct WorldPanel {
    world: String,
    max_players: NonZeroU32,
    registration: watch::Receiver<Registration>,
    presence: watch::Receiver<Presence>,
    simulation: WorldHandle,
    connections: Stats,
}

impl WorldPanel {
    pub(super) fn new(program: &Program<'_>) -> Self {
        let world = &program.config.world;
        let visibility = if world.listed { "" } else { " (hidden)" };
        Self {
            world: format!("{} · {}{visibility}", world.name, world.id),
            max_players: world.max_players,
            registration: program.registration.clone(),
            presence: program.presence.subscribe(),
            simulation: program.simulation.handle.clone(),
            connections: program.connections.clone(),
        }
    }

    pub(super) fn read(&self) -> Panel {
        let presence = *self.presence.borrow();
        let registration = self.registration.borrow().describe();
        let state = if presence.is_accepting_players {
            "accepting players"
        } else {
            "not accepting players"
        };
        let last_turn = self.simulation.last_turn_duration().map_or_else(
            || String::from("waiting for first turn"),
            |duration| format!("{duration:.2?}"),
        );
        let experience = self.simulation.experience();
        Panel {
            title: super::PROGRAM,
            status: vec![
                ("World", self.world.clone()),
                ("State", state.into()),
                ("Database", registration.into()),
                ("Players", format!("{} / {}", presence.player_count, self.max_players)),
                ("Connections", self.connections.connections().to_string()),
                ("Last turn", last_turn),
                (
                    "Experience",
                    format!("queue {} · proposals {}", experience.queued, experience.proposals),
                ),
                (
                    "Without XP",
                    format!(
                        "kills {} · departed shares {} · late replies {}",
                        experience.without_experience, experience.left, experience.discarded
                    ),
                ),
                (
                    "Lost loot",
                    format!(
                        "deaths without Zen {} · drops {}",
                        experience.zen_unpaid, experience.drops_lost
                    ),
                ),
            ],
            details_title: "Closed connections",
            details: CloseReason::ALL
                .map(|reason| (reason.name(), self.connections.closed(reason).to_string()))
                .into(),
        }
    }
}

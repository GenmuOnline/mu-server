use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::{Arrival, Cell, ClassKey, Direction, EnterError, MapNumber, Path, PlayerId};
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::game::{Notice, QuestState, Walk};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{CharacterId, Database, Selection, StorageError, StoredCharacter};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::config::Config;
use crate::presence::{PresenceSession, Resume, RetainedSelection, SaveSettings, settings_packet};
use crate::profile::name_fits;
use crate::session::PlayerSlot;
use crate::world_thread::{PlayerPosition, ToWorld, WorldHandle};

use self::intro::EntryPackets;

mod intro;
#[cfg(test)]
mod tests;

pub(crate) struct PlayingService {
    database: Database,
    world: WorldHandle,
    intro: Arc<EntryPackets>,
    walk_receive_interval: Duration,
    database_timeout: Duration,
    database_notice: Notice,
    encoding: TextEncoding,
}

pub(crate) struct Playing {
    pub(crate) player: PlayerId,
    character: CharacterId,
}

impl PlayingService {
    pub(crate) fn new(database: Database, generation: &Generation, config: &Config, world: WorldHandle) -> Self {
        Self {
            database,
            world,
            intro: Arc::new(EntryPackets::new(generation)),
            walk_receive_interval: generation.walk_receive_interval,
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
            database_notice: Notice {
                text: config.login.database_notice.clone(),
            },
            encoding: config.client.text_encoding,
        }
    }

    pub(crate) async fn enter(
        &self,
        presence: &PresenceSession,
        slot: PlayerSlot,
        outbox: Outbox,
        name: &str,
    ) -> Result<Playing, Flow> {
        let intro = self.intro.clone();
        match presence
            .resume(name, move |character, position| {
                intro.write(character, position)?.inspect_err(log_write_failure).ok()
            })
            .await
        {
            Resume::Resumed(player, character) => return Ok(Playing { player, character }),
            Resume::Unavailable => return Err(Flow::Close(CloseReason::Refused)),
            Resume::Missing => {}
        }
        let retained = presence.release_expired().await;
        if retained == RetainedSelection::ReleaseFailed {
            return Err(Flow::Close(CloseReason::Refused));
        }
        let Some(character) = self
            .query(self.database.load_character(presence.account_id(), name))
            .await?
        else {
            return Err(Flow::Close(CloseReason::Refused));
        };
        let arrival = self.arrival(&character).ok_or(Flow::Close(CloseReason::Refused))?;
        if retained == RetainedSelection::Waiting {
            self.world
                .validate_arrival(arrival.map, arrival.cell)
                .await
                .map_err(|_| Flow::Close(CloseReason::Shutdown))?
                .map_err(refuse_arrival)?;
        }
        self.join(presence, slot, outbox, (character, arrival)).await
    }

    async fn join(
        &self,
        presence: &PresenceSession,
        slot: PlayerSlot,
        outbox: Outbox,
        (character, arrival): (StoredCharacter, Arrival),
    ) -> Result<Playing, Flow> {
        let position = PlayerPosition {
            map: arrival.map,
            cell: arrival.cell,
            facing: arrival.facing,
        };
        let mut intro = self
            .intro
            .write(&character, position)
            .ok_or(Flow::Close(CloseReason::Refused))?
            .inspect_err(log_write_failure)
            .map_err(|_| Flow::Close(CloseReason::CannotSend))?;
        let settings = self
            .query(self.database.client_settings(character.id))
            .await?
            .and_then(|settings| settings_packet(character.id, &settings));
        intro.extend(settings.iter().cloned());
        if !presence.release_retained().await {
            return Err(Flow::Close(CloseReason::Refused));
        }
        let selection = self
            .query(self.database.play_character(presence.token(), Some(character.id)))
            .await?;
        if selection != Selection::Selected {
            return Err(Flow::Close(CloseReason::Refused));
        }
        let character_id = character.id;
        let (_request, introduce) = presence.prepare_entry(character, settings, intro).await;
        let (entered, joining) = oneshot::channel();
        self.world
            .send(ToWorld::Join {
                arrival,
                slot,
                outbox,
                introduce,
                entered,
            })
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?;
        let player = joining
            .await
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?
            .map_err(refuse_arrival)?;
        Ok(Playing {
            player,
            character: character_id,
        })
    }

    pub(crate) async fn save_settings(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        settings: Vec<u8>,
        leave_deadline: Option<Instant>,
    ) -> Flow {
        let Some(packet) = settings_packet(playing.character, &settings) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        match presence
            .save_settings(playing.character, settings, packet, leave_deadline)
            .await
        {
            Ok(SaveSettings::Saved) => Flow::Reply(Vec::new()),
            Ok(SaveSettings::SessionGone) => Flow::Close(CloseReason::Refused),
            Ok(SaveSettings::TooLate) => Flow::Ignore,
            Err(problem) => {
                warn!(%problem, "cannot save client settings");
                reply(self.database_notice.write(self.encoding))
            }
        }
    }

    fn arrival(&self, character: &StoredCharacter) -> Option<Arrival> {
        if character.is_blocked || !name_fits(&character.name, self.encoding) {
            return None;
        }
        Some(Arrival {
            name: character.name.clone(),
            class: ClassKey(character.class.clone()),
            map: MapNumber(character.map_number),
            cell: Cell {
                x: character.position_x,
                y: character.position_y,
            },
            facing: direction(character.facing_direction)?,
        })
    }

    pub(crate) async fn walk(&self, presence: &PresenceSession, playing: &Playing, index: u16, walk: Walk) -> Flow {
        tracing::trace!(character = ?playing.character, player_index = index, "received walk request");
        if !presence.admit_walk(Instant::now(), self.walk_receive_interval).await {
            return Flow::Ignore;
        }
        let Some(path) = walk_path(walk) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        match self.world.send(ToWorld::WalkFrom {
            player: playing.player,
            player_index: index,
            path,
        }) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }

    pub(crate) fn quests() -> Flow {
        reply(QuestState { count: 0 }.write())
    }

    async fn query<T>(&self, query: impl Future<Output = Result<T, StorageError>>) -> Result<T, Flow> {
        tokio::time::timeout(self.database_timeout, query)
            .await
            .map_err(|_| {
                error!("character selection timed out");
                reply(self.database_notice.write(self.encoding))
            })?
            .map_err(|problem| {
                error!(%problem, "character selection failed");
                reply(self.database_notice.write(self.encoding))
            })
    }
}

fn reply(packet: Result<Packet, WriteError>) -> Flow {
    match packet.inspect_err(log_write_failure) {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(_) => Flow::Close(CloseReason::CannotSend),
    }
}

fn log_write_failure(problem: &WriteError) {
    error!(%problem, "cannot write playing packet");
}

fn refuse_arrival(problem: EnterError) -> Flow {
    warn!(%problem, "cannot place character in the world");
    Flow::Close(CloseReason::Refused)
}

fn walk_path(walk: Walk) -> Option<Path> {
    Some(Path {
        from: Cell {
            x: walk.from_x,
            y: walk.from_y,
        },
        facing: direction(walk.facing)?,
        steps: walk.steps.into_iter().map(direction).collect::<Option<_>>()?,
    })
}

fn direction(value: u8) -> Option<Direction> {
    match value {
        0 => Some(Direction::NorthWest),
        1 => Some(Direction::North),
        2 => Some(Direction::NorthEast),
        3 => Some(Direction::East),
        4 => Some(Direction::SouthEast),
        5 => Some(Direction::South),
        6 => Some(Direction::SouthWest),
        7 => Some(Direction::West),
        _ => None,
    }
}

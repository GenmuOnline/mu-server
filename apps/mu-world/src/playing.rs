use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::{Arrival, Cell, ClassKey, Direction, MapNumber, Path, PlayerId};
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::game::{Notice, QuestState, Walk};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{CharacterId, Database, Selection, StorageError, StoredCharacter};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::config::Config;
use crate::presence::{PresenceSession, Resume, settings_packet};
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
    last_walk: Option<Instant>,
}

impl Playing {
    fn new(player: PlayerId, character: CharacterId) -> Self {
        Self {
            player,
            character,
            last_walk: None,
        }
    }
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
            Resume::Resumed(player, character) => return Ok(Playing::new(player, character)),
            Resume::Unavailable => return Err(Flow::Close(CloseReason::Refused)),
            Resume::Missing => {}
        }
        let Some(character) = self
            .query(self.database.load_character(presence.account_id(), name))
            .await?
        else {
            return Err(Flow::Close(CloseReason::Refused));
        };
        self.join(presence, slot, outbox, character).await
    }

    async fn join(
        &self,
        presence: &PresenceSession,
        slot: PlayerSlot,
        outbox: Outbox,
        character: StoredCharacter,
    ) -> Result<Playing, Flow> {
        let arrival = self.arrival(&character).ok_or(Flow::Close(CloseReason::Refused))?;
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
        let (entered, joining) = oneshot::channel();
        self.world
            .send(ToWorld::Join {
                arrival,
                slot,
                outbox,
                intro,
                entered,
            })
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?;
        let joining = joining
            .await
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?
            .map_err(|problem| {
                warn!(%problem, "cannot place character in the world");
                Flow::Close(CloseReason::Refused)
            })?;
        let playing = Playing::new(joining.player(), character.id);
        if !presence.entered(character, playing.player, settings).await {
            return Err(Flow::Close(CloseReason::Refused));
        }
        joining.confirm();
        Ok(playing)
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
            Ok(true) => Flow::Reply(Vec::new()),
            Ok(false) => Flow::Close(CloseReason::Refused),
            Err(problem) => {
                warn!(%problem, "cannot save client settings");
                if leave_deadline.is_some_and(|deadline| deadline <= Instant::now()) {
                    return Flow::Reply(Vec::new());
                }
                reply(self.database_notice.write(self.encoding))
            }
        }
    }

    fn arrival(&self, character: &StoredCharacter) -> Option<Arrival> {
        if character.is_blocked {
            return None;
        }
        let name = self.encoding.encode(&character.name)?;
        if name.is_empty()
            || name.len() > protocol::profiles::webzen_1_02i::MAX_CHARACTER_NAME_BYTES
            || name.contains(&0)
        {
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

    pub(crate) fn walk(&self, playing: &mut Playing, index: u16, walk: Walk) -> Flow {
        tracing::trace!(character = ?playing.character, player_index = index, "received walk request");
        if !admit_walk(&mut playing.last_walk, Instant::now(), self.walk_receive_interval) {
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

fn admit_walk(last: &mut Option<Instant>, now: Instant, interval: Duration) -> bool {
    if last.is_some_and(|last| now.duration_since(last) < interval) {
        return false;
    }
    *last = Some(now);
    true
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

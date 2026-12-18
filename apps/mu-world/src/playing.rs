use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use content::Generation;
use game::inventory::equipment::{EquipmentItem, Wearer, validate_equipment};
use game::items::{ItemCatalog, Requirements};
use game::{Arrival, Cell, ClassKey, EnterError, MapNumber, Path, PlayerId};
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::game::{Notice, QuestState, Walk};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{Database, Selection, StorageError, StoredCharacter};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::character_inventory::{CharacterInventory, InventoryLoadError, SharedInventory};
use crate::config::Config;
use crate::presence::{PresenceSession, Resume, RetainedSelection, SaveSettings, settings_packet};
use crate::profile::items::appearance_equipment;
use crate::profile::{direction, name_fits};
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
    catalog: Arc<ItemCatalog>,
    walk_receive_interval: Duration,
    database_timeout: Duration,
    database_notice: Notice,
    encoding: TextEncoding,
}

pub(crate) struct Playing {
    pub(crate) player: PlayerId,
    pub(crate) inventory: SharedInventory,
}

impl PlayingService {
    pub(crate) fn new(database: Database, generation: &Generation, config: &Config, world: WorldHandle) -> Self {
        Self {
            database,
            world,
            intro: Arc::new(EntryPackets::new(generation)),
            catalog: Arc::new(generation.items.clone()),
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
            .resume(name, move |character, position, inventory| {
                intro
                    .write(character, position, inventory)?
                    .inspect_err(log_write_failure)
                    .ok()
            })
            .await
        {
            Resume::Resumed(player, inventory) => return Ok(Playing { player, inventory }),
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
        let (inventory, packet, equipment) = self.load_inventory(&character).await?;
        let mut intro = self
            .intro
            .write(&character, position, packet)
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
        let (_request, introduce) = presence
            .prepare_entry(character, inventory.clone(), settings, intro)
            .await;
        let (entered, joining) = oneshot::channel();
        self.world
            .send(ToWorld::Join {
                arrival,
                slot,
                outbox,
                equipment,
                introduce,
                entered,
            })
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?;
        let player = joining
            .await
            .map_err(|_| Flow::Close(CloseReason::Shutdown))?
            .map_err(refuse_arrival)?;
        Ok(Playing { player, inventory })
    }

    async fn load_inventory(
        &self,
        character: &StoredCharacter,
    ) -> Result<(SharedInventory, (Packet, u64), [u8; 17]), Flow> {
        let stored = self
            .query(self.database.load_inventory(character.id))
            .await?
            .ok_or(Flow::Close(CloseReason::Refused))?;
        let inventory = (|| {
            let state = CharacterInventory::load(self.catalog.clone(), stored)?;
            let equipped = state.equipment()?;
            validate_equipment(
                &equipped.map(|item| {
                    item.map(|item| EquipmentItem {
                        definition: item.definition,
                        instance: item.instance,
                    })
                }),
                &Wearer {
                    class: &ClassKey(character.class.clone()),
                    promoted: false,
                    stats: Requirements {
                        level: character.level,
                        strength: character.strength,
                        agility: character.agility,
                        vitality: character.vitality,
                        energy: character.energy,
                        command: character.command,
                    },
                },
            )?;
            let packet = state.packet()?;
            let equipment = appearance_equipment(&equipped)?;
            let zen = state.zen;
            let inventory = SharedInventory {
                character: character.id,
                state: Arc::new(Mutex::new(state)),
            };
            Ok::<_, InventoryLoadError>((inventory, (packet, zen), equipment))
        })();
        inventory.map_err(|error| {
            error!(character = ?character.id, %error, "cannot load character inventory");
            Flow::Close(CloseReason::Refused)
        })
    }

    pub(crate) async fn save_settings(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        settings: Vec<u8>,
        leave_deadline: Option<Instant>,
    ) -> Flow {
        let character = playing.inventory.character;
        let Some(packet) = settings_packet(character, &settings) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        match presence
            .save_settings(character, settings, packet, leave_deadline)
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
        tracing::trace!(character = ?playing.inventory.character, player_index = index, "received walk request");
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

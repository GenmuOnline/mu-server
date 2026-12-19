use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use content::Generation;
use game::inventory::{Grid, Inventory};
use game::items::ItemCatalog;
use game::{Arrival, Cell, ClassKey, EnterError, MapNumber, Path, PlayerId};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    ContainerItems, Notice, NpcWindow, QuestState, VaultPinResult, VaultZenResult, Walk,
};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{Database, Selection, StorageError, StoredCharacter, VaultOpen, VaultPosition, VaultSelection};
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

mod facing;
mod intro;
#[cfg(test)]
mod tests;

pub(crate) struct PlayingService {
    database: Database,
    pub(crate) world: WorldHandle,
    intro: Arc<EntryPackets>,
    catalog: Arc<ItemCatalog>,
    walk_receive_interval: Duration,
    database_timeout: Duration,
    database_notice: Notice,
    encoding: TextEncoding,
    vault_extra_count: u16,
}

pub(crate) struct Playing {
    pub(crate) player: PlayerId,
    pub(crate) inventory: SharedInventory,
    pub(crate) gm_active: bool,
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
            vault_extra_count: config.vaults.extra_count,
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
            Resume::Resumed(player, inventory) => {
                return Ok(Playing {
                    player,
                    inventory,
                    gm_active: false,
                });
            }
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
        Ok(Playing {
            player,
            inventory,
            gm_active: false,
        })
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
            let equipped = state.restored_equipment(character)?;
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

    pub(crate) async fn select_vault(
        &self,
        presence: &PresenceSession,
        player: PlayerId,
        index: u16,
        position: u16,
    ) -> Flow {
        if !self.world.reserve_vault_selection(player, index).await {
            return Flow::Ignore;
        }
        let selected = presence
            .select_vault(VaultPosition::new(position), self.vault_extra_count)
            .await;
        self.world.finish_vault_selection(player, index).await;
        self.vault_selection_response(selected, position)
    }

    pub(crate) async fn open_vault(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        npc_index: u16,
    ) -> Flow {
        let summary = match self
            .load_vault_summary(presence, playing.player, index, npc_index)
            .await
        {
            Ok(Some(summary)) => summary,
            Ok(None) => return Flow::Ignore,
            Err(flow) => return flow,
        };
        let packets = match self.vault_packets(playing, summary) {
            Some(packets) => packets,
            None => {
                self.world.cancel_vault_open(playing.player, index, npc_index).await;
                error!("cannot validate account vault view");
                return Flow::Ignore;
            }
        };
        self.world
            .publish_vault(playing.player, index, npc_index, packets)
            .await;
        Flow::Ignore
    }

    fn vault_selection_response(&self, selected: Result<VaultSelection, StorageError>, position: u16) -> Flow {
        match selected {
            Ok(VaultSelection::Selected) => notice(format!("Vault {position} selected."), self.encoding),
            Ok(VaultSelection::PositionUnavailable) => notice("That vault is not available.".to_owned(), self.encoding),
            Ok(VaultSelection::SessionGone) => Flow::Ignore,
            Err(_) => {
                error!("cannot select account vault");
                reply(self.database_notice.write(self.encoding))
            }
        }
    }

    async fn load_vault_summary(
        &self,
        presence: &PresenceSession,
        player: PlayerId,
        index: u16,
        npc_index: u16,
    ) -> Result<Option<storage::VaultSummary>, Flow> {
        match presence.open_selected_vault(self.vault_extra_count).await {
            Ok(VaultOpen::Opened(summary)) => Ok(Some(summary)),
            Ok(VaultOpen::SessionGone | VaultOpen::PositionUnavailable) => {
                self.world.cancel_vault_open(player, index, npc_index).await;
                Ok(None)
            }
            Err(_) => {
                self.world.cancel_vault_open(player, index, npc_index).await;
                error!("cannot load account vault");
                Err(reply(self.database_notice.write(self.encoding)))
            }
        }
    }

    fn vault_packets(&self, playing: &Playing, summary: storage::VaultSummary) -> Option<Vec<Packet>> {
        let state = playing.inventory.state.lock().ok()?;
        let carried_zen = u32::try_from(state.zen).ok()?;
        let vault_zen = u32::try_from(summary.zen).ok()?;
        let _validated_grid = Inventory::<u8>::new(Grid::vault());
        let window = (NpcWindow { window: 2 }).write().ok()?;
        let items = (ContainerItems {
            grid: 0,
            items: Vec::new(),
        })
        .write()
        .ok()?;
        let zen = (VaultZenResult {
            result: 1,
            vault_zen,
            character_zen: carried_zen,
        })
        .write()
        .ok()?;
        let pin = (VaultPinResult {
            result: u8::from(summary.has_pin),
        })
        .write()
        .ok()?;
        Some(vec![window, items, zen, pin])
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

fn notice(text: String, encoding: TextEncoding) -> Flow {
    reply(Notice { text }.write(encoding))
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

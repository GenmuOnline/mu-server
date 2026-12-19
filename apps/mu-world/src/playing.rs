use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use content::Generation;
use game::inventory::{Grid, Inventory, Size};
use game::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};
use game::{Arrival, Cell, ClassKey, EnterError, MapNumber, Path, PlayerId};
use game::{VaultFee, VaultTransfer};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{
    ContainerItems, Notice, NpcWindow, QuestState, VaultPinResult, VaultZenResult, Walk,
};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow, Outbox};
use storage::{
    Database, Selection, StorageError, StoredCharacter, VaultBalanceChange, VaultChange, VaultContentsLoad,
    VaultFeeSource, VaultItemLocation, VaultOpen, VaultOperation, VaultOperationOutcome, VaultOperationResult,
    VaultPinChange, VaultPinChangeResult, VaultPinCheck, VaultPinCheckResult, VaultPinRequest, VaultPosition,
    VaultSelection,
};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::character_inventory::{CharacterInventory, InventoryLoadError, SharedInventory};
use crate::config::Config;
use crate::presence::{PresenceSession, Resume, RetainedSelection, SaveSettings, settings_packet};
use crate::profile::items::appearance_equipment;
use crate::profile::{direction, name_fits};

mod vault_transfer;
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
    pub(crate) level: u16,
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
            Resume::Resumed(player, inventory, level) => {
                return Ok(Playing {
                    player,
                    inventory,
                    gm_active: false,
                    level,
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
        let level = character.level;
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
            level,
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
        let contents = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await
        {
            Ok(VaultContentsLoad::Loaded(contents)) => contents,
            Ok(
                VaultContentsLoad::SessionGone | VaultContentsLoad::NotPlaying | VaultContentsLoad::VaultNotSelected,
            ) => {
                self.world.cancel_vault_open(playing.player, index, npc_index).await;
                return Flow::Ignore;
            }
            Err(flow) => {
                self.world.cancel_vault_open(playing.player, index, npc_index).await;
                return flow;
            }
        };
        let packets = match self.vault_packets(playing, summary, contents) {
            Some(packets) => packets,
            None => {
                self.world.cancel_vault_open(playing.player, index, npc_index).await;
                error!("cannot validate account vault view");
                return Flow::Ignore;
            }
        };
        self.world
            .publish_vault(
                playing.player,
                index,
                npc_index,
                packets,
                summary.position,
                !summary.has_pin,
                summary.has_pin,
            )
            .await;
        Flow::Ignore
    }

    pub(crate) async fn vault_pin_action(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        action: protocol::profiles::webzen_1_02i::game::VaultPinAction,
        personal_code_verified: bool,
    ) -> Flow {
        let Some(lease) = self
            .world
            .reserve_vault_action(playing.player, player_index, false)
            .await
        else {
            return Flow::Ignore;
        };
        let summary = match self.query(presence.open_selected_vault(self.vault_extra_count)).await {
            Ok(VaultOpen::Opened(summary)) if summary.position == lease.position => summary,
            Ok(VaultOpen::Opened(_)) => return Flow::Ignore,
            Ok(VaultOpen::SessionGone | VaultOpen::PositionUnavailable) => return Flow::Ignore,
            Err(flow) => return flow,
        };
        let mut result = 0x0b;
        match action.action {
            0 => {
                let check = VaultPinCheck {
                    position: summary.position,
                    extra_count: self.vault_extra_count,
                    pin: action.pin,
                };
                match self.query(presence.check_vault_pin(check)).await {
                    Ok(VaultPinCheckResult::NoPin) => {
                        if lease.is_current() && self.world.set_vault_unlocked(playing.player, player_index, true).await
                        {
                            result = 0x00;
                        }
                    }
                    Ok(VaultPinCheckResult::Unlocked) => {
                        if lease.is_current() && self.world.set_vault_unlocked(playing.player, player_index, true).await
                        {
                            result = 0x0c;
                        }
                    }
                    Ok(VaultPinCheckResult::WrongPin | VaultPinCheckResult::InvalidPin) => result = 0x0a,
                    Ok(_) => return Flow::Ignore,
                    Err(flow) => return flow,
                }
            }
            1 | 2 => {
                if !lease.unlocked || !lease.is_current() {
                    result = 0x0b;
                } else {
                    let change = if action.action == 1 {
                        if !valid_vault_pin(action.pin) {
                            return reply(VaultPinResult { result: 0x0b }.write());
                        }
                        VaultPinChange::Set(action.pin)
                    } else {
                        VaultPinChange::Remove
                    };
                    match self
                        .query(presence.update_vault_pin(VaultPinRequest {
                            position: summary.position,
                            extra_count: self.vault_extra_count,
                            change,
                            personal_code_verified,
                            vault_unlocked: true,
                        }))
                        .await
                    {
                        Ok(VaultPinChangeResult::Changed) => result = 0x0c,
                        Ok(VaultPinChangeResult::Unauthorized) => result = 0x0d,
                        Ok(VaultPinChangeResult::Locked) => result = 0x0b,
                        Ok(VaultPinChangeResult::InvalidPin) => result = 0x0b,
                        Ok(_) => return Flow::Ignore,
                        Err(flow) => return flow,
                    }
                }
            }
            _ => result = 0x0b,
        }
        if !lease.is_current() {
            return Flow::Ignore;
        }
        reply(VaultPinResult { result }.write())
    }

    pub(crate) async fn vault_zen_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        request: protocol::profiles::webzen_1_02i::game::VaultZenRequest,
    ) -> Flow {
        let withdrawing = request.mode == 1;
        if request.mode > 1 {
            return vault_zen_reply(0, 0, 0);
        }
        let Some(lease) = self
            .world
            .reserve_vault_action(playing.player, player_index, withdrawing)
            .await
        else {
            return vault_zen_reply(0, 0, 0);
        };
        if withdrawing && !lease.unlocked {
            return vault_zen_reply(0, 0, 0);
        }
        let snapshot = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await
        {
            Ok(VaultContentsLoad::Loaded(snapshot)) => snapshot,
            Ok(_) => return vault_zen_reply(0, 0, 0),
            Err(flow) => return flow,
        };
        let summary = storage::VaultSummary {
            position: lease.position,
            zen: u64::from(snapshot.vault_zen),
            has_pin: lease.has_pin,
        };
        if self.vault_packets(playing, summary, snapshot.clone()).is_none() || !lease.is_current() {
            return vault_zen_reply(0, 0, 0);
        }
        let fee = VaultFee::withdrawal(playing.level, true, lease.has_pin);
        let transfer = if withdrawing {
            VaultTransfer::withdraw(snapshot.carried_zen, snapshot.vault_zen, request.amount, fee)
        } else {
            VaultTransfer::deposit(snapshot.carried_zen, snapshot.vault_zen, request.amount)
        };
        let Ok(transfer) = transfer else {
            return vault_zen_reply(0, 0, 0);
        };
        let fee_source = if withdrawing {
            Some(match transfer.fee_source() {
                game::VaultFeeSource::Carried => VaultFeeSource::Carried,
                game::VaultFeeSource::Vault => VaultFeeSource::Vault,
            })
        } else {
            None
        };
        let change = if withdrawing {
            let Some(fee_source) = fee_source else {
                return vault_zen_reply(0, 0, 0);
            };
            VaultChange::WithdrawZen {
                amount: request.amount,
                fee: fee.amount(),
                fee_source,
            }
        } else {
            VaultChange::DepositZen { amount: request.amount }
        };
        let operation_id = match self.query(self.database.new_operation_id()).await {
            Ok(id) => id,
            Err(flow) => return flow,
        };
        let operation = VaultOperation {
            id: operation_id,
            character: snapshot.character,
            vault_position: snapshot.vault_position,
            balances: VaultBalanceChange {
                expected_carried: snapshot.carried_zen,
                carried: transfer.carried_zen(),
                expected_vault: snapshot.vault_zen,
                vault: transfer.vault_zen(),
            },
            change,
        };
        {
            let Ok(mut state) = playing.inventory.state.lock() else {
                return Flow::Close(CloseReason::Refused);
            };
            if state.vault_pending.is_some() || state.zen != u64::from(snapshot.carried_zen) {
                return Flow::Close(CloseReason::Refused);
            }
            state.vault_pending = Some(operation.clone());
        }
        let pending_id = operation.id;
        let guard = lease.guard();
        let expected = snapshot.clone();
        let outcome = match presence
            .apply_vault_operation(operation, move |current| {
                guard.load(Ordering::Acquire)
                    && current.character == expected.character
                    && current.vault_position == expected.vault_position
                    && current == &expected
            })
            .await
        {
            Ok(VaultOperationResult::Resolved(outcome)) => outcome,
            Ok(VaultOperationResult::NotPlaying | VaultOperationResult::VaultNotSelected) => {
                clear_vault_pending(playing, pending_id);
                return Flow::Close(CloseReason::Refused);
            }
            Ok(VaultOperationResult::IdConflict) => return Flow::Close(CloseReason::Refused),
            Err(problem) => {
                error!(%problem, "vault Zen operation failed");
                return Flow::Close(CloseReason::Refused);
            }
        };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, pending_id);
            return vault_zen_reply(0, 0, 0);
        }
        if !lease.is_current() {
            return Flow::Close(CloseReason::Refused);
        }
        let Ok(mut state) = playing.inventory.state.lock() else {
            return Flow::Close(CloseReason::Refused);
        };
        if state.zen != u64::from(snapshot.carried_zen)
            || state
                .vault_pending
                .as_ref()
                .is_none_or(|pending| pending.id != pending_id)
        {
            return Flow::Close(CloseReason::Refused);
        }
        state.zen = u64::from(transfer.carried_zen());
        state.vault_pending = None;
        vault_zen_reply(1, transfer.vault_zen(), transfer.carried_zen())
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

    fn vault_packets(
        &self,
        playing: &Playing,
        summary: storage::VaultSummary,
        contents: storage::VaultOperationSnapshot,
    ) -> Option<Vec<Packet>> {
        if contents.character != playing.inventory.character || contents.vault_position != summary.position {
            return None;
        }
        let state = playing.inventory.state.lock().ok()?;
        if state.pending.is_some() || state.ground_pending.is_some() || state.vault_pending.is_some() {
            return None;
        }
        let carried_zen = u32::try_from(contents.carried_zen).ok()?;
        let vault_zen = u32::try_from(contents.vault_zen).ok()?;
        if state.zen != u64::from(carried_zen) || u64::from(vault_zen) != summary.zen {
            return None;
        }
        let mut seen = HashSet::new();
        let mut backpack_rows = Vec::new();
        let mut vault_rows = Vec::new();
        let mut items = Vec::new();
        let mut character_item_count = 0;
        for stored in &contents.items {
            if !seen.insert(stored.id) {
                return None;
            }
            let instance = vault_item_instance(stored)?;
            let definition = self.catalog.validate_instance(&instance).ok()?;
            if definition.size != stored.size
                || definition.client.group != stored.client_group
                || definition.client.number != stored.client_number
                || definition.client.level != stored.client_level
            {
                return None;
            }
            match stored.location {
                VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) if slot < 64 => {
                    character_item_count += 1;
                    let Some(current) = state.slots.get(&(slot + 12)) else {
                        return None;
                    };
                    if current.id != stored.id || current.instance != instance {
                        return None;
                    }
                    let origin = Grid::backpack().position(slot).ok()?;
                    backpack_rows.push((
                        stored.id,
                        origin,
                        Size {
                            width: stored.size[0],
                            height: stored.size[1],
                        },
                    ));
                }
                VaultItemLocation::Character(storage::ItemSlot::Equipment(slot)) if slot < 12 => {
                    character_item_count += 1;
                    let Some(current) = state.slots.get(&slot) else {
                        return None;
                    };
                    if current.id != stored.id || current.instance != instance {
                        return None;
                    }
                }
                VaultItemLocation::Vault(slot) if slot < 120 => {
                    let origin = Grid::vault().position(slot).ok()?;
                    vault_rows.push((
                        stored.id,
                        origin,
                        Size {
                            width: stored.size[0],
                            height: stored.size[1],
                        },
                    ));
                    let item = crate::profile::items::inventory_bytes(crate::profile::items::Item {
                        definition,
                        instance: &instance,
                    })
                    .ok()?;
                    items.push(protocol::profiles::webzen_1_02i::game::ContainerItemsItem {
                        slot,
                        item: item.to_vec(),
                    });
                }
                _ => return None,
            }
        }
        if character_item_count != state.slots.len() {
            return None;
        }
        Inventory::<storage::ItemId>::from_rows(Grid::backpack(), backpack_rows).ok()?;
        Inventory::<storage::ItemId>::from_rows(Grid::vault(), vault_rows).ok()?;
        items.sort_by_key(|item| item.slot);
        let window = (NpcWindow { window: 2 }).write().ok()?;
        let items = (ContainerItems { grid: 0, items }).write().ok()?;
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

fn vault_zen_reply(result: u8, vault_zen: u32, character_zen: u32) -> Flow {
    reply(
        VaultZenResult {
            result,
            vault_zen,
            character_zen,
        }
        .write(),
    )
}

fn vault_item_instance(item: &storage::VaultItemState) -> Option<ItemInstance> {
    let mut options = BTreeMap::new();
    for option in &item.options {
        let kind = OptionKind::from_key(&option.definition)?;
        if options.insert(kind, option.rank).is_some() {
            return None;
        }
    }
    Some(ItemInstance {
        definition: ItemKey(item.definition.clone()),
        level: item.level,
        durability: u8::try_from(item.durability).ok()?,
        options,
    })
}

fn valid_vault_pin(pin: u16) -> bool {
    if !(1..=9_999).contains(&pin) {
        return false;
    }
    let digits = format!("{pin:04}");
    !digits.bytes().all(|digit| digit == digits.as_bytes()[0])
}

fn clear_vault_pending(playing: &Playing, id: storage::OperationId) {
    if let Ok(mut state) = playing.inventory.state.lock()
        && state.vault_pending.as_ref().is_some_and(|pending| pending.id == id)
    {
        state.vault_pending = None;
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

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
    Database, GuardedVaultPinCheck, GuardedVaultPinRequest, Selection, StorageError, StoredCharacter,
    VaultBalanceChange, VaultChange, VaultContentsLoad, VaultFeeSource, VaultItemLocation, VaultOpen, VaultOperation,
    VaultOperationOutcome, VaultOperationRecovery, VaultOperationResult, VaultPinChange, VaultPinChangeResult,
    VaultPinCheck, VaultPinCheckResult, VaultPinRequest, VaultPosition, VaultSelection,
};
use tokio::sync::oneshot;
use tokio::time::Instant;
use tracing::{error, warn};

use crate::character_inventory::{CharacterInventory, InventoryLoadError, SharedInventory};
use crate::config::Config;
use crate::presence::{PresenceSession, Resume, RetainedSelection, SaveSettings, settings_packet};
use crate::profile::items::{Item, appearance_equipment, inventory_bytes};
use crate::profile::{direction, name_fits};

mod vault_transfer;

pub(crate) struct VerifiedVaultPinAction {
    pub(crate) action: protocol::profiles::webzen_1_02i::game::VaultPinAction,
    pub(crate) personal_code_verified: bool,
}

use crate::session::PlayerSlot;
use crate::world_thread::{ConnectionIdentity, PlayerPosition, ToWorld, VaultPublication, WorldHandle};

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
        let packets = match self.vault_packets(playing, summary, &contents) {
            Some(packets) => packets,
            None => {
                self.world.cancel_vault_open(playing.player, index, npc_index).await;
                error!("cannot validate account vault view");
                return Flow::Ignore;
            }
        };
        let published = self
            .world
            .publish_vault(
                ConnectionIdentity {
                    player: playing.player,
                    index,
                },
                VaultPublication {
                    npc_index,
                    packets,
                    summary,
                },
            )
            .await;
        if !published {
            self.world.cancel_vault_open(playing.player, index, npc_index).await;
        }
        Flow::Ignore
    }

    pub(crate) async fn vault_pin_action(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        verified: VerifiedVaultPinAction,
    ) -> Flow {
        let result = match verified.action.action {
            0 => match self
                .check_vault_pin(presence, playing, lease, verified.action.pin)
                .await
            {
                Ok(result) => result,
                Err(flow) => return flow,
            },
            1 | 2 => match self.change_vault_pin(presence, playing, lease, verified).await {
                Ok(result) => result,
                Err(flow) => return flow,
            },
            _ => 0x0b,
        };
        if !lease.is_current() {
            return Flow::Ignore;
        }
        reply(VaultPinResult { result }.write())
    }

    async fn check_vault_pin(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        pin: u16,
    ) -> Result<u8, Flow> {
        let authorization = GuardedVaultPinCheck {
            character: playing.inventory.character,
            check: VaultPinCheck {
                position: lease.position,
                extra_count: self.vault_extra_count,
                pin,
            },
        };
        let guard = lease.guard();
        match self
            .query(presence.check_vault_pin_guarded(authorization, move || guard.load(Ordering::Acquire)))
            .await?
        {
            VaultPinCheckResult::NoPin | VaultPinCheckResult::Unlocked => {
                if !lease.is_current() || !self.world.set_vault_state(lease, true, lease.has_pin).await {
                    return Err(Flow::Ignore);
                }
                Ok(if lease.has_pin { 0x0c } else { 0 })
            }
            VaultPinCheckResult::WrongPin | VaultPinCheckResult::InvalidPin => Ok(0x0a),
            _ => Err(Flow::Ignore),
        }
    }

    async fn change_vault_pin(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        verified: VerifiedVaultPinAction,
    ) -> Result<u8, Flow> {
        if !lease.unlocked || !lease.is_current() {
            return Ok(0x0b);
        }
        let change = match verified.action.action {
            1 if valid_vault_pin(verified.action.pin) => VaultPinChange::Set(verified.action.pin),
            1 => return Ok(0x0b),
            2 => VaultPinChange::Remove,
            _ => return Ok(0x0b),
        };
        let has_pin = verified.action.action == 1;
        let authorization = GuardedVaultPinRequest {
            character: playing.inventory.character,
            request: VaultPinRequest {
                position: lease.position,
                extra_count: self.vault_extra_count,
                change,
                personal_code_verified: verified.personal_code_verified,
                vault_unlocked: true,
            },
        };
        let guard = lease.guard();
        let result = self
            .query(presence.update_vault_pin_guarded(authorization, move || guard.load(Ordering::Acquire)))
            .await?;
        match result {
            VaultPinChangeResult::Changed => {
                if !lease.is_current() || !self.world.set_vault_state(lease, true, has_pin).await {
                    return Err(Flow::Ignore);
                }
                Ok(if has_pin { 0x0c } else { 0 })
            }
            VaultPinChangeResult::Unauthorized => Ok(0x0d),
            VaultPinChangeResult::Locked | VaultPinChangeResult::InvalidPin => Ok(0x0b),
            _ => Err(Flow::Ignore),
        }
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
        if snapshot.has_pin != lease.has_pin
            || self.vault_packets(playing, summary, &snapshot).is_none()
            || !lease.is_current()
        {
            return vault_zen_reply(0, 0, 0);
        }
        let fee = VaultFee::withdrawal(playing.level, true, snapshot.has_pin);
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
        let outcome =
            match Self::apply_guarded_vault_operation(presence, playing, &lease, snapshot.clone(), operation).await {
                Ok(Some(outcome)) => outcome,
                Ok(None) => return vault_zen_reply(0, 0, 0),
                Err(flow) => return flow,
            };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, operation_id);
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
                .is_none_or(|pending| pending.id != operation_id)
        {
            return Flow::Close(CloseReason::Refused);
        }
        state.zen = u64::from(transfer.carried_zen());
        state.vault_pending = None;
        vault_zen_reply(1, transfer.vault_zen(), transfer.carried_zen())
    }

    pub(super) async fn apply_guarded_vault_operation(
        presence: &PresenceSession,
        playing: &Playing,
        lease: &crate::world_thread::VaultWindowLease,
        snapshot: storage::VaultOperationSnapshot,
        operation: VaultOperation,
    ) -> Result<Option<VaultOperationOutcome>, Flow> {
        let operation_id = operation.id;
        {
            let mut state = playing
                .inventory
                .state
                .lock()
                .map_err(|_| Flow::Close(CloseReason::Refused))?;
            if state.economic_operation_is_pending() || state.zen != u64::from(snapshot.carried_zen) {
                return Err(Flow::Close(CloseReason::Refused));
            }
            state.vault_pending = Some(operation.clone());
        }
        let pending_operation = operation.clone();
        let guard = lease.guard();
        let expected = snapshot;
        match presence
            .apply_vault_operation(operation, move |current| {
                guard.load(Ordering::Acquire) && current == &expected
            })
            .await
        {
            Ok(VaultOperationResult::Resolved(outcome)) => Ok(Some(outcome)),
            Ok(VaultOperationResult::NotPlaying | VaultOperationResult::VaultNotSelected) => {
                clear_vault_pending(playing, operation_id);
                Err(Flow::Close(CloseReason::Refused))
            }
            Ok(VaultOperationResult::IdConflict) => Err(Flow::Close(CloseReason::Refused)),
            Err(problem) => {
                error!(%problem, "vault operation failed; resolving receipt");
                match presence.recover_vault_operation(&pending_operation).await {
                    Ok(VaultOperationRecovery::Resolved(outcome)) => Ok(Some(outcome)),
                    Ok(VaultOperationRecovery::NoReceipt) if lease.is_current() => {
                        clear_vault_pending(playing, operation_id);
                        Ok(None)
                    }
                    Ok(VaultOperationRecovery::NoReceipt) | Ok(VaultOperationRecovery::IdConflict) | Err(_) => {
                        Err(Flow::Close(CloseReason::Refused))
                    }
                }
            }
        }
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
        contents: &storage::VaultOperationSnapshot,
    ) -> Option<Vec<Packet>> {
        if contents.character != playing.inventory.character
            || contents.vault_position != summary.position
            || contents.has_pin != summary.has_pin
        {
            return None;
        }
        let state = playing.inventory.state.lock().ok()?;
        if state.pending.is_some() || state.economic_operation_is_pending() {
            return None;
        }
        let carried_zen = contents.carried_zen;
        let vault_zen = contents.vault_zen;
        if state.zen != u64::from(carried_zen) || u64::from(vault_zen) != summary.zen {
            return None;
        }
        let mut rows = VaultViewRows::default();
        for stored in &contents.items {
            let entry = validate_vault_view_item(&self.catalog, &state, stored)?;
            rows.add(stored.id, entry)?;
        }
        if rows.character_items != state.slots.len() {
            return None;
        }
        let mut vault_items = rows.validate_layout()?;
        vault_items.sort_by_key(|item| item.slot);
        let window = (NpcWindow { window: 2 }).write().ok()?;
        let items = (ContainerItems {
            grid: 0,
            items: vault_items,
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

#[derive(Default)]
struct VaultViewRows {
    seen: HashSet<storage::ItemId>,
    backpack: Vec<(storage::ItemId, game::inventory::Position, Size)>,
    vault: Vec<(storage::ItemId, game::inventory::Position, Size)>,
    vault_items: Vec<protocol::profiles::webzen_1_02i::game::ContainerItemsItem>,
    character_items: usize,
}

enum VaultViewEntry {
    Backpack(storage::ItemId, game::inventory::Position, Size),
    Equipment,
    Vault(
        storage::ItemId,
        game::inventory::Position,
        Size,
        protocol::profiles::webzen_1_02i::game::ContainerItemsItem,
    ),
}

impl VaultViewRows {
    fn add(&mut self, id: storage::ItemId, entry: VaultViewEntry) -> Option<()> {
        if !self.seen.insert(id) {
            return None;
        }
        match entry {
            VaultViewEntry::Backpack(id, position, size) => {
                self.backpack.push((id, position, size));
                self.character_items += 1;
            }
            VaultViewEntry::Equipment => self.character_items += 1,
            VaultViewEntry::Vault(id, position, size, packet) => {
                self.vault.push((id, position, size));
                self.vault_items.push(packet);
            }
        }
        Some(())
    }

    fn validate_layout(&self) -> Option<Vec<protocol::profiles::webzen_1_02i::game::ContainerItemsItem>> {
        Inventory::<storage::ItemId>::from_rows(Grid::backpack(), self.backpack.clone()).ok()?;
        Inventory::<storage::ItemId>::from_rows(Grid::vault(), self.vault.clone()).ok()?;
        Some(self.vault_items.clone())
    }
}

fn validate_vault_view_item(
    catalog: &ItemCatalog,
    state: &CharacterInventory,
    stored: &storage::VaultItemState,
) -> Option<VaultViewEntry> {
    let instance = vault_item_instance(stored)?;
    let definition = catalog.validate_instance(&instance).ok()?;
    if definition.size != stored.size
        || definition.client.group != stored.client_group
        || definition.client.number != stored.client_number
        || definition.client.level != stored.client_level
    {
        return None;
    }
    let size = Size {
        width: stored.size[0],
        height: stored.size[1],
    };
    match stored.location {
        VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) if slot < 64 => {
            let wire = crate::character_inventory::wire_slot(storage::ItemSlot::Inventory(slot)).ok()?;
            let current = state.slots.get(&wire)?;
            if current.id != stored.id || current.instance != instance {
                return None;
            }
            Some(VaultViewEntry::Backpack(
                stored.id,
                Grid::backpack().position(slot).ok()?,
                size,
            ))
        }
        VaultItemLocation::Character(storage::ItemSlot::Equipment(slot)) if slot < 12 => {
            let wire = crate::character_inventory::wire_slot(storage::ItemSlot::Equipment(slot)).ok()?;
            let current = state.slots.get(&wire)?;
            (current.id == stored.id && current.instance == instance).then_some(VaultViewEntry::Equipment)
        }
        VaultItemLocation::Vault(slot) if slot < 120 => {
            let bytes = inventory_bytes(Item {
                definition,
                instance: &instance,
            })
            .ok()?;
            let packet = protocol::profiles::webzen_1_02i::game::ContainerItemsItem {
                slot,
                item: bytes.to_vec(),
            };
            Some(VaultViewEntry::Vault(
                stored.id,
                Grid::vault().position(slot).ok()?,
                size,
                packet,
            ))
        }
        _ => None,
    }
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

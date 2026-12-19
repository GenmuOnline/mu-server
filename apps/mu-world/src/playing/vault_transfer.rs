use game::inventory::{Grid, Inventory, Size};
use protocol::profiles::webzen_1_02i::game::{MoveItem, MoveItemResult, VaultZenResult};
use runtime::{CloseReason, Flow};
use storage::{
    VaultBalanceChange, VaultChange, VaultFeeSource, VaultItemExpectation, VaultItemLocation, VaultItemMove,
    VaultOperation, VaultOperationOutcome, VaultOperationResult,
};

use super::{Playing, PlayingService, clear_vault_pending, vault_item_instance};
use crate::character_inventory::CharacterItem;
use crate::presence::PresenceSession;
use crate::profile::items::{Item, inventory_bytes};
use tracing::error;

struct PlannedItem {
    id: storage::ItemId,
    definition: String,
    level: u8,
    durability: u16,
    options: Vec<storage::StoredItemOption>,
    size: [u8; 2],
    source: VaultItemLocation,
    target: VaultItemLocation,
    instance: game::items::ItemInstance,
    bytes: [u8; 7],
}

impl PlayingService {
    pub(crate) async fn vault_item_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        request: MoveItem,
    ) -> Flow {
        let Some(withdrawing) = transfer_direction(&request) else {
            return rejected_move();
        };
        let Some(lease) = self
            .world
            .reserve_vault_action(playing.player, player_index, withdrawing)
            .await
        else {
            return rejected_move();
        };
        let snapshot = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await
        {
            Ok(storage::VaultContentsLoad::Loaded(snapshot)) => snapshot,
            Ok(_) => return rejected_move(),
            Err(flow) => return flow,
        };
        let summary = storage::VaultSummary {
            position: lease.position,
            zen: u64::from(snapshot.vault_zen),
            has_pin: lease.has_pin,
        };
        if self.vault_packets(playing, summary, snapshot.clone()).is_none()
            || !lease.is_current()
            || snapshot.items_locked
        {
            return rejected_move();
        }
        let Some(item) = plan_item(self, &snapshot, &request) else {
            return rejected_move();
        };
        let Some((balances, fee, fee_source)) = item_fee(playing, &snapshot, withdrawing, lease.has_pin) else {
            return rejected_move();
        };
        let id = match self.query(self.database.new_operation_id()).await {
            Ok(id) => id,
            Err(flow) => return flow,
        };
        let operation = move_operation(id, &snapshot, &item, balances, fee, fee_source);
        let operation_id = operation.id;
        let outcome = match apply_item_operation(presence, playing, &lease, snapshot.clone(), operation).await {
            Ok(outcome) => outcome,
            Err(flow) => return flow,
        };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, operation_id);
            return rejected_move();
        }
        if !lease.is_current() {
            return Flow::Close(CloseReason::Refused);
        }
        if !install_item(
            playing,
            &request,
            withdrawing,
            &item,
            balances,
            operation_id,
            snapshot.carried_zen,
        ) {
            return Flow::Close(CloseReason::Refused);
        }
        send_item_result(request.target_slot, item.bytes, balances, snapshot.vault_zen)
    }
}

fn transfer_direction(request: &MoveItem) -> Option<bool> {
    if request.source_container == request.target_container {
        return None;
    }
    match (request.source_container, request.target_container) {
        (0, 2) => Some(false),
        (2, 0) => Some(true),
        _ => None,
    }
}

fn move_operation(
    id: storage::OperationId,
    snapshot: &storage::VaultOperationSnapshot,
    item: &PlannedItem,
    balances: VaultBalanceChange,
    fee: u32,
    fee_source: Option<VaultFeeSource>,
) -> VaultOperation {
    VaultOperation {
        id,
        character: snapshot.character,
        vault_position: snapshot.vault_position,
        balances,
        change: VaultChange::MoveItem {
            movement: VaultItemMove {
                id: item.id,
                from: item.source,
                to: item.target,
                expected: VaultItemExpectation {
                    definition: item.definition.clone(),
                    level: item.level,
                    durability: item.durability,
                    options: item.options.clone(),
                    size: item.size,
                },
            },
            fee,
            fee_source,
        },
    }
}

fn item_fee(
    playing: &Playing,
    snapshot: &storage::VaultOperationSnapshot,
    withdrawing: bool,
    has_pin: bool,
) -> Option<(VaultBalanceChange, u32, Option<VaultFeeSource>)> {
    let unchanged = VaultBalanceChange {
        expected_carried: snapshot.carried_zen,
        carried: snapshot.carried_zen,
        expected_vault: snapshot.vault_zen,
        vault: snapshot.vault_zen,
    };
    if !withdrawing {
        return Some((unchanged, 0, None));
    }
    let fee = game::VaultFee::withdrawal(playing.level, true, has_pin);
    let transfer = game::VaultTransfer::withdraw_item(snapshot.carried_zen, snapshot.vault_zen, fee).ok()?;
    let source = match transfer.fee_source() {
        game::VaultFeeSource::Carried => VaultFeeSource::Carried,
        game::VaultFeeSource::Vault => VaultFeeSource::Vault,
    };
    Some((
        VaultBalanceChange {
            expected_carried: snapshot.carried_zen,
            carried: transfer.carried_zen(),
            expected_vault: snapshot.vault_zen,
            vault: transfer.vault_zen(),
        },
        fee.amount(),
        Some(source),
    ))
}

async fn apply_item_operation(
    presence: &PresenceSession,
    playing: &Playing,
    lease: &crate::world_thread::VaultWindowLease,
    snapshot: storage::VaultOperationSnapshot,
    operation: VaultOperation,
) -> Result<VaultOperationOutcome, Flow> {
    let operation_id = operation.id;
    let pending_operation = operation.clone();
    {
        let mut state = playing
            .inventory
            .state
            .lock()
            .map_err(|_| Flow::Close(CloseReason::Refused))?;
        if state.vault_pending.is_some() || state.zen != u64::from(snapshot.carried_zen) {
            return Err(Flow::Close(CloseReason::Refused));
        }
        state.vault_pending = Some(operation.clone());
    }
    let guard = lease.guard();
    let expected = snapshot;
    let applied = presence
        .apply_vault_operation(operation, move |current| {
            guard.load(std::sync::atomic::Ordering::Acquire) && current == &expected
        })
        .await;
    match applied {
        Ok(VaultOperationResult::Resolved(outcome)) => Ok(outcome),
        Ok(VaultOperationResult::NotPlaying | VaultOperationResult::VaultNotSelected) => {
            clear_vault_pending(playing, operation_id);
            Err(Flow::Close(CloseReason::Refused))
        }
        Ok(VaultOperationResult::IdConflict) => Err(Flow::Close(CloseReason::Refused)),
        Err(problem) => {
            error!(%problem, "vault item operation failed; resolving receipt");
            match presence.recover_vault_operation(&pending_operation).await {
                Ok(storage::VaultOperationRecovery::Resolved(outcome)) => Ok(outcome),
                Ok(storage::VaultOperationRecovery::NoReceipt) if lease.is_current() => {
                    clear_vault_pending(playing, operation_id);
                    Err(rejected_move())
                }
                Ok(storage::VaultOperationRecovery::NoReceipt) => Err(Flow::Close(CloseReason::Refused)),
                Ok(storage::VaultOperationRecovery::IdConflict) | Err(_) => Err(Flow::Close(CloseReason::Refused)),
            }
        }
    }
}

fn install_item(
    playing: &Playing,
    request: &MoveItem,
    withdrawing: bool,
    item: &PlannedItem,
    balances: VaultBalanceChange,
    operation_id: storage::OperationId,
    expected_zen: u32,
) -> bool {
    let Ok(mut state) = playing.inventory.state.lock() else {
        return false;
    };
    if state.zen != u64::from(expected_zen)
        || state
            .vault_pending
            .as_ref()
            .is_none_or(|pending| pending.id != operation_id)
    {
        return false;
    }
    if withdrawing {
        let Ok(origin) = Grid::backpack().position(request.target_slot.saturating_sub(12)) else {
            return false;
        };
        if state
            .backpack
            .place(
                item.id,
                origin,
                Size {
                    width: item.size[0],
                    height: item.size[1],
                },
            )
            .is_err()
        {
            return false;
        }
        state.slots.insert(
            request.target_slot,
            CharacterItem {
                id: item.id,
                instance: item.instance.clone(),
            },
        );
    } else if state.slots.remove(&request.source_slot).is_none() || state.backpack.remove(item.id).is_err() {
        return false;
    }
    state.zen = u64::from(balances.carried);
    state.vault_pending = None;
    true
}

fn send_item_result(slot: u8, bytes: [u8; 7], balances: VaultBalanceChange, prior_vault: u32) -> Flow {
    let Ok(item_result) = (MoveItemResult {
        result: 0,
        slot,
        item: bytes.to_vec(),
    })
    .write() else {
        return Flow::Close(CloseReason::CannotSend);
    };
    let mut packets = vec![item_result];
    if balances.carried != balances.expected_carried || balances.vault != prior_vault {
        let Ok(zen) = (VaultZenResult {
            result: 1,
            vault_zen: balances.vault,
            character_zen: balances.carried,
        })
        .write() else {
            return Flow::Close(CloseReason::CannotSend);
        };
        packets.push(zen);
    }
    Flow::Reply(packets)
}

fn plan_item<'a>(
    service: &PlayingService,
    snapshot: &'a storage::VaultOperationSnapshot,
    request: &MoveItem,
) -> Option<PlannedItem> {
    let (source, target) = match (request.source_container, request.target_container) {
        (0, 2) if request.source_slot >= 12 => (
            VaultItemLocation::Character(storage::ItemSlot::Inventory(request.source_slot - 12)),
            VaultItemLocation::Vault(request.target_slot),
        ),
        (2, 0) if (12..=75).contains(&request.target_slot) => (
            VaultItemLocation::Vault(request.source_slot),
            VaultItemLocation::Character(storage::ItemSlot::Inventory(request.target_slot - 12)),
        ),
        _ => return None,
    };
    let item = snapshot.items.iter().find(|item| item.location == source)?;
    let instance = vault_item_instance(item)?;
    let definition = service.catalog.validate_instance(&instance).ok()?;
    let bytes = inventory_bytes(Item {
        definition,
        instance: &instance,
    })
    .ok()?;
    if !matches_item_cursor(&request.item, &bytes) {
        return None;
    }
    validate_item_layout(snapshot, item, target)?;
    Some(PlannedItem {
        id: item.id,
        definition: item.definition.clone(),
        level: item.level,
        durability: item.durability,
        options: item.options.clone(),
        size: item.size,
        source,
        target,
        instance,
        bytes,
    })
}

fn validate_item_layout(
    snapshot: &storage::VaultOperationSnapshot,
    item: &storage::VaultItemState,
    target: VaultItemLocation,
) -> Option<()> {
    let (mut backpack, mut vault) = load_transfer_layout(snapshot)?;
    move_item_between_grids(item, target, &mut backpack, &mut vault)
}

fn load_transfer_layout(
    snapshot: &storage::VaultOperationSnapshot,
) -> Option<(Inventory<storage::ItemId>, Inventory<storage::ItemId>)> {
    let mut backpack = Inventory::new(Grid::backpack());
    let mut vault = Inventory::new(Grid::vault());
    for item in &snapshot.items {
        let size = Size {
            width: item.size[0],
            height: item.size[1],
        };
        match item.location {
            VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) => {
                backpack
                    .place(item.id, Grid::backpack().position(slot).ok()?, size)
                    .ok()?;
            }
            VaultItemLocation::Vault(slot) => {
                vault.place(item.id, Grid::vault().position(slot).ok()?, size).ok()?;
            }
            VaultItemLocation::Character(storage::ItemSlot::Equipment(_)) => {}
        }
    }
    Some((backpack, vault))
}

fn move_item_between_grids(
    item: &storage::VaultItemState,
    target: VaultItemLocation,
    backpack: &mut Inventory<storage::ItemId>,
    vault: &mut Inventory<storage::ItemId>,
) -> Option<()> {
    let size = Size {
        width: item.size[0],
        height: item.size[1],
    };
    match target {
        VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) => {
            vault.remove(item.id).ok()?;
            backpack
                .place(item.id, Grid::backpack().position(slot).ok()?, size)
                .ok()?;
        }
        VaultItemLocation::Vault(slot) => {
            backpack.remove(item.id).ok()?;
            vault.place(item.id, Grid::vault().position(slot).ok()?, size).ok()?;
        }
        VaultItemLocation::Character(storage::ItemSlot::Equipment(_)) => return None,
    }
    Some(())
}

fn matches_item_cursor(cursor: &[u8], actual: &[u8; 7]) -> bool {
    cursor.len() == 7
        && cursor[..2] == actual[..2]
        && cursor[3] & 0x40 == actual[3] & 0x40
        && cursor[5] >> 4 == actual[5] >> 4
}

fn rejected_move() -> Flow {
    match (MoveItemResult {
        result: 0xff,
        slot: 0,
        item: vec![0; 7],
    })
    .write()
    {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(_) => Flow::Close(CloseReason::CannotSend),
    }
}

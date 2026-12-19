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

impl PlayingService {
    pub(crate) async fn vault_item_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        request: MoveItem,
    ) -> Flow {
        if request.source_container == request.target_container
            || !matches!((request.source_container, request.target_container), (0, 2) | (2, 0))
        {
            return rejected_move();
        }
        let withdrawing = request.source_container == 2;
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
        let Some((item, source_storage, target_storage, instance, item_bytes)) = plan_item(self, &snapshot, &request)
        else {
            return rejected_move();
        };
        let (balances, fee, fee_source) = if withdrawing {
            let fee = game::VaultFee::withdrawal(playing.level, true, lease.has_pin);
            let Ok(transfer) = game::VaultTransfer::withdraw_item(snapshot.carried_zen, snapshot.vault_zen, fee) else {
                return rejected_move();
            };
            let source = match transfer.fee_source() {
                game::VaultFeeSource::Carried => VaultFeeSource::Carried,
                game::VaultFeeSource::Vault => VaultFeeSource::Vault,
            };
            (
                VaultBalanceChange {
                    expected_carried: snapshot.carried_zen,
                    carried: transfer.carried_zen(),
                    expected_vault: snapshot.vault_zen,
                    vault: transfer.vault_zen(),
                },
                fee.amount(),
                Some(source),
            )
        } else {
            (
                VaultBalanceChange {
                    expected_carried: snapshot.carried_zen,
                    carried: snapshot.carried_zen,
                    expected_vault: snapshot.vault_zen,
                    vault: snapshot.vault_zen,
                },
                0,
                None,
            )
        };
        let id = match self.query(self.database.new_operation_id()).await {
            Ok(id) => id,
            Err(flow) => return flow,
        };
        let operation = VaultOperation {
            id,
            character: snapshot.character,
            vault_position: snapshot.vault_position,
            balances,
            change: VaultChange::MoveItem {
                movement: VaultItemMove {
                    id: item.id,
                    from: source_storage,
                    to: target_storage,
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
        };
        let operation_id = operation.id;
        {
            let Ok(mut state) = playing.inventory.state.lock() else {
                return Flow::Close(CloseReason::Refused);
            };
            if state.vault_pending.is_some() || state.zen != u64::from(snapshot.carried_zen) {
                return Flow::Close(CloseReason::Refused);
            }
            state.vault_pending = Some(operation.clone());
        }
        let guard = lease.guard();
        let expected = snapshot.clone();
        let outcome = match presence
            .apply_vault_operation(operation, move |current| {
                guard.load(std::sync::atomic::Ordering::Acquire) && current == &expected
            })
            .await
        {
            Ok(VaultOperationResult::Resolved(outcome)) => outcome,
            Ok(VaultOperationResult::NotPlaying | VaultOperationResult::VaultNotSelected) => {
                clear_vault_pending(playing, operation_id);
                return Flow::Close(CloseReason::Refused);
            }
            Ok(VaultOperationResult::IdConflict) => return Flow::Close(CloseReason::Refused),
            Err(problem) => {
                error!(%problem, "vault item operation failed");
                return Flow::Close(CloseReason::Refused);
            }
        };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, operation_id);
            return rejected_move();
        }
        if !lease.is_current() {
            return Flow::Close(CloseReason::Refused);
        }
        let mut state = match playing.inventory.state.lock() {
            Ok(state) => state,
            Err(_) => return Flow::Close(CloseReason::Refused),
        };
        if state.zen != u64::from(snapshot.carried_zen)
            || state
                .vault_pending
                .as_ref()
                .is_none_or(|pending| pending.id != operation_id)
        {
            return Flow::Close(CloseReason::Refused);
        }
        if withdrawing {
            let target = request.target_slot;
            let Ok(origin) = Grid::backpack().position(target.saturating_sub(12)) else {
                return rejected_move();
            };
            let Ok(()) = state.backpack.place(
                item.id,
                origin,
                Size {
                    width: item.size[0],
                    height: item.size[1],
                },
            ) else {
                return Flow::Close(CloseReason::Refused);
            };
            state.slots.insert(target, CharacterItem { id: item.id, instance });
        } else {
            let source = request.source_slot;
            if state.slots.remove(&source).is_none() || state.backpack.remove(item.id).is_err() {
                return Flow::Close(CloseReason::Refused);
            }
        }
        state.zen = u64::from(balances.carried);
        state.vault_pending = None;
        drop(state);
        let result = MoveItemResult {
            result: 0,
            slot: request.target_slot,
            item: item_bytes.to_vec(),
        };
        let Ok(item_result) = result.write() else {
            return Flow::Close(CloseReason::CannotSend);
        };
        let mut packets = vec![item_result];
        if balances.carried != snapshot.carried_zen || balances.vault != snapshot.vault_zen {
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
}

fn plan_item<'a>(
    service: &PlayingService,
    snapshot: &'a storage::VaultOperationSnapshot,
    request: &MoveItem,
) -> Option<(
    &'a storage::VaultItemState,
    VaultItemLocation,
    VaultItemLocation,
    game::items::ItemInstance,
    [u8; 7],
)> {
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
    let mut backpack = Inventory::new(Grid::backpack());
    let mut vault = Inventory::new(Grid::vault());
    for stored in &snapshot.items {
        let size = Size {
            width: stored.size[0],
            height: stored.size[1],
        };
        match stored.location {
            VaultItemLocation::Character(storage::ItemSlot::Inventory(slot)) => {
                backpack
                    .place(stored.id, Grid::backpack().position(slot).ok()?, size)
                    .ok()?;
            }
            VaultItemLocation::Vault(slot) => {
                vault.place(stored.id, Grid::vault().position(slot).ok()?, size).ok()?;
            }
            VaultItemLocation::Character(storage::ItemSlot::Equipment(_)) => {}
        }
    }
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
    Some((item, source, target, instance, bytes))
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

use crate::vault_fee::VaultFees;
use game::VaultFee;
use game::VaultTransferError;
use game::inventory::{Grid, Inventory, Size};
use muna::VaultWithdrawalKind;
use protocol::profiles::custom_1_02_09::game::{MoveItem, MoveItemResult, VaultZenResult};
use runtime::{CloseReason, Flow};
use storage::{
    VaultBalanceChange, VaultChange, VaultFeeSource, VaultItemExpectation, VaultItemLocation, VaultItemMove,
    VaultOperation, VaultOperationOutcome,
};

use super::{Playing, PlayingService, VaultActionContext, clear_vault_pending, vault_item_instance};
use crate::character_inventory::CharacterItem;
use crate::presence::PresenceSession;
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::VaultActionRefusal;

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

struct PreparedVaultItem {
    lease: crate::world_thread::VaultWindowLease,
    live: crate::presence::VaultActionGuard,
    snapshot: storage::VaultOperationSnapshot,
    item: PlannedItem,
    withdrawing: bool,
    balances: VaultBalanceChange,
    fee: u32,
    fee_source: Option<VaultFeeSource>,
    operation_id: storage::OperationId,
}

struct ItemOperationPlan<'a> {
    id: storage::OperationId,
    snapshot: &'a storage::VaultOperationSnapshot,
    item: &'a PlannedItem,
    balances: VaultBalanceChange,
    fee: u32,
    fee_source: Option<VaultFeeSource>,
}

struct ItemInstall<'a> {
    request: &'a MoveItem,
    withdrawing: bool,
    item: &'a PlannedItem,
    balances: VaultBalanceChange,
    operation_id: storage::OperationId,
    expected_zen: u32,
}

impl PlayingService {
    pub(crate) async fn vault_item_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        player_index: u16,
        request: MoveItem,
    ) -> Flow {
        // Taken before the first wait: the withdrawal pays what the rules then in force say.
        let revision = self.published.current();
        // Wear is saved before the rows are read and stays frozen until the transfer ends.
        let Some(_hold) = presence.hold_wear().await else {
            return rejected_move();
        };
        let quoting = (player_index, &revision.vault_fees);
        self.held_vault_transfer(presence, playing, quoting, request).await
    }

    async fn held_vault_transfer(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        quoting: (u16, &VaultFees),
        request: MoveItem,
    ) -> Flow {
        let prepared = match self.prepare_vault_item(presence, playing, quoting, &request).await {
            Ok(prepared) => prepared,
            Err(flow) => return flow,
        };
        let operation = move_operation(ItemOperationPlan {
            id: prepared.operation_id,
            snapshot: &prepared.snapshot,
            item: &prepared.item,
            balances: prepared.balances,
            fee: prepared.fee,
            fee_source: prepared.fee_source,
        });
        let operation_id = operation.id;
        let context = VaultActionContext {
            lease: &prepared.lease,
            live: prepared.live.clone(),
        };
        let outcome = match PlayingService::apply_guarded_vault_operation(
            presence,
            playing,
            &context,
            prepared.snapshot.clone(),
            operation,
        )
        .await
        {
            Ok(Some(outcome)) => outcome,
            Ok(None) => return rejected_move(),
            Err(flow) => return flow,
        };
        if outcome != VaultOperationOutcome::Applied {
            clear_vault_pending(playing, operation_id);
            return rejected_move();
        }
        // The commit is a fact: install it before judging the window, which a death closes.
        if !install_item(
            playing,
            &ItemInstall {
                request: &request,
                withdrawing: prepared.withdrawing,
                item: &prepared.item,
                balances: prepared.balances,
                operation_id,
                expected_zen: prepared.snapshot.carried_zen,
            },
        ) {
            return Flow::Close(CloseReason::Refused);
        }
        if !prepared.lease.is_current() {
            return Flow::Close(CloseReason::Refused);
        }
        send_item_result(
            request.target_slot,
            if prepared.withdrawing { 0 } else { 2 },
            prepared.item.bytes,
            prepared.balances,
            prepared.snapshot.vault_zen,
        )
    }

    async fn prepare_vault_item(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        (player_index, fees): (u16, &VaultFees),
        request: &MoveItem,
    ) -> Result<PreparedVaultItem, Flow> {
        let Ok(live) = presence.vault_action_guard().await else {
            return Err(rejected_move());
        };
        if !live.is_current() {
            return Err(rejected_move());
        }
        let Some(withdrawing) = transfer_direction(request) else {
            return Err(rejected_move());
        };
        let lease = match self
            .world
            .reserve_vault_action(playing.player, player_index, withdrawing)
            .await
        {
            Ok(lease) => lease,
            Err(VaultActionRefusal::Locked) => return Err(self.locked_vault_refusal(rejected_move())),
            Err(VaultActionRefusal::Unavailable) => return Err(rejected_move()),
        };
        let snapshot = match self
            .query(presence.load_selected_vault_contents(self.vault_extra_count))
            .await?
        {
            storage::VaultContentsLoad::Loaded(snapshot) => snapshot,
            _ => return Err(rejected_move()),
        };
        let summary = storage::VaultSummary {
            position: lease.position,
            zen: u64::from(snapshot.vault_zen),
            has_pin: lease.has_pin,
        };
        if snapshot.has_pin != lease.has_pin
            || self.vault_packets(playing, summary, &snapshot).is_none()
            || !lease.is_current()
            || snapshot.items_locked
        {
            return Err(rejected_move());
        }
        let Some(item) = plan_item(self, &snapshot, request) else {
            return Err(rejected_move());
        };
        if !withdrawing && live.owes_death_item(item.id) {
            return Err(rejected_move());
        }
        let (balances, fee, fee_source) = self
            .quote_item_change((playing.inventory.live.level(), fees), &snapshot, withdrawing)
            .await?;
        let operation_id = self.query(self.database.new_operation_id()).await?;
        Ok(PreparedVaultItem {
            lease,
            live,
            snapshot,
            item,
            withdrawing,
            balances,
            fee,
            fee_source,
            operation_id,
        })
    }

    async fn quote_item_change(
        &self,
        (level, fees): (u16, &VaultFees),
        snapshot: &storage::VaultOperationSnapshot,
        withdrawing: bool,
    ) -> Result<(VaultBalanceChange, u32, Option<VaultFeeSource>), Flow> {
        let fee = if withdrawing {
            fees.quote(level, snapshot.has_pin, VaultWithdrawalKind::Item)
                .await
                .ok_or_else(rejected_move)?
        } else {
            VaultFee::fixed(0)
        };
        item_fee(snapshot, withdrawing, fee).map_err(|problem| self.vault_fee_refusal(rejected_move(), problem, fee))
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

fn move_operation(plan: ItemOperationPlan<'_>) -> VaultOperation {
    VaultOperation {
        id: plan.id,
        character: plan.snapshot.character,
        vault_position: plan.snapshot.vault_position,
        balances: plan.balances,
        change: VaultChange::MoveItem {
            movement: VaultItemMove {
                id: plan.item.id,
                from: plan.item.source,
                to: plan.item.target,
                expected: VaultItemExpectation {
                    definition: plan.item.definition.clone(),
                    level: plan.item.level,
                    durability: plan.item.durability,
                    options: plan.item.options.clone(),
                    size: plan.item.size,
                },
            },
            fee: plan.fee,
            fee_source: plan.fee_source,
        },
    }
}

fn item_fee(
    snapshot: &storage::VaultOperationSnapshot,
    withdrawing: bool,
    fee: VaultFee,
) -> Result<(VaultBalanceChange, u32, Option<VaultFeeSource>), VaultTransferError> {
    let unchanged = VaultBalanceChange {
        expected_carried: snapshot.carried_zen,
        carried: snapshot.carried_zen,
        expected_vault: snapshot.vault_zen,
        vault: snapshot.vault_zen,
    };
    if !withdrawing || fee.amount() == 0 {
        return Ok((unchanged, 0, None));
    }
    let transfer = game::VaultTransfer::withdraw_item(snapshot.carried_zen, snapshot.vault_zen, fee)?;
    let source = match transfer.fee_source() {
        game::VaultFeeSource::Carried => VaultFeeSource::Carried,
        game::VaultFeeSource::Vault => VaultFeeSource::Vault,
    };
    Ok((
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

fn install_item(playing: &Playing, install: &ItemInstall<'_>) -> bool {
    let Ok(mut state) = playing.inventory.state.lock() else {
        return false;
    };
    if state.zen != u64::from(install.expected_zen)
        || state
            .vault_pending
            .as_ref()
            .is_none_or(|pending| pending.id != install.operation_id)
    {
        return false;
    }
    if install.withdrawing {
        let Ok(origin) = Grid::backpack().position(install.request.target_slot.saturating_sub(12)) else {
            return false;
        };
        if state
            .backpack
            .place(
                install.item.id,
                origin,
                Size {
                    width: install.item.size[0],
                    height: install.item.size[1],
                },
            )
            .is_err()
        {
            return false;
        }
        state.slots.insert(
            install.request.target_slot,
            CharacterItem {
                id: install.item.id,
                instance: install.item.instance.clone(),
            },
        );
    } else if state.slots.remove(&install.request.source_slot).is_none()
        || state.backpack.remove(install.item.id).is_err()
    {
        return false;
    }
    state.zen = u64::from(install.balances.carried);
    state.vault_pending = None;
    true
}

fn send_item_result(slot: u8, result: u8, bytes: [u8; 7], balances: VaultBalanceChange, prior_vault: u32) -> Flow {
    let Ok(item_result) = (MoveItemResult {
        result,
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

fn plan_item(
    service: &PlayingService,
    snapshot: &storage::VaultOperationSnapshot,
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

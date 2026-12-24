//! Turns what a monster left into the property of whoever picks it up, exactly once.

use game::MAX_CARRIED_ZEN;
use game::inventory::Size;
use game::items::ItemInstance;
use protocol::profiles::custom_1_02_09::game::{PickUpResult, ZenBalance};
use runtime::{CloseReason, Flow};
use storage::{InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, OperationId, ZenChange};
use tracing::warn;

use super::ground::{GroundAttempt, cancellable_attempt, invalidate_inventory};
use super::shop::{free_backpack_cell, new_item};
use super::{Played, Presence, database_deadline};
use crate::character_inventory::CharacterInventory;
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::{GroundPickupLease, LootGoods};

/// What the client is told once the pickup is saved.
enum Reply {
    Item { slot: u8, bytes: [u8; 7] },
    Zen(u32),
}

impl Reply {
    fn flow(&self) -> Flow {
        let packet = match *self {
            Self::Item { slot, bytes } => PickUpResult {
                result: slot,
                item: bytes,
            }
            .write(),
            Self::Zen(zen) => ZenBalance { zen }.write(),
        };
        packet.map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
    }
}

fn refused() -> Flow {
    PickUpResult {
        result: 0xff,
        item: [0; 7],
    }
    .write()
    .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

impl Presence {
    /// The floor stays reserved until it is known whether the operation committed.
    pub(super) async fn pick_up_loot(
        &self,
        played: &Played,
        (id, lease, goods): (OperationId, GroundPickupLease, LootGoods),
        attempt: GroundAttempt,
    ) -> Flow {
        let Some((changes, reply)) = plan(played, &goods) else {
            let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
            let _ = self.0.world.release_ground_movement(played.player, lease.movement);
            let _ = attempt.released.send(());
            return refused();
        };
        let operation = InventoryOperation { id, changes };
        self.attempt_loot(played, &operation, &attempt).await;
        let _ = self.0.world.release_ground_movement(played.player, lease.movement);
        let _ = attempt.released.send(());
        self.resolve_loot(played, &lease, &operation, &reply).await
    }

    async fn attempt_loot(&self, played: &Played, operation: &InventoryOperation, attempt: &GroundAttempt) {
        let participants = [InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token: attempt.token,
        }];
        let query = self
            .0
            .database
            .apply_checked_inventory_operation(operation, &participants, |inventories| {
                self.may_save_loot(played, inventories)
            });
        let query = database_deadline(self.0.limits.database_timeout, "loot pickup", query);
        if let Some(Err(error)) = cancellable_attempt(&attempt.cancel, query).await {
            warn!(%error, id = ?operation.id, "resolving loot pickup");
        }
    }

    // Checked again with the rows locked: the plan was made before them.
    fn may_save_loot(&self, played: &Played, inventories: &[storage::StoredInventory]) -> bool {
        let [inventory] = inventories else { return false };
        self.economy_open()
            && !played.progress.stale.is_completed()
            && played
                .inventory
                .state
                .lock()
                .is_ok_and(|state| state.matches(inventory))
    }

    async fn resolve_loot(
        &self,
        played: &Played,
        lease: &GroundPickupLease,
        operation: &InventoryOperation,
        reply: &Reply,
    ) -> Flow {
        let Some(receipt) = self.wait_loot_receipt(operation).await else {
            return Flow::Close(CloseReason::Shutdown);
        };
        let (outcome, inventories) = match receipt {
            storage::InventoryReconciliation::NotCommitted => (None, Vec::new()),
            storage::InventoryReconciliation::Resolved { outcome, inventories } => (Some(outcome), inventories),
            storage::InventoryReconciliation::IdConflict => {
                let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
                return Flow::Close(CloseReason::Refused);
            }
        };
        let applied = matches!(outcome, Some(InventoryOutcome::Applied { .. }));
        let settled = self.0.world.finish_ground_pickup(lease.reservation, applied).await;
        let unchanged = match outcome {
            Some(_) => self.replace_inventory(played, inventories),
            None => Some(true),
        };
        match unchanged {
            Some(_) if !settled => {}
            Some(_) if applied => return reply.flow(),
            Some(true) => return refused(),
            // A refusal that found other data: the client shows a balance or items that are gone.
            Some(false) => return Flow::Close(CloseReason::Refused),
            None => {}
        }
        invalidate_inventory(played);
        Flow::Close(CloseReason::Refused)
    }

    async fn wait_loot_receipt(&self, operation: &InventoryOperation) -> Option<storage::InventoryReconciliation> {
        loop {
            let query = self.0.database.reconcile_inventory_operation(operation);
            match database_deadline(self.0.limits.database_timeout, "recover loot pickup", query).await {
                Ok(receipt) => return Some(receipt),
                Err(error) => warn!(%error, id = ?operation.id, "loot pickup is still uncertain"),
            }
            if !self.ground_retry_wait().await {
                return None;
            }
        }
    }
}

/// `None` when it does not fit: no room in the backpack, or the balance would pass the cap.
fn plan(played: &Played, goods: &LootGoods) -> Option<(Vec<InventoryChange>, Reply)> {
    let state = played.inventory.state.lock().ok()?;
    let character = played.character.id;
    match goods {
        LootGoods::Item { instance, .. } => {
            let (cell, bytes) = item_cell(&state, instance)?;
            let item = new_item(cell, instance);
            let reply = Reply::Item { slot: cell + 12, bytes };
            Some((vec![InventoryChange::Create { character, item }], reply))
        }
        LootGoods::Zen(amount) => {
            let balance = state
                .zen
                .checked_add(u64::from(amount.get()))
                .filter(|balance| *balance <= u64::from(MAX_CARRIED_ZEN))?;
            let change = InventoryChange::SetZen(ZenChange {
                character,
                expected: state.zen,
                balance,
            });
            Some((vec![change], Reply::Zen(u32::try_from(balance).ok()?)))
        }
    }
}

/// Where the item would go and how the backpack shows it.
fn item_cell(state: &CharacterInventory, instance: &ItemInstance) -> Option<(u8, [u8; 7])> {
    // Nobody can ever pick up such a drop, unlike one that only finds the backpack full.
    let definition = state
        .catalog
        .validate_instance(instance)
        .inspect_err(|error| warn!(%error, definition = %instance.definition.0, "loot cannot be saved"))
        .ok()?;
    let bytes = inventory_bytes(Item { definition, instance })
        .inspect_err(|error| warn!(%error, definition = %instance.definition.0, "loot cannot be shown"))
        .ok()?;
    let [width, height] = definition.size;
    Some((free_backpack_cell(state, Size { width, height })?, bytes))
}

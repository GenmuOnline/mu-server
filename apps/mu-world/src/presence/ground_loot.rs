//! Turns what a monster left into the property of whoever picks it up, exactly once.

use std::time::Duration;

use game::MAX_CARRIED_ZEN;
use game::inventory::Size;
use game::items::ItemInstance;
use protocol::profiles::custom_1_02_09::game::{PickUpResult, ZenBalance};
use runtime::{CloseReason, Flow, Outbox};
use storage::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryResult, OperationId, StorageError, StoredInventory, ZenChange,
};
use tokio::time::Instant;
use tracing::warn;

use super::ground::{GroundAttempt, cancellable_attempt, invalidate_inventory};
use super::shop::{free_backpack_cell, new_item};
use super::{Played, Presence, database_deadline};
use crate::character_inventory::CharacterInventory;
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::{GroundPickupLease, LootGoods};

/// What the world tells the connection that asked, and no other, once the pickup is saved.
enum Reply {
    Item { slot: u8, bytes: [u8; 7], asked: Outbox },
    Zen { asked: Outbox },
}

/// What became of the write of a pickup, once nothing can still change it.
enum Write {
    /// Without an inventory there is nothing to install: the character is gone or cannot be read.
    Credited(Option<StoredInventory>),
    NotCredited(Option<StoredInventory>),
    /// Another command holds the id, so this one credited nothing.
    IdConflict,
    /// It may have been credited, so the drop must not be handed out again.
    InDoubt,
}

impl Write {
    fn known(applied: bool, stored: Option<StoredInventory>) -> Self {
        if applied {
            Self::Credited(stored)
        } else {
            Self::NotCredited(stored)
        }
    }
}

fn pick_up_result(result: u8, item: [u8; 7]) -> Flow {
    PickUpResult { result, item }
        .write()
        .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

fn refused() -> Flow {
    pick_up_result(0xff, [0; 7])
}

fn distrusted(played: &Played) -> Flow {
    invalidate_inventory(played);
    Flow::Close(CloseReason::Refused)
}

impl Presence {
    /// The floor stays reserved until it is known whether the operation committed.
    pub(super) async fn pick_up_loot(
        &self,
        played: &Played,
        (id, lease, goods): (OperationId, GroundPickupLease, LootGoods),
        attempt: GroundAttempt,
    ) -> Flow {
        let Some((changes, reply)) = plan(played, &goods, &attempt.outbox) else {
            let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
            let _ = self.0.world.release_ground_movement(played.player, lease.movement);
            let _ = attempt.released.send(());
            return refused();
        };
        let operation = InventoryOperation { id, changes };
        // Taken before the write, so no receipt of it can be older than the window.
        let started = Instant::now();
        let answer = self.attempt_loot(played, &operation, &attempt).await;
        let _ = self.0.world.release_ground_movement(played.player, lease.movement);
        let _ = attempt.released.send(());
        let Some(write) = self.loot_write(played, &operation, answer, started).await else {
            return Flow::Close(CloseReason::Shutdown);
        };
        report_retirement(&write, operation.id, played, &lease);
        self.settle_loot(played, &lease, reply, write).await
    }

    async fn attempt_loot(
        &self,
        played: &Played,
        operation: &InventoryOperation,
        attempt: &GroundAttempt,
    ) -> Option<InventoryResult> {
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
        cancellable_attempt(&attempt.cancel, query)
            .await?
            .inspect_err(|error| warn!(%error, id = ?operation.id, "resolving loot pickup"))
            .ok()
    }

    // Checked again with the rows locked: the plan was made before them.
    fn may_save_loot(&self, played: &Played, inventories: &[StoredInventory]) -> bool {
        let [inventory] = inventories else { return false };
        self.economy_open()
            && !played.progress.stale.is_completed()
            && played
                .inventory
                .state
                .lock()
                .is_ok_and(|state| state.matches(inventory))
    }

    /// `None` when the server shuts down before knowing.
    async fn loot_write(
        &self,
        played: &Played,
        operation: &InventoryOperation,
        answer: Option<InventoryResult>,
        started: Instant,
    ) -> Option<Write> {
        // An answer of the write itself stands, whatever later happens to its receipt.
        let applied = match answer {
            Some(InventoryResult::Resolved(outcome)) => matches!(outcome, InventoryOutcome::Applied { .. }),
            Some(InventoryResult::NotPlaying) => false,
            Some(InventoryResult::IdConflict) => return Some(Write::IdConflict),
            None => return self.recorded_write(played, operation, started).await,
        };
        Some(Write::known(applied, self.wait_loot_inventory(played).await?))
    }

    async fn recorded_write(&self, played: &Played, operation: &InventoryOperation, started: Instant) -> Option<Write> {
        match self.wait_loot_receipt(operation).await? {
            InventoryReconciliation::Resolved { outcome, inventories } => {
                let own = inventories
                    .into_iter()
                    .find(|inventory| inventory.character == played.character.id);
                Some(Write::known(matches!(outcome, InventoryOutcome::Applied { .. }), own))
            }
            InventoryReconciliation::IdConflict => Some(Write::IdConflict),
            InventoryReconciliation::NotCommitted => self.unrecorded_write(played, started).await,
        }
    }

    // A purged receipt reads like a write that never happened, so the stored state has to agree.
    async fn unrecorded_write(&self, played: &Played, started: Instant) -> Option<Write> {
        let Some(stored) = self.wait_loot_inventory(played).await? else {
            return Some(Write::InDoubt);
        };
        let unchanged = played.inventory.state.lock().is_ok_and(|state| state.matches(&stored));
        Some(
            if nothing_was_credited(unchanged, started.elapsed(), self.0.limits.receipt_resend) {
                Write::NotCredited(Some(stored))
            } else {
                Write::InDoubt
            },
        )
    }

    async fn settle_loot(&self, played: &Played, lease: &GroundPickupLease, reply: Reply, write: Write) -> Flow {
        match write {
            Write::Credited(Some(stored)) => self.credited_loot(played, lease, reply, stored).await,
            Write::NotCredited(Some(stored)) => self.returned_loot(played, lease, stored).await,
            Write::NotCredited(None) => {
                let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
                distrusted(played)
            }
            Write::IdConflict => {
                let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
                Flow::Close(CloseReason::Refused)
            }
            Write::Credited(None) | Write::InDoubt => self.retired_loot(played, lease).await,
        }
    }

    // The drop goes even when the credited inventory cannot be installed.
    async fn credited_loot(
        &self,
        played: &Played,
        lease: &GroundPickupLease,
        reply: Reply,
        stored: StoredInventory,
    ) -> Flow {
        let zen = u32::try_from(stored.zen).ok().filter(|zen| *zen <= MAX_CARRIED_ZEN);
        let installed = self.replace_inventory(played, vec![stored]).is_some();
        let (asked, written) = match reply {
            Reply::Item { slot, bytes, asked } => (
                asked,
                Some(
                    PickUpResult {
                        result: slot,
                        item: bytes,
                    }
                    .write(),
                ),
            ),
            Reply::Zen { asked } => (asked, zen.map(|zen| ZenBalance { zen }.write())),
        };
        let (notice, answer) = match written.filter(|_| installed) {
            Some(Ok(packet)) => (Some((played.player, asked, packet)), Some(Flow::Reply(Vec::new()))),
            Some(Err(_)) => (None, Some(Flow::Close(CloseReason::CannotSend))),
            None => (None, None),
        };
        let settled = self
            .0
            .world
            .finish_ground_pickup_showing(lease.reservation, true, notice)
            .await;
        match answer {
            Some(answer) if settled => answer,
            _ => distrusted(played),
        }
    }

    async fn returned_loot(&self, played: &Played, lease: &GroundPickupLease, stored: StoredInventory) -> Flow {
        let settled = self.0.world.finish_ground_pickup(lease.reservation, false).await;
        match self.replace_inventory(played, vec![stored]) {
            Some(true) if settled => refused(),
            // A refusal that found other data: the client shows a balance or items that are gone.
            Some(false) if settled => Flow::Close(CloseReason::Refused),
            _ => distrusted(played),
        }
    }

    /// Remove the drop permanently to keep another player from claiming a possible credit.
    async fn retired_loot(&self, played: &Played, lease: &GroundPickupLease) -> Flow {
        let _ = self.0.world.finish_ground_pickup(lease.reservation, true).await;
        distrusted(played)
    }

    /// Retries only a silent database; `None` when the server shuts down meanwhile.
    async fn wait_loot_inventory(&self, played: &Played) -> Option<Option<StoredInventory>> {
        let character = played.character.id;
        loop {
            let query = self.0.database.load_inventory(character);
            let read = database_deadline(self.0.limits.database_timeout, "reload inventory", query)
                .await
                .inspect_err(|error| warn!(%error, ?character, "cannot reload inventory"));
            match read {
                Ok(Some(stored)) => return Some(Some(stored)),
                Ok(None) => {
                    warn!(?character, "the character of a loot pickup is gone");
                    return Some(None);
                }
                Err(StorageError::Unavailable(_)) => {}
                // Asking again would be refused the same way.
                Err(StorageError::Failed(_)) => return Some(None),
            }
            if !self.ground_retry_wait().await {
                return None;
            }
        }
    }

    async fn wait_loot_receipt(&self, operation: &InventoryOperation) -> Option<InventoryReconciliation> {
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

/// Record enough detail to investigate a missing receipt or inventory.
fn report_retirement(write: &Write, id: OperationId, played: &Played, lease: &GroundPickupLease) {
    if matches!(write, Write::InDoubt | Write::Credited(None)) {
        let (character, goods) = (played.character.id, &lease.goods);
        warn!(?id, ?character, ?goods, "retiring a drop that may have been credited");
    }
}

/// Without a receipt, only an untouched inventory inside the window proves that nothing was saved.
fn nothing_was_credited(unchanged: bool, since_the_write: Duration, resend: Duration) -> bool {
    unchanged && since_the_write < resend
}

/// `None` when it does not fit: no room in the backpack, or the balance would pass the cap.
fn plan(played: &Played, goods: &LootGoods, asked: &Outbox) -> Option<(Vec<InventoryChange>, Reply)> {
    let state = played.inventory.state.lock().ok()?;
    let character = played.character.id;
    match goods {
        LootGoods::Item { instance, .. } => {
            let (cell, bytes, definition) = item_cell(&state, instance)?;
            let item = new_item(cell, definition, instance)?;
            let reply = Reply::Item {
                slot: cell + 12,
                bytes,
                asked: asked.clone(),
            };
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
            Some((vec![change], Reply::Zen { asked: asked.clone() }))
        }
    }
}

/// Where the item would go and how the backpack shows it.
fn item_cell<'a>(
    state: &'a CharacterInventory,
    instance: &ItemInstance,
) -> Option<(u8, [u8; 7], &'a game::items::ItemDefinition)> {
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
    Some((free_backpack_cell(state, Size { width, height })?, bytes, definition))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drop_without_a_receipt_returns_only_while_nothing_can_have_paid_it() {
        for resend in [Duration::from_secs(43_200), Duration::from_secs(240)] {
            let in_time = resend - Duration::from_millis(1);
            assert!(nothing_was_credited(true, in_time, resend));
            assert!(!nothing_was_credited(false, in_time, resend));
            assert!(!nothing_was_credited(true, resend, resend));
        }
    }
}

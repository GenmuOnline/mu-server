use std::sync::atomic::Ordering;

use game::inventory::{Grid, Size};
use game::items::ItemInstance;
use game::shop::{GearKind, plain_gear_price};
use protocol::profiles::custom_1_02_09::game::{BuyItemResult, SellItemResult, ZenBalance};
use runtime::{CloseReason, Flow};
use storage::{
    InventoryChange, InventoryOperation, InventoryParticipant, ItemPosition, ItemSlot, NewItem, StoredItemOption,
    ZenChange,
};
use tracing::warn;

use super::{Played, Playing, Presence, PresenceSession, database_deadline};
use crate::character_inventory::{CharacterInventory, claim, item_instance, release};
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::shop::ShopLease;

#[derive(Clone, Copy)]
pub(crate) enum ShopRequest {
    Buy(u8),
    Sell(u8),
}

struct Confirmation {
    outcome: storage::InventoryOutcome,
    inventories: Vec<storage::StoredInventory>,
}

struct Plan {
    changes: Vec<InventoryChange>,
    item: ItemInstance,
    slot: u8,
    zen: u64,
    bytes: [u8; 7],
    sold_id: Option<storage::ItemId>,
}

impl ShopRequest {
    fn refused(self) -> Flow {
        match self {
            Self::Buy(_) => BuyItemResult {
                result: 255,
                item: vec![0; 7],
            }
            .write(),
            Self::Sell(_) => SellItemResult { result: 0, zen: 0 }.write(),
        }
        .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
    }

    fn succeeded(self, plan: &Plan) -> Flow {
        let zen = u32::try_from(plan.zen).unwrap_or(u32::MAX);
        let packets = match self {
            Self::Buy(_) => ZenBalance { zen }.write().and_then(|balance| {
                BuyItemResult {
                    result: plan.slot,
                    item: plan.bytes.to_vec(),
                }
                .write()
                .map(|item| vec![balance, item])
            }),
            Self::Sell(_) => SellItemResult { result: 1, zen }.write().map(|item| vec![item]),
        };
        packets.map_or(Flow::Close(CloseReason::CannotSend), Flow::Reply)
    }
}

impl PresenceSession {
    pub(crate) async fn shop_request(&self, request: ShopRequest, index: u16, open: bool) -> Flow {
        if !open {
            return request.refused();
        }
        let wait = self.presence.0.limits.database_timeout;
        let Ok(session) = tokio::time::timeout(wait, self.link.playing.clone().lock_owned()).await else {
            return request.refused();
        };
        let presence = self.presence.clone();
        let token = self.token;
        let link = self.link.clone();
        let (reply, received) = tokio::sync::oneshot::channel();
        let outbox = self.link.outbox.clone();
        let task = self.presence.0.jobs.spawn(async move {
            let flow = match session.as_ref() {
                Some(Playing::Active(played)) => presence.transact_shop(played, (token, &link), index, request).await,
                _ => Flow::Close(CloseReason::Refused),
            };
            if reply.send(flow).is_err() {
                outbox.close();
            }
        });
        if task.is_none() {
            return request.refused();
        }
        received.await.unwrap_or(Flow::Close(CloseReason::Refused))
    }
}

impl Presence {
    async fn transact_shop(
        &self,
        played: &Played,
        session: (storage::SessionToken, &super::owners::Link),
        index: u16,
        request: ShopRequest,
    ) -> Flow {
        // Kept until the receipt is installed, so no death charge writes in between.
        let Some(_hold) = played
            .inventory
            .try_hold()
            .filter(|_| !played.progress.stale.is_completed())
        else {
            return request.refused();
        };
        let slot = match request {
            ShopRequest::Buy(slot) => Some(slot),
            ShopRequest::Sell(_) => None,
        };
        let Ok(Some(lease)) = tokio::time::timeout(
            self.0.limits.database_timeout,
            self.0.world.reserve_shop(played.player, index, slot),
        )
        .await
        else {
            return request.refused();
        };
        let Some(_wear) = self.flush_wear(played, session.0).await else {
            return request.refused();
        };
        let result = self.start_shop(played, session, request, &lease).await;
        drop(lease);
        let Some((operation, plan)) = result else {
            return request.refused();
        };
        let claimed = played
            .inventory
            .state
            .lock()
            .is_ok_and(|mut state| claim(&mut state.pending, operation.clone()));
        if !claimed {
            return Flow::Close(CloseReason::Refused);
        }
        self.resolve_shop(played, request, &plan, &operation).await
    }

    async fn resolve_shop(
        &self,
        played: &Played,
        request: ShopRequest,
        plan: &Plan,
        operation: &InventoryOperation,
    ) -> Flow {
        let Some(receipt) = self.wait_shop_receipt(operation).await else {
            return Flow::Close(CloseReason::Refused);
        };
        match receipt {
            storage::InventoryReconciliation::NotCommitted => {
                clear_pending(played, operation.id);
                request.refused()
            }
            storage::InventoryReconciliation::IdConflict => Flow::Close(CloseReason::Refused),
            storage::InventoryReconciliation::Resolved { outcome, inventories } => {
                self.finish_shop(played, request, plan, Confirmation { outcome, inventories })
            }
        }
    }

    pub(super) async fn wait_shop_receipt(
        &self,
        operation: &InventoryOperation,
    ) -> Option<storage::InventoryReconciliation> {
        loop {
            let result = database_deadline(
                self.0.limits.database_timeout,
                "recover shop operation",
                self.0.database.reconcile_inventory_operation(operation),
            )
            .await;
            match result {
                Ok(receipt) => return Some(receipt),
                Err(error) => warn!(%error, id = ?operation.id, "shop receipt remains uncertain"),
            }
            if !self.wait_shop_retry().await {
                return None;
            }
        }
    }

    async fn wait_shop_retry(&self) -> bool {
        tokio::select! {
            () = self.0.jobs.shutdown.cancelled() => false,
            () = tokio::time::sleep(self.0.limits.retry_interval) => true,
        }
    }

    fn finish_shop(&self, played: &Played, request: ShopRequest, plan: &Plan, confirmation: Confirmation) -> Flow {
        let Confirmation { outcome, inventories } = confirmation;
        let Some(stored) = inventories
            .into_iter()
            .find(|inventory| inventory.character == played.character.id)
        else {
            return Flow::Close(CloseReason::Refused);
        };
        let Ok(mut state) = played.inventory.state.lock() else {
            return Flow::Close(CloseReason::Refused);
        };
        let unchanged = state.matches(&stored);
        let coherent = match &outcome {
            storage::InventoryOutcome::Applied { created } => receipt_matches(&stored, request, plan, created),
            storage::InventoryOutcome::Rejected(_) => unchanged,
        };
        let Ok(mut latest) = CharacterInventory::load(state.catalog.clone(), stored) else {
            return Flow::Close(CloseReason::Refused);
        };
        latest.adopt_wear(&state);
        if latest.restored_equipment(&played.character).is_err()
            || self.refresh_equipment(played, &state, &latest).is_none()
        {
            return Flow::Close(CloseReason::Refused);
        }
        *state = latest;
        if !coherent {
            return Flow::Close(CloseReason::Refused);
        }
        match outcome {
            storage::InventoryOutcome::Applied { .. } => request.succeeded(plan),
            storage::InventoryOutcome::Rejected(_) => request.refused(),
        }
    }

    async fn start_shop(
        &self,
        played: &Played,
        session: (storage::SessionToken, &super::owners::Link),
        request: ShopRequest,
        lease: &ShopLease,
    ) -> Option<(InventoryOperation, Plan)> {
        let (token, link) = session;
        let plan = prepare(played, request, lease)?;
        let id = database_deadline(
            self.0.limits.database_timeout,
            "shop operation id",
            self.0.database.new_operation_id(),
        )
        .await
        .ok()?;
        let operation = InventoryOperation {
            id,
            changes: plan.changes.clone(),
        };
        let participants = [InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token,
        }];
        let economy_open = shop_economy_gate(&self.0.registry);
        let result = database_deadline(
            self.0.limits.database_timeout,
            "shop operation",
            self.0
                .database
                .apply_checked_inventory_operation(&operation, &participants, |inventories| {
                    let [inventory] = inventories else { return false };
                    economy_open()
                        && lease.valid.load(Ordering::Acquire)
                        && !link.gone.is_cancelled()
                        && !link.outbox.is_closed()
                        && !played.progress.stale.is_completed()
                        && played
                            .inventory
                            .state
                            .lock()
                            .is_ok_and(|state| state.matches(inventory))
                }),
        )
        .await;
        if let Err(error) = result {
            warn!(%error, id = ?operation.id, "resolving uncertain shop operation");
        }
        Some((operation, plan))
    }
}

fn prepare(played: &Played, request: ShopRequest, lease: &ShopLease) -> Option<Plan> {
    let state = played.inventory.state.lock().ok()?;
    if played.inventory.trade.is_reserved() || state.pending.is_some() || state.economic_operation_is_pending() {
        return None;
    }
    let character = played.character.id;
    match request {
        ShopRequest::Buy(_) => prepare_buy(&state, character, lease.entry.as_ref()?),
        ShopRequest::Sell(slot) => prepare_sale(&state, character, slot)
            .filter(|plan| plan.sold_id.is_none_or(|item| !played.owes_death_item(item))),
    }
}

/// The first backpack cell where something of this size fits.
pub(super) fn free_backpack_cell(state: &crate::character_inventory::CharacterInventory, size: Size) -> Option<u8> {
    (0..64).find(|&cell| {
        Grid::backpack()
            .position(cell)
            .ok()
            .and_then(|position| state.backpack.overlapping(position, size).ok())
            .is_some_and(|mut found| found.next().is_none())
    })
}

/// The row of a new item in a backpack cell.
pub(super) fn new_item(cell: u8, instance: &ItemInstance) -> NewItem {
    NewItem {
        slot: ItemSlot::Inventory(cell),
        definition: instance.definition.0.clone(),
        level: instance.level,
        durability: u16::from(instance.durability),
        options: instance
            .options
            .iter()
            .map(|(key, rank)| StoredItemOption {
                definition: key.key().into(),
                rank: *rank,
            })
            .collect(),
    }
}

fn prepare_buy(
    state: &crate::character_inventory::CharacterInventory,
    character: storage::CharacterId,
    entry: &content::ShopEntry,
) -> Option<Plan> {
    let zen = state.zen.checked_sub(u64::from(entry.buy_price))?;
    let definition = state.catalog.validate_instance(&entry.item).ok()?;
    let [width, height] = definition.size;
    let size = Size { width, height };
    let cell = free_backpack_cell(state, size)?;
    let bytes = inventory_bytes(Item {
        definition,
        instance: &entry.item,
    })
    .ok()?;
    let item = new_item(cell, &entry.item);
    Some(Plan {
        changes: vec![
            InventoryChange::Create { character, item },
            InventoryChange::SetZen(ZenChange {
                character,
                expected: state.zen,
                balance: zen,
            }),
        ],
        item: entry.item.clone(),
        slot: cell + 12,
        zen,
        bytes,
        sold_id: None,
    })
}

fn prepare_sale(
    state: &crate::character_inventory::CharacterInventory,
    character: storage::CharacterId,
    slot: u8,
) -> Option<Plan> {
    let cell = slot.checked_sub(12)?;
    if cell >= 64 {
        return None;
    }
    let item = state.slots.get(&slot)?;
    let definition = state.catalog.validate_instance(&item.instance).ok()?;
    if !matches!(
        (
            definition.key.0.as_str(),
            definition.base_level,
            definition.client.group,
            definition.client.number
        ),
        ("kris", 6, 0, 0) | ("small_axe", 1, 1, 0)
    ) || item.instance.level != 0
        || !item.instance.options.is_empty()
    {
        return None;
    }
    let max = definition
        .attributes(&item.instance, state.catalog.durability_rules())
        .ok()?
        .max_durability;
    if u16::from(item.instance.durability) != max {
        return None;
    }
    let (_, value) = plain_gear_price(definition.base_level, GearKind::OneHandedWeapon).ok()?;
    let zen = state
        .zen
        .checked_add(u64::from(value))
        .filter(|zen| *zen <= u64::from(game::MAX_CARRIED_ZEN))?;
    Some(Plan {
        changes: vec![
            InventoryChange::Destroy {
                id: item.id,
                at: ItemPosition {
                    character,
                    slot: ItemSlot::Inventory(cell),
                },
            },
            InventoryChange::SetZen(ZenChange {
                character,
                expected: state.zen,
                balance: zen,
            }),
        ],
        item: item.instance.clone(),
        slot,
        zen,
        bytes: [0; 7],
        sold_id: Some(item.id),
    })
}

fn receipt_matches(
    stored: &storage::StoredInventory,
    request: ShopRequest,
    plan: &Plan,
    created: &[storage::ItemId],
) -> bool {
    if stored.zen != plan.zen {
        return false;
    }
    match request {
        ShopRequest::Buy(_) => {
            let [id] = created else { return false };
            stored.items.iter().any(|item| {
                item.id == *id
                    && item.slot == ItemSlot::Inventory(plan.slot - 12)
                    && item_instance(item.clone()).ok().as_ref() == Some(&plan.item)
            })
        }
        ShopRequest::Sell(_) => {
            created.is_empty()
                && plan
                    .sold_id
                    .is_some_and(|id| !stored.items.iter().any(|item| item.id == id))
        }
    }
}

fn shop_economy_gate(registry: &tokio::sync::watch::Receiver<storage::Presence>) -> impl Fn() -> bool + '_ {
    || registry.borrow().is_accepting_players
}

fn clear_pending(played: &Played, id: storage::OperationId) {
    if let Ok(mut state) = played.inventory.state.lock() {
        release(&mut state.pending, id);
    }
}

#[cfg(test)]
mod economy_tests {
    #[test]
    fn authorization_observes_an_economy_closed_after_the_request() {
        let (state, receiver) = tokio::sync::watch::channel(storage::Presence::new(1, true));
        let authorize = super::shop_economy_gate(&receiver);
        assert!(authorize());
        state.send_replace(storage::Presence::CLOSED);
        assert!(!authorize());
    }
}

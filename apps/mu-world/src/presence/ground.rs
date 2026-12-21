use std::sync::Arc;

use game::Cell;
use game::inventory::{CharacterSlot, Grid, Size};
use game::items::ItemInstance;
use protocol::profiles::custom_1_02_09::game::{DropItem, DropItemResult, PickUpItem, PickUpResult};
use runtime::{CloseReason, Flow};
use storage::{
    GroundItem, GroundLocation, GroundOperation, GroundReconciliation, GroundTransfer, InventoryOutcome,
    InventoryParticipant, ItemId, ItemPosition, ItemSlot, OperationId, StoredItem,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::{Link, Played, Playing, Presence, PresenceSession, SessionToken, database_deadline};
use crate::character_inventory::{CharacterInventory, GroundRequestKind, item_instance};
use crate::profile::items::{Item, inventory_bytes};
use crate::world_thread::{GroundDropCompletion, GroundDropLease, GroundPickupLease, PublishedGroundItem};

#[derive(Clone)]
enum Request {
    Drop(DropItem),
    PickUp(PickUpItem),
}

struct ItemPlan {
    id: ItemId,
    instance: ItemInstance,
    bytes: [u8; 7],
    position: ItemPosition,
    wire_slot: u8,
}

enum Lease {
    Drop(GroundDropLease),
    PickUp(GroundPickupLease),
}

struct PendingGround {
    lease: Lease,
    plan: ItemPlan,
    operation: GroundOperation,
}

struct GroundSettlement {
    applied: bool,
    here: bool,
    operation: Option<GroundOperation>,
}

struct ConfirmedGround {
    outcome: InventoryOutcome,
    inventories: Vec<storage::StoredInventory>,
    item: Option<GroundItem>,
}

struct GroundAttempt {
    token: SessionToken,
    index: u16,
    cancel: CancellationToken,
    released: oneshot::Sender<()>,
}

enum GroundStart {
    Started,
    Pending,
    Refused,
    Unavailable,
}

impl Request {
    fn kind(&self) -> GroundRequestKind {
        match self {
            Self::Drop(_) => GroundRequestKind::Drop,
            Self::PickUp(_) => GroundRequestKind::PickUp,
        }
    }
    fn response(&self, slot: u8, bytes: [u8; 7], applied: bool) -> Flow {
        let packet = match self {
            Self::Drop(request) => DropItemResult {
                result: u8::from(applied),
                slot: request.slot,
            }
            .write(),
            Self::PickUp(_) => PickUpResult {
                result: if applied { slot } else { 0xff },
                item: if applied { bytes } else { [0; 7] },
            }
            .write(),
        };
        packet.map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
    }

    fn refused(&self) -> Flow {
        self.response(0, [0; 7], false)
    }
}

impl PresenceSession {
    pub(crate) async fn drop_ground_item(&self, request: DropItem, index: u16, open: bool) -> Flow {
        self.ground_request(Request::Drop(request), index, open).await
    }

    pub(crate) async fn pick_up_ground_item(&self, request: PickUpItem, index: u16, open: bool) -> Flow {
        self.ground_request(Request::PickUp(request), index, open).await
    }

    async fn ground_request(&self, request: Request, index: u16, open: bool) -> Flow {
        let wait = self.presence.0.limits.database_timeout;
        let Ok(playing) = tokio::time::timeout(wait, self.link.playing.lock()).await else {
            return Flow::Ignore;
        };
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return Flow::Close(CloseReason::Refused);
        };
        let played = played.clone();
        match mark_pending(&played, open, request.kind()) {
            GroundStart::Started => {}
            GroundStart::Pending => return Flow::Ignore,
            GroundStart::Refused => return request.refused(),
            GroundStart::Unavailable => return Flow::Close(CloseReason::Refused),
        }
        let presence = self.presence.clone();
        let token = self.token;
        let (reply, result) = oneshot::channel();
        let (released, movement_released) = oneshot::channel();
        let cancel = CancellationToken::new();
        let link = self.link.clone();
        let work_request = request.clone();
        let work_played = played.clone();
        let attempt = GroundAttempt {
            token,
            index,
            cancel: cancel.clone(),
            released,
        };
        let task = self.presence.0.jobs.spawn(async move {
            let (flow, _) = presence.run_ground(&work_played, &work_request, attempt).await;
            if let Err(flow) = reply.send(flow) {
                deliver_late(&link, &work_played, flow).await;
            }
            clear_pending(&work_played);
        });
        if task.is_none() {
            clear_pending(&played);
            return request.refused();
        }
        drop(playing);
        match tokio::time::timeout(wait, result).await {
            Ok(Ok(flow)) => flow,
            _ => {
                cancel.cancel();
                let _ = tokio::time::timeout(wait, movement_released).await;
                Flow::Reply(Vec::new())
            }
        }
    }
}

fn mark_pending(played: &Played, open: bool, kind: GroundRequestKind) -> GroundStart {
    let Ok(mut state) = played.inventory.state.lock() else {
        return GroundStart::Unavailable;
    };
    if let Some(pending) = state.ground_pending {
        return if pending == kind {
            GroundStart::Pending
        } else {
            GroundStart::Refused
        };
    }
    if !open
        || played.progress.stale.is_completed()
        || played.inventory.trade.is_reserved()
        || state.pending.is_some()
        || state.economic_operation_is_pending()
    {
        return GroundStart::Refused;
    }
    state.ground_pending = Some(kind);
    GroundStart::Started
}

fn clear_pending(played: &Played) {
    if let Ok(mut state) = played.inventory.state.lock() {
        state.ground_pending = None;
    }
}

fn invalidate_inventory(played: &Played) {
    played
        .progress
        .stale
        .call_once(|| warn!(character = %played.character.name, "discarding unresolved inventory projection"));
}

async fn deliver_late(link: &Link, played: &Played, flow: Flow) {
    let playing = link.playing.lock().await;
    let same = matches!(playing.as_ref(), Some(Playing::Active(current)) if Arc::ptr_eq(&current.progress, &played.progress))
        && !link.gone.is_cancelled();
    if !same {
        return;
    }
    match flow {
        Flow::Reply(packets) => {
            let _ = link.outbox.push_all(packets);
        }
        Flow::Close(_) => link.outbox.close(),
        Flow::Ignore => {}
    }
}

impl Presence {
    async fn run_ground(&self, played: &Played, request: &Request, attempt: GroundAttempt) -> (Flow, bool) {
        let Some((lease, plan, operation)) = self.prepare_ground(played, attempt.index, request).await else {
            let _ = attempt.released.send(());
            return (request.refused(), false);
        };
        self.attempt_ground(played, &plan, &operation, (&attempt.cancel, attempt.token))
            .await;
        let _ = self.0.world.release_ground_movement(played.player, lease.movement());
        let _ = attempt.released.send(());
        self.resolve_ground(played, request, PendingGround { lease, plan, operation })
            .await
    }

    async fn attempt_ground(
        &self,
        played: &Played,
        plan: &ItemPlan,
        operation: &GroundOperation,
        (cancel, token): (&CancellationToken, SessionToken),
    ) {
        let participant = InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token,
        };
        let query = self
            .0
            .database
            .apply_ground_operation(operation, participant, |inventory, ground| {
                self.economy_open()
                    && !played.progress.stale.is_completed()
                    && played
                        .inventory
                        .state
                        .lock()
                        .is_ok_and(|state| state.matches(inventory))
                    && ground_matches(operation, &plan.instance, ground)
            });
        let attempted = cancellable_attempt(
            cancel,
            database_deadline(self.0.limits.database_timeout, "ground transfer", query),
        )
        .await;
        if let Some(Err(error)) = &attempted {
            warn!(%error, id = ?operation.id, "resolving ground transfer");
        }
    }

    async fn prepare_ground(
        &self,
        played: &Played,
        index: u16,
        request: &Request,
    ) -> Option<(Lease, ItemPlan, GroundOperation)> {
        let id = database_deadline(
            self.0.limits.database_timeout,
            "ground operation id",
            self.0.database.new_operation_id(),
        )
        .await
        .ok()?;
        match request {
            Request::Drop(request) => self.prepare_ground_drop(played, index, request, id).await,
            Request::PickUp(request) => self.prepare_ground_pickup(played, index, request, id).await,
        }
    }

    async fn prepare_ground_drop(
        &self,
        played: &Played,
        index: u16,
        request: &DropItem,
        id: OperationId,
    ) -> Option<(Lease, ItemPlan, GroundOperation)> {
        let plan = drop_plan(played, request.slot)?;
        let cell = Cell {
            x: request.x,
            y: request.y,
        };
        let lease = self
            .0
            .world
            .reserve_ground_drop(played.player, index, plan.id.as_u128(), cell)
            .await?;
        let location = self.ground_location(lease.reservation.map.0, cell);
        let operation = GroundOperation {
            id,
            item: plan.id,
            ground: location,
            transfer: GroundTransfer::Drop(plan.position),
        };
        Some((Lease::Drop(lease), plan, operation))
    }

    async fn prepare_ground_pickup(
        &self,
        played: &Played,
        index: u16,
        request: &PickUpItem,
        id: OperationId,
    ) -> Option<(Lease, ItemPlan, GroundOperation)> {
        let lease = self
            .0
            .world
            .reserve_ground_pickup(played.player, index, request.index)
            .await?;
        let Some(plan) = pickup_plan(played, ItemId::from_u128(lease.reservation.item), &lease.item) else {
            let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
            let _ = self.0.world.release_ground_movement(played.player, lease.movement);
            return None;
        };
        let location = self.ground_location(lease.reservation.map.0, lease.reservation.cell);
        let operation = GroundOperation {
            id,
            item: plan.id,
            ground: location,
            transfer: GroundTransfer::PickUp(plan.position),
        };
        Some((Lease::PickUp(lease), plan, operation))
    }

    fn ground_location(&self, map: u8, cell: Cell) -> GroundLocation {
        GroundLocation {
            world: self.0.world_id,
            run: self.0.run,
            map,
            x: cell.x,
            y: cell.y,
        }
    }

    async fn resolve_ground(&self, played: &Played, request: &Request, pending: PendingGround) -> (Flow, bool) {
        let Some(result) = self.wait_ground_receipt(&pending.operation).await else {
            return (Flow::Close(CloseReason::Shutdown), false);
        };
        match result {
            GroundReconciliation::NotCommitted => self.uncommitted_ground(played, request, pending).await,
            GroundReconciliation::Resolved {
                outcome,
                inventories,
                item,
            } => {
                self.confirmed_ground(
                    played,
                    request,
                    pending,
                    ConfirmedGround {
                        outcome,
                        inventories,
                        item,
                    },
                )
                .await
            }
            GroundReconciliation::IdConflict | GroundReconciliation::Replaced => {
                let _ = self
                    .settle_ground(
                        pending.lease,
                        &pending.plan,
                        GroundSettlement {
                            applied: false,
                            here: false,
                            operation: None,
                        },
                    )
                    .await;
                invalidate_inventory(played);
                (Flow::Close(CloseReason::Refused), true)
            }
        }
    }

    async fn wait_ground_receipt(&self, operation: &GroundOperation) -> Option<GroundReconciliation> {
        loop {
            let query = self.0.database.reconcile_ground_operation(operation);
            match database_deadline(self.0.limits.database_timeout, "recover ground transfer", query).await {
                Ok(receipt) => return Some(receipt),
                Err(error) => warn!(%error, id = ?operation.id, "ground transfer is still uncertain"),
            }
            if !self.ground_retry_wait().await {
                return None;
            }
        }
    }

    async fn ground_retry_wait(&self) -> bool {
        tokio::select! {
            () = self.0.jobs.shutdown.cancelled() => false,
            () = tokio::time::sleep(self.0.limits.retry_interval) => true,
        }
    }

    async fn uncommitted_ground(&self, played: &Played, request: &Request, pending: PendingGround) -> (Flow, bool) {
        if self
            .settle_ground(
                pending.lease,
                &pending.plan,
                GroundSettlement {
                    applied: false,
                    here: false,
                    operation: None,
                },
            )
            .await
        {
            return (request.refused(), false);
        }
        invalidate_inventory(played);
        (Flow::Close(CloseReason::Refused), true)
    }

    async fn confirmed_ground(
        &self,
        played: &Played,
        request: &Request,
        pending: PendingGround,
        confirmed: ConfirmedGround,
    ) -> (Flow, bool) {
        let PendingGround { lease, plan, operation } = pending;
        let ConfirmedGround {
            outcome,
            inventories,
            item,
        } = confirmed;
        let applied = matches!(outcome, InventoryOutcome::Applied { .. });
        let here = item
            .as_ref()
            .is_some_and(|item| item.id == operation.item && item.location == operation.ground);
        let exact = item
            .as_ref()
            .is_some_and(|item| ground_instance(item) == Some(plan.instance.clone()));
        let inventory_matches = confirmed_inventory(&inventories, &plan, &lease);
        let projected = self.replace_inventory(played, inventories);
        let coherent = match &lease {
            Lease::Drop(_) => here && exact,
            Lease::PickUp(_) => !here,
        };
        let publish_here = here && (!matches!(&lease, Lease::Drop(_)) || exact);
        let settled = self
            .settle_ground(
                lease,
                &plan,
                GroundSettlement {
                    applied,
                    here: publish_here,
                    operation: Some(operation),
                },
            )
            .await;
        if projected.is_none() || !settled || (applied && (!coherent || !inventory_matches)) {
            invalidate_inventory(played);
            return (Flow::Close(CloseReason::Refused), true);
        }
        if !applied && projected == Some(false) {
            return (Flow::Close(CloseReason::Refused), true);
        }
        (request.response(plan.wire_slot, plan.bytes, applied), applied)
    }

    fn replace_inventory(&self, played: &Played, inventories: Vec<storage::StoredInventory>) -> Option<bool> {
        let stored = inventories
            .into_iter()
            .find(|inventory| inventory.character == played.character.id)?;
        let mut state = played.inventory.state.lock().ok()?;
        let unchanged = state.matches(&stored);
        let mut latest = CharacterInventory::load(state.catalog.clone(), stored).ok()?;
        latest.restored_equipment(&played.character).ok()?;
        self.refresh_equipment(played, &state, &latest)?;
        latest.ground_pending = state.ground_pending;
        *state = latest;
        Some(unchanged)
    }

    async fn settle_ground(&self, lease: Lease, plan: &ItemPlan, status: GroundSettlement) -> bool {
        match lease {
            Lease::Drop(lease) => self.settle_drop(lease, plan, status).await,
            Lease::PickUp(lease) => {
                self.0
                    .world
                    .finish_ground_pickup(lease.reservation, status.applied && !status.here)
                    .await
            }
        }
    }

    async fn settle_drop(&self, lease: GroundDropLease, plan: &ItemPlan, status: GroundSettlement) -> bool {
        let expiration = status
            .operation
            .filter(|_| status.applied && status.here)
            .map(|operation| (operation, CancellationToken::new()));
        let item = expiration.as_ref().map(|(_, lifetime)| PublishedGroundItem {
            bytes: plan.bytes,
            instance: plan.instance.clone(),
            lifetime: lifetime.clone(),
            duration: self.0.limits.ground_lifetime,
        });
        match self.0.world.finish_ground_drop(lease.reservation, item).await {
            Some(GroundDropCompletion::Cancelled) => true,
            Some(GroundDropCompletion::Published(deadline)) => {
                if let Some((operation, lifetime)) = expiration {
                    self.schedule_ground_expiration(operation, lease.reservation, lifetime, deadline);
                    true
                } else {
                    false
                }
            }
            None => false,
        }
    }
}

async fn cancellable_attempt<T>(
    cancel: &CancellationToken,
    attempt: impl std::future::Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        () = cancel.cancelled() => None,
        result = attempt => Some(result),
    }
}

fn confirmed_inventory(inventories: &[storage::StoredInventory], plan: &ItemPlan, lease: &Lease) -> bool {
    let Some(inventory) = inventories
        .iter()
        .find(|inventory| inventory.character == plan.position.character)
    else {
        return false;
    };
    let item = inventory.items.iter().find(|item| item.id == plan.id);
    match lease {
        Lease::Drop(_) => item.is_none(),
        Lease::PickUp(_) => item.is_some_and(|item| {
            item.slot == plan.position.slot && item_instance(item.clone()).ok().as_ref() == Some(&plan.instance)
        }),
    }
}

impl Lease {
    fn movement(&self) -> u64 {
        match self {
            Self::Drop(lease) => lease.movement,
            Self::PickUp(lease) => lease.movement,
        }
    }
}

fn drop_plan(played: &Played, slot: u8) -> Option<ItemPlan> {
    let state = played.inventory.state.lock().ok()?;
    let item = state.slots.get(&slot)?;
    let definition = state.catalog.validate_instance(&item.instance).ok()?;
    if definition.client.group == 14 && definition.client.number == 11 {
        return None;
    }
    let bytes = inventory_bytes(Item {
        definition,
        instance: &item.instance,
    })
    .ok()?;
    let slot = match CharacterSlot::from_index(slot)? {
        CharacterSlot::Equipment(index) => ItemSlot::Equipment(index),
        CharacterSlot::Backpack(index) => ItemSlot::Inventory(index),
    };
    Some(ItemPlan {
        id: item.id,
        instance: item.instance.clone(),
        bytes,
        position: ItemPosition {
            character: played.character.id,
            slot,
        },
        wire_slot: match slot {
            ItemSlot::Equipment(i) => i,
            ItemSlot::Inventory(i) => i + 12,
        },
    })
}

fn pickup_plan(played: &Played, id: ItemId, instance: &ItemInstance) -> Option<ItemPlan> {
    let state = played.inventory.state.lock().ok()?;
    let definition = state.catalog.validate_instance(instance).ok()?;
    let bytes = inventory_bytes(Item { definition, instance }).ok()?;
    let [width, height] = definition.size;
    let grid = Grid::backpack();
    let slot = (0..64).find(|&slot| {
        let mut backpack = state.backpack.clone();
        grid.position(slot)
            .is_ok_and(|position| backpack.place(id, position, Size { width, height }).is_ok())
    })?;
    Some(ItemPlan {
        id,
        instance: instance.clone(),
        bytes,
        position: ItemPosition {
            character: played.character.id,
            slot: ItemSlot::Inventory(slot),
        },
        wire_slot: slot + 12,
    })
}

fn ground_matches(operation: &GroundOperation, expected: &ItemInstance, ground: Option<&GroundItem>) -> bool {
    match operation.transfer {
        GroundTransfer::Drop(_) => ground.is_none(),
        GroundTransfer::PickUp(_) => ground.is_some_and(|item| {
            item.id == operation.item
                && item.location == operation.ground
                && ground_instance(item) == Some(expected.clone())
        }),
    }
}

fn ground_instance(item: &GroundItem) -> Option<ItemInstance> {
    item_instance(StoredItem {
        id: item.id,
        slot: ItemSlot::Inventory(0),
        definition: item.definition.clone(),
        level: item.level,
        durability: item.durability,
        options: item.options.clone(),
    })
    .ok()
}

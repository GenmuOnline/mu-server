use std::sync::Arc;
use std::time::Duration;

use game::inventory::{CharacterSlot, Grid, Size};
use game::items::ItemInstance;
use game::{Cell, MapNumber, PlayerId};
use protocol::profiles::custom_1_02_09::game::{DropItem, DropItemResult, PickUpItem, PickUpResult};
use runtime::{CloseReason, Flow, Outbox};
use storage::{
    GroundItem, GroundLocation, GroundOperation, GroundReconciliation, GroundTransfer, InventoryOutcome,
    InventoryParticipant, InventoryRejection, InventoryResult, ItemId, ItemPosition, ItemSlot, OperationId,
    StoredInventory, StoredItem,
};
use tokio::sync::{MutexGuard, oneshot};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::{Link, Played, Playing, Presence, PresenceSession, SessionToken, ToWorld, database_deadline};
use crate::character_inventory::{CharacterInventory, GroundRequestKind, item_instance};
use crate::profile::items::{Item, inventory_bytes};
use crate::wear::Hold;
use crate::world_thread::{GroundDropCompletion, GroundDropLease, GroundPickupLease, PickupGoods, PublishedGroundItem};

const UNCONFIRMED: &str = "shut down before the transfer was confirmed";

#[derive(Clone)]
enum Request {
    Drop(DropItem),
    /// With the ground revision read as the request arrived.
    PickUp(PickUpItem, u64),
}

struct ItemPlan {
    catalog: std::sync::Arc<game::items::ItemCatalog>,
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

pub(super) struct GroundAttempt {
    pub(super) token: SessionToken,
    index: u16,
    /// The connection that asked.
    pub(super) outbox: Outbox,
    pub(super) cancel: CancellationToken,
    pub(super) released: oneshot::Sender<()>,
}

/// What became of the item a death owes the floor.
#[derive(Debug)]
pub(super) enum DeathDrop {
    Left,
    /// Another operation holds the inventory.
    Busy,
    /// Nothing moved, and asking again may work.
    Retry(&'static str),
    /// Nothing more will be tried for this death.
    Abandoned(&'static str),
    /// The receipt remained uncertain past the deadline or shutdown.
    Unconfirmed(&'static str),
    /// The transfer may have committed; the answer comes once its receipt is read.
    InDoubt(oneshot::Receiver<DeathDrop>),
}

/// A death's transfer, with its reservation, until its receipt is read.
struct DeathTransfer {
    item: ItemId,
    request: Request,
    pending: PendingGround,
}

enum DeathAttempt {
    Over(DeathDrop),
    InDoubt(Box<DeathTransfer>, Instant),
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
            Self::PickUp(..) => GroundRequestKind::PickUp,
        }
    }
    fn response(&self, slot: u8, bytes: [u8; 7], applied: bool) -> Flow {
        let packet = match self {
            Self::Drop(request) => DropItemResult {
                result: u8::from(applied),
                slot: request.slot,
            }
            .write(),
            Self::PickUp(..) => PickUpResult {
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

    pub(crate) async fn pick_up_ground_item(&self, request: PickUpItem, index: u16, open: bool, seen: u64) -> Flow {
        self.ground_request(Request::PickUp(request, seen), index, open).await
    }

    async fn ground_request(&self, request: Request, index: u16, open: bool) -> Flow {
        let wait = self.presence.0.limits.database_timeout;
        let (playing, played) = match self.admit_ground(&request, open).await {
            Ok(admitted) => admitted,
            Err(flow) => return flow,
        };
        let presence = self.presence.clone();
        let token = self.token;
        let (reply, result) = oneshot::channel();
        let (released, movement_released) = oneshot::channel();
        let (reserving, reserved) = oneshot::channel();
        let cancel = CancellationToken::new();
        let link = self.link.clone();
        let work_request = request.clone();
        let work_played = played.clone();
        let attempt = GroundAttempt {
            token,
            index,
            outbox: link.outbox.clone(),
            cancel: cancel.clone(),
            released,
        };
        let task = self.presence.0.jobs.spawn(async move {
            let flow = presence
                .run_ground(&work_played, &work_request, attempt, reserved)
                .await;
            // Freed before anyone waits to hear: an exit holds `playing` while it settles deaths.
            if !work_played.progress.inventory_expired.is_completed() {
                clear_pending(&work_played);
            }
            if let Err(flow) = reply.send(flow) {
                deliver_late(&link, &work_played, flow).await;
            }
        });
        if task.is_none() {
            clear_pending(&played);
            return request.refused();
        }
        self.queue_pickup(&request, played.player, index, reserving);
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

    /// Locks the character and marks the floor request as the one in progress.
    async fn admit_ground(
        &self,
        request: &Request,
        open: bool,
    ) -> Result<(MutexGuard<'_, Option<Playing>>, Arc<Played>), Flow> {
        let playing = match request {
            // A pickup names a key that another pile may take over, so it never waits its turn.
            Request::PickUp(..) => self.link.playing.try_lock().map_err(|_| request.refused())?,
            Request::Drop(_) => {
                let wait = self.presence.0.limits.database_timeout;
                let locked = tokio::time::timeout(wait, self.link.playing.lock()).await;
                locked.map_err(|_| Flow::Ignore)?
            }
        };
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return Err(Flow::Close(CloseReason::Refused));
        };
        let played = played.clone();
        let source_slot = match request {
            Request::Drop(drop) => Some(drop.slot),
            Request::PickUp(..) => None,
        };
        match mark_pending(&played, open, request.kind(), source_slot) {
            GroundStart::Started => Ok((playing, played)),
            GroundStart::Pending => Err(Flow::Ignore),
            GroundStart::Refused => Err(request.refused()),
            GroundStart::Unavailable => Err(Flow::Close(CloseReason::Refused)),
        }
    }

    // Sent before this task can yield: a job scheduled late would find the key on another pile.
    fn queue_pickup(&self, request: &Request, player: PlayerId, index: u16, reply: oneshot::Sender<GroundPickupLease>) {
        if let Request::PickUp(pickup, seen) = request {
            // A stopped world drops the sender, which the job reads as a refusal.
            let _ = self
                .presence
                .0
                .world
                .queue_ground_pickup(player, index, (pickup.index, *seen), reply);
        }
    }
}

fn mark_pending(played: &Played, open: bool, kind: GroundRequestKind, source_slot: Option<u8>) -> GroundStart {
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
        || played.progress.inventory_expired.is_completed()
        || played.inventory.trade.is_reserved()
        || state.pending.is_some()
        || state.economic_operation_is_pending()
    {
        return GroundStart::Refused;
    }
    if source_slot
        .and_then(|slot| state.slots.get(&slot))
        .is_some_and(|item| played.owes_death_item(item.id))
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

pub(super) fn invalidate_inventory(played: &Played) {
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
    async fn run_ground(
        &self,
        played: &Played,
        request: &Request,
        attempt: GroundAttempt,
        reserved: oneshot::Receiver<GroundPickupLease>,
    ) -> Flow {
        match request {
            Request::Drop(wanted) => self.run_drop(played, request, wanted, attempt).await,
            Request::PickUp(..) => self.run_pickup(played, request, attempt, reserved).await,
        }
    }

    async fn run_drop(&self, played: &Played, request: &Request, wanted: &DropItem, attempt: GroundAttempt) -> Flow {
        let Some(_hold) = self.flush_wear(played, attempt.token).await else {
            return request.refused();
        };
        let Some(pending) = self.prepare_ground_drop(played, attempt.index, wanted).await else {
            let _ = attempt.released.send(());
            return request.refused();
        };
        self.transfer_ground(played, request, pending, attempt).await
    }

    // The answer is always read, even once cancelled: a lease dropped unread would never be given back.
    async fn run_pickup(
        &self,
        played: &Played,
        request: &Request,
        attempt: GroundAttempt,
        reserved: oneshot::Receiver<GroundPickupLease>,
    ) -> Flow {
        let Ok(lease) = reserved.await else {
            let _ = attempt.released.send(());
            return request.refused();
        };
        let flush = self.flush_wear(played, attempt.token);
        tokio::pin!(flush);
        // A cancelled request frees the pile and the walk at once, but a wear write still completes.
        match cancellable_attempt(&attempt.cancel, &mut flush).await {
            Some(Some(hold)) => self.save_pickup(played, request, (lease, hold), attempt).await,
            Some(None) => {
                self.abandon_pickup(played, lease, attempt.released).await;
                request.refused()
            }
            None => {
                self.abandon_pickup(played, lease, attempt.released).await;
                let _ = flush.await;
                request.refused()
            }
        }
    }

    async fn save_pickup(
        &self,
        played: &Played,
        request: &Request,
        (lease, _hold): (GroundPickupLease, Hold),
        attempt: GroundAttempt,
    ) -> Flow {
        let id = cancellable_attempt(&attempt.cancel, self.ground_operation_id()).await;
        let Some(id) = id.flatten() else {
            self.abandon_pickup(played, lease, attempt.released).await;
            return request.refused();
        };
        let (item, instance) = match &lease.goods {
            PickupGoods::Stored { id, item } => (ItemId::from_u128(*id), item),
            PickupGoods::Loot(goods) => {
                let goods = goods.clone();
                return self.pick_up_loot(played, (id, lease, goods), attempt).await;
            }
        };
        let Some(plan) = pickup_plan(played, item, instance) else {
            self.abandon_pickup(played, lease, attempt.released).await;
            return request.refused();
        };
        let operation = GroundOperation {
            id,
            item: plan.id,
            ground: self.ground_location(lease.reservation.map.0, lease.reservation.cell),
            transfer: GroundTransfer::PickUp(plan.position),
        };
        let lease = Lease::PickUp(lease);
        let pending = PendingGround { lease, plan, operation };
        self.transfer_ground(played, request, pending, attempt).await
    }

    /// Gives back a pickup that never reached its save.
    async fn abandon_pickup(&self, played: &Played, lease: GroundPickupLease, released: oneshot::Sender<()>) {
        let _ = self.0.world.finish_ground_pickup(lease.reservation, false).await;
        let _ = self.0.world.release_ground_movement(played.player, lease.movement);
        let _ = released.send(());
    }

    async fn transfer_ground(
        &self,
        played: &Played,
        request: &Request,
        pending: PendingGround,
        attempt: GroundAttempt,
    ) -> Flow {
        let admission = (&attempt.cancel, attempt.token, None);
        let _ = self
            .attempt_ground(played, &pending.plan, &pending.operation, admission)
            .await;
        let _ = self
            .0
            .world
            .release_ground_movement(played.player, pending.lease.movement());
        let _ = attempt.released.send(());
        self.resolve_ground(played, request, pending).await.0
    }

    async fn attempt_ground(
        &self,
        played: &Played,
        plan: &ItemPlan,
        operation: &GroundOperation,
        // A death being settled is owed even after the world stops admitting new operations.
        (cancel, token, snapshot): (&CancellationToken, SessionToken, Option<&mut Option<StoredInventory>>),
    ) -> Option<InventoryResult> {
        let participant = InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token,
        };
        let item_only = snapshot.is_none() && matches!(operation.transfer, GroundTransfer::Drop(_));
        let query =
            self.0
                .database
                .apply_ground_operation(operation, participant, |inventory, ground| {
                    let current = (snapshot.is_some() || self.economy_open())
                        && !played.progress.stale.is_completed()
                        && !played.progress.inventory_expired.is_completed()
                        && played.inventory.state.lock().is_ok_and(|state| {
                            state.matches_items(inventory) && (item_only || state.zen == inventory.zen)
                        })
                        && ground_matches(operation, plan, ground);
                    if current && let Some(snapshot) = snapshot {
                        *snapshot = Some(inventory.clone());
                    }
                    current
                });
        let attempted = cancellable_attempt(
            cancel,
            database_deadline(self.0.limits.database_timeout, "ground transfer", query),
        )
        .await;
        if let Some(Err(error)) = &attempted {
            warn!(%error, id = ?operation.id, "resolving ground transfer");
        }
        attempted.and_then(Result::ok)
    }

    async fn ground_operation_id(&self) -> Option<OperationId> {
        database_deadline(
            self.0.limits.database_timeout,
            "ground operation id",
            self.0.database.new_operation_id(),
        )
        .await
        .ok()
    }

    async fn prepare_ground_drop(&self, played: &Played, index: u16, request: &DropItem) -> Option<PendingGround> {
        let id = self.ground_operation_id().await?;
        let plan = drop_plan(played, request.slot).filter(|plan| !played.owes_death_item(plan.id))?;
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
        let lease = Lease::Drop(lease);
        Some(PendingGround { lease, plan, operation })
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
        self.conclude_ground(played, request, pending, result).await
    }

    async fn conclude_ground(
        &self,
        played: &Played,
        request: &Request,
        pending: PendingGround,
        result: GroundReconciliation,
    ) -> (Flow, bool) {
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
            if let Some(receipt) = self.ground_receipt(operation).await {
                return Some(receipt);
            }
            if !self.ground_retry_wait().await {
                return None;
            }
        }
    }

    async fn ground_receipt(&self, operation: &GroundOperation) -> Option<GroundReconciliation> {
        let query = self.0.database.reconcile_ground_operation(operation);
        database_deadline(self.0.limits.database_timeout, "recover ground transfer", query)
            .await
            .inspect_err(|error| warn!(%error, id = ?operation.id, "ground transfer is still uncertain"))
            .ok()
    }

    pub(super) async fn ground_retry_wait(&self) -> bool {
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
            .is_some_and(|item| ground_instance(&plan.catalog, item).as_ref() == Some(&plan.instance));
        let inventory_matches = confirmed_inventory(&inventories, &plan, &lease);
        let projected = self.replace_inventory(played, inventories);
        let coherent = match &lease {
            Lease::Drop(_) => here && exact,
            Lease::PickUp(_) => !here,
        };
        let is_drop = matches!(&lease, Lease::Drop(_));
        let publish_here = here && (!is_drop || exact);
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
            if applied && is_drop {
                self.expire_death_inventory(played);
            } else {
                invalidate_inventory(played);
            }
            return (Flow::Close(CloseReason::Refused), true);
        }
        if !applied && projected == Some(false) {
            return (Flow::Close(CloseReason::Refused), true);
        }
        (request.response(plan.wire_slot, plan.bytes, applied), applied)
    }

    pub(super) fn replace_inventory(
        &self,
        played: &Played,
        inventories: Vec<storage::StoredInventory>,
    ) -> Option<bool> {
        let stored = inventories
            .into_iter()
            .find(|inventory| inventory.character == played.character.id)?;
        let mut state = played.inventory.state.lock().ok()?;
        let preserve_zen = matches!(
            state.ground_pending,
            Some(GroundRequestKind::Drop | GroundRequestKind::DeathDrop)
        );
        let unchanged = if preserve_zen {
            state.matches_items(&stored)
        } else {
            state.matches(&stored)
        };
        let mut latest = CharacterInventory::load(state.catalog.clone(), stored).ok()?;
        latest.adopt_wear(&state);
        latest.restored_equipment(&played.character).ok()?;
        self.refresh_equipment(played, &state, &latest)?;
        latest.ground_pending = state.ground_pending;
        if preserve_zen {
            // A death charge can have updated Zen after this item receipt read the inventory.
            latest.zen = state.zen;
            latest.pending = state.pending.take();
        }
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

impl Presence {
    /// Leaves one item where the character died, on the map of the death even if it has moved since.
    pub(super) async fn drop_on_death(
        &self,
        played: &Played,
        token: SessionToken,
        (item, map, cell): (ItemId, MapNumber, Cell),
        remaining: Duration,
    ) -> DeathDrop {
        if played.progress.stale.is_completed() {
            return DeathDrop::Unconfirmed("the local inventory was discarded");
        }
        let deadline = Instant::now() + remaining;
        match mark_pending(played, true, GroundRequestKind::DeathDrop, None) {
            GroundStart::Started => {}
            GroundStart::Pending | GroundStart::Refused => return DeathDrop::Busy,
            GroundStart::Unavailable => return DeathDrop::Abandoned("the inventory is unusable"),
        }
        // The exit charges deaths while it holds the checkpoint, so this flush never waits for it.
        let wear = tokio::time::timeout_at(deadline, self.flush_wear_if_free(played, token)).await;
        let Ok(Some(_wear)) = wear else {
            clear_pending(played);
            return DeathDrop::Busy;
        };
        match self.run_death_drop(played, token, (item, map, cell), deadline).await {
            DeathAttempt::Over(outcome) => {
                if !played.progress.inventory_expired.is_completed() {
                    clear_pending(played);
                }
                outcome
            }
            DeathAttempt::InDoubt(transfer, deadline) => self.reconcile_later(played, *transfer, deadline),
        }
    }

    // One look at the receipt: the death settles inside an exit, which must not wait for it.
    async fn run_death_drop(
        &self,
        played: &Played,
        token: SessionToken,
        owed: (ItemId, MapNumber, Cell),
        deadline: Instant,
    ) -> DeathAttempt {
        let prepare = self.start_death_drop(played, owed, self.ground_operation_id());
        let transfer = match tokio::time::timeout_at(deadline, prepare).await {
            Ok(Ok(transfer)) => transfer,
            Ok(Err(outcome)) => return DeathAttempt::Over(outcome),
            Err(_) => return DeathAttempt::Over(DeathDrop::Abandoned("the retry deadline expired preparing the drop")),
        };
        let pending = &transfer.pending;
        let cancel = CancellationToken::new();
        let mut snapshot = None;
        let write = self.attempt_ground(
            played,
            &pending.plan,
            &pending.operation,
            (&cancel, token, Some(&mut snapshot)),
        );
        match tokio::time::timeout_at(deadline, write).await {
            Ok(Some(InventoryResult::Resolved(InventoryOutcome::Rejected(reason)))) => {
                return DeathAttempt::Over(self.refused_death_drop(played, transfer, reason).await);
            }
            Ok(Some(InventoryResult::Resolved(outcome @ InventoryOutcome::Applied { .. }))) => {
                return DeathAttempt::Over(self.committed_death_drop(played, transfer, outcome, snapshot).await);
            }
            _ => {}
        }
        let receipt = self.ground_receipt(&transfer.pending.operation);
        match tokio::time::timeout_at(deadline, receipt).await {
            Ok(Some(receipt)) => DeathAttempt::Over(self.finish_death_drop(played, transfer, receipt).await),
            _ => DeathAttempt::InDoubt(Box::new(transfer), deadline),
        }
    }

    async fn committed_death_drop(
        &self,
        played: &Played,
        transfer: DeathTransfer,
        outcome: InventoryOutcome,
        snapshot: Option<StoredInventory>,
    ) -> DeathDrop {
        let operation = transfer.pending.operation;
        if let Some(confirmed) = snapshot.and_then(|snapshot| committed_drop(operation, outcome, snapshot)) {
            return self.finish_death_drop(played, transfer, confirmed).await;
        }
        // A replay can confirm the drop without supplying a snapshot of its source.
        let pending = transfer.pending;
        let status = GroundSettlement {
            applied: true,
            here: true,
            operation: Some(operation),
        };
        let _ = self.settle_ground(pending.lease, &pending.plan, status).await;
        self.expire_death_inventory(played);
        DeathDrop::Left
    }

    pub(super) fn expire_death_inventory(&self, played: &Played) {
        played.progress.inventory_expired.call_once(|| {
            let _ = self
                .0
                .world
                .send(ToWorld::DeathDropUnconfirmed { player: played.player });
        });
    }

    async fn refused_death_drop(
        &self,
        played: &Played,
        transfer: DeathTransfer,
        reason: InventoryRejection,
    ) -> DeathDrop {
        let _ = self
            .uncommitted_ground(played, &transfer.request, transfer.pending)
            .await;
        DeathDrop::Abandoned(death_drop_rejection(reason))
    }

    // The inventory stays marked and the floor reserved until the same operation is accounted for.
    fn reconcile_later(&self, played: &Played, transfer: DeathTransfer, deadline: Instant) -> DeathDrop {
        let (answer, doubt) = oneshot::channel();
        let presence = self.clone();
        let owner = played.clone();
        let task = self.0.jobs.spawn(async move {
            let receipt = presence.wait_ground_receipt(&transfer.pending.operation);
            let outcome = match tokio::time::timeout_at(deadline, receipt).await {
                Ok(Some(receipt)) => presence.finish_death_drop(&owner, transfer, receipt).await,
                Ok(None) => presence.retire_unconfirmed_drop(&owner, transfer, UNCONFIRMED).await,
                Err(_) => {
                    presence
                        .retire_unconfirmed_drop(
                            &owner,
                            transfer,
                            "the transfer was still uncertain at the retry deadline",
                        )
                        .await
                }
            };
            if !owner.progress.inventory_expired.is_completed() {
                clear_pending(&owner);
            }
            let _ = answer.send(outcome);
        });
        if task.is_none() {
            clear_pending(played);
            return DeathDrop::Unconfirmed(UNCONFIRMED);
        }
        DeathDrop::InDoubt(doubt)
    }

    async fn retire_unconfirmed_drop(
        &self,
        played: &Played,
        transfer: DeathTransfer,
        reason: &'static str,
    ) -> DeathDrop {
        warn!(item = ?transfer.item, operation = ?transfer.pending.operation.id, reason, "retiring a death drop in doubt");
        let pending = transfer.pending;
        let status = GroundSettlement {
            applied: false,
            here: false,
            operation: None,
        };
        let _ = self.settle_ground(pending.lease, &pending.plan, status).await;
        self.expire_death_inventory(played);
        DeathDrop::Unconfirmed(reason)
    }

    async fn start_death_drop(
        &self,
        played: &Played,
        (item, map, cell): (ItemId, MapNumber, Cell),
        operation_id: impl std::future::Future<Output = Option<OperationId>>,
    ) -> Result<DeathTransfer, DeathDrop> {
        let Some(slot) = slot_of(played, item) else {
            return Err(DeathDrop::Abandoned("the item is no longer in the inventory"));
        };
        let Some(id) = operation_id.await else {
            return Err(DeathDrop::Retry("no operation id from the database"));
        };
        let Some(plan) = drop_plan(played, slot) else {
            return Err(DeathDrop::Abandoned("the item cannot be dropped"));
        };
        if plan.id != item {
            return Err(DeathDrop::Abandoned("another item replaced the one named for the drop"));
        }
        let Some(reservation) = self.0.world.reserve_death_drop(map, item.as_u128(), cell).await else {
            return Err(DeathDrop::Retry("no room on the floor of the map of the death"));
        };
        let operation = GroundOperation {
            id,
            item: plan.id,
            ground: self.ground_location(reservation.map.0, cell),
            transfer: GroundTransfer::Drop(plan.position),
        };
        let request = Request::Drop(DropItem {
            x: cell.x,
            y: cell.y,
            slot: plan.wire_slot,
        });
        let lease = Lease::Drop(GroundDropLease {
            reservation,
            movement: 0,
        });
        let pending = PendingGround { lease, plan, operation };
        Ok(DeathTransfer { item, request, pending })
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(super) async fn death_drop_with_replaced_slot_for_test(
        &self,
        played: &Played,
        (slot, map, cell): (u8, MapNumber, Cell),
    ) -> Option<bool> {
        let original = played.inventory.state.lock().ok()?.slots.get(&slot)?.id;
        let replacement = ItemId::from_u128(9);
        let operation_id = async {
            let operation_id = self.ground_operation_id().await?;
            let mut inventory = played.inventory.state.lock().ok()?;
            inventory.slots.get_mut(&slot)?.id = replacement;
            Some(operation_id)
        };

        let result = self.start_death_drop(played, (original, map, cell), operation_id).await;
        let mut inventory = played.inventory.state.lock().ok()?;
        inventory.slots.get_mut(&slot).filter(|item| item.id == replacement)?.id = original;
        Some(matches!(result, Err(DeathDrop::Abandoned(_))))
    }

    async fn finish_death_drop(
        &self,
        played: &Played,
        transfer: DeathTransfer,
        receipt: GroundReconciliation,
    ) -> DeathDrop {
        let DeathTransfer { item, request, pending } = transfer;
        let wire_slot = pending.plan.wire_slot;
        let rejected = match &receipt {
            GroundReconciliation::Resolved {
                outcome: InventoryOutcome::Rejected(reason),
                ..
            } => Some(*reason),
            _ => None,
        };
        // The reply is for a client request; here the item itself says whether it left.
        let _ = self.conclude_ground(played, &request, pending, receipt).await;
        if let Some(reason) = rejected {
            return DeathDrop::Abandoned(death_drop_rejection(reason));
        }
        if played.progress.stale.is_completed() {
            return DeathDrop::Unconfirmed("the transfer left the local inventory unusable");
        }
        if played.progress.inventory_expired.is_completed() {
            return DeathDrop::Left;
        }
        // A new session token, a failed write or a refusal leave it where it was.
        if slot_of(played, item).is_some() {
            return DeathDrop::Retry("the transfer was not recorded");
        }
        let lost = ToWorld::ItemLost {
            player: played.player,
            slot: wire_slot,
        };
        let _ = self.0.world.send(lost);
        DeathDrop::Left
    }
}

fn committed_drop(
    operation: GroundOperation,
    outcome: InventoryOutcome,
    mut inventory: StoredInventory,
) -> Option<GroundReconciliation> {
    let GroundTransfer::Drop(position) = operation.transfer else {
        return None;
    };
    let index = inventory
        .items
        .iter()
        .position(|held| held.id == operation.item && held.slot == position.slot)?;
    let stored = inventory.items.remove(index);
    Some(GroundReconciliation::Resolved {
        outcome,
        inventories: vec![inventory],
        item: Some(GroundItem {
            id: stored.id,
            location: operation.ground,
            definition: stored.definition,
            level: stored.level,
            durability: stored.durability,
            options: stored.options,
        }),
    })
}

fn death_drop_rejection(reason: InventoryRejection) -> &'static str {
    match reason {
        InventoryRejection::SlotOccupied => "storage rejected the death drop because the destination is occupied",
        InventoryRejection::StateChanged => "storage rejected the death drop because the item moved",
        InventoryRejection::ItemsLocked => "storage rejected the death drop because items are locked",
        InventoryRejection::InvalidChange => "storage rejected the death drop because its inventory did not match",
    }
}

/// Where an item is now; it may have been moved since it was chosen.
fn slot_of(played: &Played, item: ItemId) -> Option<u8> {
    let state = played.inventory.state.lock().ok()?;
    state
        .slots
        .iter()
        .find(|(_, held)| held.id == item)
        .map(|(&slot, _)| slot)
}

pub(super) async fn cancellable_attempt<T>(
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
            item.slot == plan.position.slot
                && item_instance(&plan.catalog, item.clone()).ok().as_ref() == Some(&plan.instance)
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
        catalog: state.catalog.clone(),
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
        catalog: state.catalog.clone(),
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

fn ground_matches(operation: &GroundOperation, plan: &ItemPlan, ground: Option<&GroundItem>) -> bool {
    match operation.transfer {
        GroundTransfer::Drop(_) => ground.is_none(),
        GroundTransfer::PickUp(_) => ground.is_some_and(|item| {
            item.id == operation.item
                && item.location == operation.ground
                && ground_instance(&plan.catalog, item).as_ref() == Some(&plan.instance)
        }),
    }
}

fn ground_instance(catalog: &game::items::ItemCatalog, item: &GroundItem) -> Option<ItemInstance> {
    item_instance(
        catalog,
        StoredItem {
            id: item.id,
            slot: ItemSlot::Inventory(0),
            definition: item.definition.clone(),
            level: item.level,
            durability: item.durability,
            options: item.options.clone(),
        },
    )
    .ok()
}

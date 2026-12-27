use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use game::trade::TradePlan;
use game::{Grid, Inventory, PlayerId, Size};
use storage::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryResult, ItemAttributes, ItemExpectation, ItemId, ItemMove, ItemPosition, ItemSlot, OperationId,
    StoredItemOption, ZenChange,
};
use tokio::time::timeout;

use super::gear::Settled;
use super::inventory::equipment_refresh;
use super::saves::Checkpoint;
use super::{Played, Playing, TradeLink};
use crate::character_inventory::{CharacterInventory, InventorySnapshot};
use crate::wear::Hold;
use crate::world_thread::{TradeItemSnapshot, TradePeers};

pub(crate) struct PreparedTradeOperation {
    pub(crate) operation: InventoryOperation,
    pub(crate) participants: [InventoryParticipant; 2],
    snapshots: [InventorySnapshot; 2],
    played: [Arc<Played>; 2],
    trade_id: game::trade::TradeId,
    players: [PlayerId; 2],
    links: [TradeLink; 2],
    submitted: AtomicU8,
    installed: AtomicBool,
    known_committed: AtomicBool,
    /// Stops the wear of both sides until the settlement is over.
    _wear_holds: [Hold; 2],
}

pub(crate) struct TradeReceipt {
    id: OperationId,
    outcome: InventoryOutcome,
    inventories: Vec<storage::StoredInventory>,
}

#[cfg(all(test, feature = "obfuscation"))]
impl TradeReceipt {
    pub(crate) fn is_applied(&self) -> bool {
        matches!(self.outcome, InventoryOutcome::Applied { .. })
    }
}

#[derive(Debug)]
pub(crate) enum TradePreparationError {
    NoRoom,
    Unavailable,
}

pub(crate) enum TradeSubmission {
    Resolved(TradeReceipt),
    NotPlaying,
    Conflict,
    NotCommitted,
    Uncertain,
}

impl PreparedTradeOperation {
    pub(crate) fn install(&self, receipt: TradeReceipt) -> Option<[Vec<protocol::Packet>; 2]> {
        if receipt.id != self.operation.id {
            return None;
        }
        let TradeReceipt {
            inventories, outcome, ..
        } = receipt;
        if inventories.len() != 2 || Arc::ptr_eq(&self.played[0].inventory.state, &self.played[1].inventory.state) {
            return None;
        }
        let load = |side: usize| {
            let played = &self.played[side];
            if !played.inventory.trade.owns(self.trade_id) {
                return None;
            }
            let row = inventories
                .iter()
                .find(|row| row.character == played.character.id)?
                .clone();
            let previous = played.inventory.state.lock().ok()?;
            let mut state = CharacterInventory::load(previous.catalog.clone(), row).ok()?;
            state.adopt_wear(&previous);
            drop(previous);
            state.restored_equipment(&played.character).ok()?;
            let packets = receipt_packets(&state, &outcome)?;
            Some((state, packets))
        };
        let (first, first_packets) = load(0)?;
        let (second, second_packets) = load(1)?;
        self.publish([first, second])?;
        Some([first_packets, second_packets])
    }

    /// Installs both inventories or neither, and tells the world once what the reload changed.
    fn publish(&self, [first, second]: [CharacterInventory; 2]) -> Option<()> {
        let presence = super::Presence(self.links[0].2.upgrade()?);
        let state = |side: usize| self.played[side].inventory.state.lock().ok();
        let (mut a, mut b) = if self.players[0] < self.players[1] {
            let a = state(0)?;
            (a, state(1)?)
        } else {
            let b = state(1)?;
            (state(0)?, b)
        };
        let changes = [
            equipment_refresh(&self.played[0], &a, &first)?,
            equipment_refresh(&self.played[1], &b, &second)?,
        ];
        if self.installed.swap(true, Ordering::AcqRel) {
            return None;
        }
        *a = first;
        *b = second;
        for (played, change) in self.played.iter().zip(changes) {
            if let Some(change) = change {
                presence.send_equipment(played.player, change)?;
            }
        }
        Some(())
    }

    fn authorize(&self, peers: &TradePeers, stored: &[storage::StoredInventory]) -> bool {
        self.matches(stored)
            && self.belongs_to(peers)
            && peers.links.iter().all(TradeLink::is_online)
            && peers
                .outboxes
                .as_ref()
                .is_some_and(|outboxes| outboxes.iter().all(|outbox| !outbox.is_closed()))
            && self.played.iter().all(|played| {
                played.inventory.trade.owns(self.trade_id)
                    && !played.progress.stale.is_completed()
                    && !played.progress.stopped.is_cancelled()
            })
            && peers.lease.as_ref().is_some_and(|lease| lease.seal())
    }

    fn belongs_to(&self, peers: &TradePeers) -> bool {
        self.trade_id == peers.id
            && self.players == peers.players
            && self.links.iter().zip(&peers.links).all(|(a, b)| a.same_link(b))
    }

    pub(crate) fn matches(&self, stored: &[storage::StoredInventory]) -> bool {
        stored.len() == 2
            && self
                .snapshots
                .iter()
                .all(|snapshot| stored.iter().any(|inventory| snapshot.matches(inventory)))
    }
}

fn receipt_packets(state: &CharacterInventory, outcome: &InventoryOutcome) -> Option<Vec<protocol::Packet>> {
    let zen = u32::try_from(state.zen).ok()?;
    let balance = protocol::profiles::custom_1_02_09::game::ZenBalance { zen }
        .write()
        .ok()?;
    let result = protocol::profiles::custom_1_02_09::game::TradeResult {
        result: match outcome {
            InventoryOutcome::Applied { .. } => 1,
            InventoryOutcome::Rejected(storage::InventoryRejection::SlotOccupied) => 2,
            InventoryOutcome::Rejected(_) => 0,
        },
    }
    .write()
    .ok()?;
    let inventory = state.packet().ok()?;
    Some(if matches!(outcome, InventoryOutcome::Applied { .. }) {
        vec![balance, result, inventory]
    } else {
        vec![inventory, balance, result]
    })
}

impl TradePeers {
    pub(crate) async fn submit_once(&self, prepared: &PreparedTradeOperation, wait: Duration) -> TradeSubmission {
        if !prepared.belongs_to(self) || !std::sync::Weak::ptr_eq(&self.links[0].2, &self.links[1].2) {
            return TradeSubmission::Conflict;
        }
        let Some(presence) = self.links[0].2.upgrade() else {
            return TradeSubmission::NotPlaying;
        };
        let Some((a, b)) = self.current_links() else {
            return TradeSubmission::NotPlaying;
        };
        let first_low = self.players[0] < self.players[1];
        let (low, high) = ordered(first_low, &a, &b);
        let Ok(low) = timeout(wait, low.playing.lock()).await else {
            return TradeSubmission::NotPlaying;
        };
        let Ok(high) = timeout(wait, high.playing.lock()).await else {
            return TradeSubmission::NotPlaying;
        };
        let (first, second) = ordered(first_low, &low, &high);
        let current = [
            selected(first, self.players[0], self.id),
            selected(second, self.players[1], self.id),
        ];
        if !current
            .into_iter()
            .zip(&prepared.played)
            .all(|(current, expected)| current.is_some_and(|actual| Arc::ptr_eq(actual, expected)))
        {
            return TradeSubmission::NotPlaying;
        }
        if prepared
            .submitted
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return TradeSubmission::Conflict;
        }
        let result = timeout(
            wait,
            presence.database.apply_checked_inventory_operation(
                &prepared.operation,
                &prepared.participants,
                |stored| presence.registry.borrow().is_accepting_players && prepared.authorize(self, stored),
            ),
        )
        .await;
        prepared.submitted.store(2, Ordering::Release);
        match result {
            Ok(Ok(InventoryResult::NotPlaying)) => TradeSubmission::NotPlaying,
            Ok(Ok(InventoryResult::IdConflict)) => TradeSubmission::Conflict,
            Ok(Ok(InventoryResult::Resolved(_))) => {
                prepared.known_committed.store(true, Ordering::Release);
                self.recover_operation(prepared, wait).await
            }
            _ => self.recover_operation(prepared, wait).await,
        }
    }

    pub(crate) async fn recover_operation(&self, prepared: &PreparedTradeOperation, wait: Duration) -> TradeSubmission {
        if !prepared.belongs_to(self) || prepared.submitted.load(Ordering::Acquire) != 2 {
            return TradeSubmission::Conflict;
        }
        #[cfg(test)]
        if let Some(lease) = &self.lease
            && forced_uncertainty(&lease.1).await
        {
            return TradeSubmission::Uncertain;
        }
        let Some(presence) = self.links[0].2.upgrade() else {
            return TradeSubmission::Uncertain;
        };
        if !std::sync::Weak::ptr_eq(&self.links[0].2, &self.links[1].2) {
            return TradeSubmission::Conflict;
        }
        match timeout(
            wait,
            presence.database.reconcile_inventory_operation(&prepared.operation),
        )
        .await
        {
            Ok(Ok(InventoryReconciliation::Resolved { outcome, inventories })) => {
                TradeSubmission::Resolved(TradeReceipt {
                    id: prepared.operation.id,
                    outcome,
                    inventories,
                })
            }
            Ok(Ok(InventoryReconciliation::IdConflict)) => TradeSubmission::Conflict,
            Ok(Ok(InventoryReconciliation::NotCommitted)) if !prepared.known_committed.load(Ordering::Acquire) => {
                TradeSubmission::NotCommitted
            }
            _ => TradeSubmission::Uncertain,
        }
    }

    fn plan_links(
        &self,
        plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
    ) -> Option<(Arc<super::Link>, Arc<super::Link>)> {
        if plan.id != self.id || plan.players != self.players {
            return None;
        }
        self.current_links()
    }

    pub(crate) async fn prepare_operation(
        &self,
        plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
        id: OperationId,
        balance_limit: u64,
        wait: Duration,
    ) -> Result<PreparedTradeOperation, TradePreparationError> {
        let mut no_room = false;
        self.prepare_inner(plan, (id, balance_limit), wait, &mut no_room)
            .await
            .ok_or(if no_room {
                TradePreparationError::NoRoom
            } else {
                TradePreparationError::Unavailable
            })
    }

    async fn prepare_inner(
        &self,
        plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
        (id, balance_limit): (OperationId, u64),
        wait: Duration,
        no_room: &mut bool,
    ) -> Option<PreparedTradeOperation> {
        let (a, b) = self.plan_links(plan)?;
        let first_low = self.players[0] < self.players[1];
        let (low, high) = ordered(first_low, &a, &b);
        let low = timeout(wait, low.playing.lock()).await.ok()?;
        let high = timeout(wait, high.playing.lock()).await.ok()?;
        let (first, second) = ordered(first_low, &low, &high);
        let first = selected(first, self.players[0], self.id)?;
        let second = selected(second, self.players[1], self.id)?;
        self.prepare_locked(plan, (id, balance_limit, no_room), wait, (first, second))
            .await
    }

    async fn prepare_locked(
        &self,
        plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
        (id, balance_limit, no_room): (OperationId, u64, &mut bool),
        wait: Duration,
        (first, second): (&Arc<Played>, &Arc<Played>),
    ) -> Option<PreparedTradeOperation> {
        let first_low = self.players[0] < self.players[1];
        let (low, high) = ordered(first_low, first, second);
        let mut low_checkpoint = timeout(wait, low.progress.checkpoint.lock()).await.ok()?;
        let mut high_checkpoint = timeout(wait, high.progress.checkpoint.lock()).await.ok()?;
        // Held before the save, so no wear arrives between it and the end of the settlement.
        let wear_holds = [hold_wear(low)?, hold_wear(high)?];
        let (first_link, second_link) = (&self.links[0], &self.links[1]);
        let (low_link, high_link) = ordered(first_low, first_link, second_link);
        self.save_wear_for_trade(low, low_link, &mut low_checkpoint).await?;
        self.save_wear_for_trade(high, high_link, &mut high_checkpoint).await?;
        let (first_checkpoint, second_checkpoint) = ordered(first_low, &low_checkpoint, &high_checkpoint);
        if [first_checkpoint, second_checkpoint]
            .iter()
            .any(|save| save.uncertain.is_some())
        {
            return None;
        }
        let first_state = first.inventory.state.lock().ok()?;
        let second_state = second.inventory.state.lock().ok()?;
        if !available_inventory(&first_state) || !available_inventory(&second_state) {
            return None;
        }
        let sides = [
            Side {
                played: first,
                state: &first_state,
                link: &self.links[0],
                version: first_checkpoint.version,
            },
            Side {
                played: second,
                state: &second_state,
                link: &self.links[1],
                version: second_checkpoint.version,
            },
        ];
        make_operation(plan, sides, (id, wear_holds), balance_limit, no_room)
    }
}

impl TradePeers {
    async fn save_wear_for_trade(&self, played: &Played, link: &TradeLink, checkpoint: &mut Checkpoint) -> Option<()> {
        let presence = super::Presence(link.2.upgrade()?);
        let settled = presence.flush_wear_locked(played, link.1, checkpoint).await;
        matches!(settled, Ok(Settled::Clean)).then_some(())
    }
}

fn ordered<T>(first_low: bool, first: T, second: T) -> (T, T) {
    if first_low { (first, second) } else { (second, first) }
}

fn hold_wear(played: &Played) -> Option<Hold> {
    Some(played.inventory.state.lock().ok()?.wear.hold())
}

fn available_inventory(state: &CharacterInventory) -> bool {
    state.pending.is_none() && !state.economic_operation_is_pending()
}

struct Side<'a> {
    played: &'a Arc<Played>,
    state: &'a CharacterInventory,
    link: &'a TradeLink,
    version: storage::SaveVersion,
}

fn selected(state: &Option<Playing>, player: PlayerId, id: game::trade::TradeId) -> Option<&Arc<Played>> {
    let Some(Playing::Active(played)) = state else {
        return None;
    };
    (played.player == player
        && !played.progress.stale.is_completed()
        && !played.progress.stopped.is_cancelled()
        && played.inventory.trade.owns(id))
    .then_some(played)
}

fn backpack(state: &CharacterInventory) -> Option<Inventory<u128>> {
    let mut inventory = Inventory::new(Grid::backpack());
    for (&slot, item) in &state.slots {
        let Some(game::CharacterSlot::Backpack(offset)) = game::CharacterSlot::from_index(slot) else {
            continue;
        };
        let definition = state.catalog.validate_instance(&item.instance).ok()?;
        inventory
            .place(
                item.id.as_u128(),
                Grid::backpack().position(offset).ok()?,
                Size {
                    width: definition.size[0],
                    height: definition.size[1],
                },
            )
            .ok()?;
    }
    Some(inventory)
}

fn same_offers(plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>, sides: &[Side<'_>; 2]) -> bool {
    (0..2).all(|side| {
        plan.offers[side].items.iter().all(|offered| {
            sides[side]
                .state
                .slots
                .get(&offered.state.source_slot)
                .is_some_and(|item| item.id.as_u128() == offered.id && item.instance == offered.state.instance)
        })
    })
}

fn make_operation(
    plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
    sides: [Side<'_>; 2],
    (id, wear_holds): (OperationId, [Hold; 2]),
    limit: u64,
    no_room: &mut bool,
) -> Option<PreparedTradeOperation> {
    if !same_offers(plan, &sides) {
        return None;
    }
    let inventories = [backpack(sides[0].state)?, backpack(sides[1].state)?];
    let exchange = match game::trade::settlement::plan(
        [&inventories[0], &inventories[1]],
        [&plan.offers[0], &plan.offers[1]],
        [sides[0].state.zen, sides[1].state.zen],
        limit,
    ) {
        Ok(exchange) => exchange,
        Err(game::trade::settlement::SettlementError::Packing(game::trade::settlement::PackingError::NoRoom {
            ..
        })) => {
            *no_room = true;
            return None;
        }
        Err(_) => return None,
    };
    let changes = operation_changes(plan, &sides, exchange)?;
    let links = [sides[0].link.clone(), sides[1].link.clone()];
    let played = [sides[0].played.clone(), sides[1].played.clone()];
    let snapshots = [
        sides[0].state.snapshot(sides[0].played.character.id),
        sides[1].state.snapshot(sides[1].played.character.id),
    ];
    let participants = sides.map(|side| {
        Some(InventoryParticipant {
            character: side.played.character.id,
            run: side.link.2.upgrade()?.run,
            token: side.link.1,
        })
    });
    Some(PreparedTradeOperation {
        operation: InventoryOperation { id, changes },
        participants: [participants[0]?, participants[1]?],
        snapshots,
        played,
        trade_id: plan.id,
        players: plan.players,
        links,
        submitted: AtomicU8::new(0),
        installed: AtomicBool::new(false),
        known_committed: AtomicBool::new(false),
        _wear_holds: wear_holds,
    })
}

fn operation_changes(
    plan: &TradePlan<PlayerId, u128, TradeItemSnapshot>,
    sides: &[Side<'_>; 2],
    exchange: game::trade::settlement::Exchange<u128>,
) -> Option<Vec<InventoryChange>> {
    let mut changes = Vec::new();
    for side in sides {
        changes.push(InventoryChange::CheckVersion {
            character: side.played.character.id,
            account: side.link.3,
            expected: side.version,
        });
    }
    for (side, owner) in sides.iter().enumerate() {
        for offered in &plan.offers[side].items {
            changes.push(item_expectation(owner, offered)?);
        }
    }
    for transfer in exchange.transfers {
        changes.push(InventoryChange::Move(ItemMove {
            id: ItemId::from_u128(transfer.id),
            from: ItemPosition {
                character: sides[transfer.sender].played.character.id,
                slot: ItemSlot::Inventory(transfer.from),
            },
            to: ItemPosition {
                character: sides[transfer.recipient].played.character.id,
                slot: ItemSlot::Inventory(transfer.to),
            },
        }));
    }
    for (side, owner) in sides.iter().enumerate() {
        changes.push(InventoryChange::SetZen(ZenChange {
            character: owner.played.character.id,
            expected: owner.state.zen,
            balance: exchange.balances[side],
        }));
    }
    Some(changes)
}

fn item_expectation(
    side: &Side<'_>,
    offered: &game::trade::OfferedItem<u128, TradeItemSnapshot>,
) -> Option<InventoryChange> {
    let instance = &offered.state.instance;
    let slot = offered.state.source_slot.checked_sub(12)?;
    Some(InventoryChange::CheckItem(ItemExpectation {
        id: ItemId::from_u128(offered.id),
        at: ItemPosition {
            character: side.played.character.id,
            slot: ItemSlot::Inventory(slot),
        },
        definition: instance.definition.0.clone(),
        attributes: ItemAttributes {
            level: instance.level,
            durability: u16::from(instance.durability),
            options: instance
                .options
                .iter()
                .map(|(kind, &rank)| StoredItemOption {
                    definition: kind.key().to_owned(),
                    rank,
                })
                .collect(),
        },
    }))
}

impl super::PresenceSession {
    pub(crate) fn start_trade_confirmation(
        &self,
        world: crate::world_thread::WorldHandle,
        peers: TradePeers,
        (player, plan): (PlayerId, TradePlan<PlayerId, u128, TradeItemSnapshot>),
        balance_limit: u64,
    ) {
        let presence = self.presence.clone();
        let wait = self.trade_timeout();
        let abort_world = world.clone();
        let trade_id = peers.id;
        if self
            .presence
            .0
            .jobs
            .spawn(async move {
                run_confirmation(presence, world, peers, (player, plan), (balance_limit, wait)).await;
            })
            .is_none()
        {
            abort_world.abort_trade(player, trade_id);
        }
    }
}

async fn run_confirmation(
    presence: super::Presence,
    world: crate::world_thread::WorldHandle,
    peers: TradePeers,
    (player, plan): (PlayerId, TradePlan<PlayerId, u128, TradeItemSnapshot>),
    (balance_limit, wait): (u64, Duration),
) {
    let id = match super::database_deadline(wait, "trade operation id", presence.0.database.new_operation_id()).await {
        Ok(id) => id,
        Err(_) => {
            world.abort_trade(player, peers.id);
            return;
        }
    };
    let prepared = match peers.prepare_operation(&plan, id, balance_limit, wait).await {
        Ok(prepared) => prepared,
        Err(TradePreparationError::NoRoom) => {
            world.abort_trade_with_result(player, peers.id, 2);
            return;
        }
        Err(TradePreparationError::Unavailable) => {
            world.abort_trade(player, peers.id);
            return;
        }
    };
    finish_confirmation(presence, world, peers, prepared, (player, wait)).await;
}

async fn finish_confirmation(
    presence: super::Presence,
    world: crate::world_thread::WorldHandle,
    peers: TradePeers,
    prepared: PreparedTradeOperation,
    (player, wait): (PlayerId, Duration),
) {
    let mut result = peers.submit_once(&prepared, wait).await;
    if matches!(result, TradeSubmission::Uncertain) {
        let Some(recovered) = reconcile_trade_after_timeout(&presence.0.jobs.shutdown, &peers, &prepared, wait).await
        else {
            prepared.invalidate();
            peers.close_connections();
            return;
        };
        result = recovered;
    }
    match result {
        TradeSubmission::Resolved(receipt) => {
            if !peers.lease.as_ref().is_some_and(|lease| lease.claim_publication()) {
                return;
            }
            if let Some(packets) = prepared.install(receipt) {
                world.finish_trade(peers, packets).await;
            } else {
                prepared.invalidate();
                peers.close_connections();
                world.finish_trade(peers, [Vec::new(), Vec::new()]).await;
            }
        }
        TradeSubmission::NotPlaying | TradeSubmission::NotCommitted => {
            world.abort_trade(player, peers.id);
        }
        TradeSubmission::Conflict => {
            prepared.invalidate();
            peers.close_connections();
            world.abort_trade(player, peers.id);
        }
        TradeSubmission::Uncertain => {}
    }
}

async fn reconcile_trade_after_timeout(
    shutdown: &tokio_util::sync::CancellationToken,
    peers: &TradePeers,
    prepared: &PreparedTradeOperation,
    wait: Duration,
) -> Option<TradeSubmission> {
    let disconnect = trade_disconnect_deadline(wait);
    tokio::pin!(disconnect);
    let mut bound_connections = peers.lease.as_ref().is_some_and(|lease| lease.is_sealed());
    loop {
        let retry = retry_uncertain_trade(peers, prepared, wait);
        tokio::pin!(retry);
        loop {
            match wait_for_trade_retry(shutdown, &mut retry, &mut disconnect, bound_connections).await {
                TradeRetry::Recovered(TradeSubmission::Uncertain) => break,
                TradeRetry::Recovered(result) => return Some(result),
                TradeRetry::Cut => {
                    prepared.end_connections(peers);
                    bound_connections = false;
                }
                TradeRetry::Shutdown => return None,
            }
        }
    }
}

fn trade_disconnect_deadline(wait: Duration) -> tokio::time::Sleep {
    tokio::time::sleep(wait.saturating_mul(2))
}

#[cfg(test)]
async fn forced_uncertainty(gate: &super::TradeRecoveryGate) -> bool {
    if !gate.uncertain.load(Ordering::Acquire) {
        return false;
    }
    if gate.attempts.fetch_add(1, Ordering::Relaxed) == 1 {
        gate.first_retry.notify_one();
        gate.release.notified().await;
    }
    gate.uncertain.load(Ordering::Acquire)
}

enum TradeRetry {
    Recovered(TradeSubmission),
    Cut,
    Shutdown,
}

async fn wait_for_trade_retry(
    shutdown: &tokio_util::sync::CancellationToken,
    retry: impl std::future::Future<Output = TradeSubmission>,
    disconnect: impl std::future::Future<Output = ()>,
    bound_connections: bool,
) -> TradeRetry {
    tokio::select! {
        biased;
        result = retry => TradeRetry::Recovered(result),
        () = shutdown.cancelled() => TradeRetry::Shutdown,
        () = disconnect, if bound_connections => TradeRetry::Cut,
    }
}

async fn retry_uncertain_trade(
    peers: &TradePeers,
    prepared: &PreparedTradeOperation,
    wait: Duration,
) -> TradeSubmission {
    tokio::time::sleep(wait).await;
    peers.recover_operation(prepared, wait).await
}

impl PreparedTradeOperation {
    fn end_connections(&self, peers: &TradePeers) {
        for played in &self.played {
            played.progress.stopped.cancel();
        }
        peers.close_connections();
    }

    fn invalidate(&self) {
        for played in &self.played {
            played.progress.stale.call_once(|| {});
        }
    }
}

impl TradePeers {
    fn close_connections(&self) {
        for link in &self.links {
            if let Some(link) = link.0.upgrade() {
                link.outbox.close();
            }
        }
    }
}

#[cfg(test)]
mod connection_deadline_tests {
    use std::future::{pending, poll_fn, ready};
    use std::task::Poll;

    use super::*;

    #[tokio::test(start_paused = true)]
    async fn the_cut_fires_at_two_database_deadlines() {
        let shutdown = tokio_util::sync::CancellationToken::new();
        let wait = Duration::from_secs(2);
        let cut = trade_disconnect_deadline(wait);
        tokio::pin!(cut);
        let next = wait_for_trade_retry(&shutdown, pending(), &mut cut, true);
        tokio::pin!(next);
        tokio::time::advance(wait * 2 - Duration::from_millis(1)).await;
        poll_fn(|context| {
            assert!(std::future::Future::poll(next.as_mut(), context).is_pending());
            Poll::Ready(())
        })
        .await;
        tokio::time::advance(Duration::from_millis(1)).await;
        assert!(matches!(next.await, TradeRetry::Cut));
    }

    #[tokio::test]
    async fn a_ready_reconciliation_wins_over_a_simultaneous_cut() {
        let shutdown = tokio_util::sync::CancellationToken::new();
        let next = wait_for_trade_retry(&shutdown, ready(TradeSubmission::NotCommitted), ready(()), true);
        assert!(matches!(
            next.await,
            TradeRetry::Recovered(TradeSubmission::NotCommitted)
        ));
    }
}

//! Persists live wear and pays repairs, one versioned write at a time under the checkpoint.

use std::sync::atomic::Ordering;

use game::durability::{RepairCustomer, RepairPlan, RepairResponse, RepairRules, plan_repairs, repair_place};
use protocol::profiles::custom_1_02_09::game::RepairItem as RepairRequest;
use runtime::{CloseReason, Flow};
use storage::{
    DurabilityWrite, InventoryParticipant, ItemSlot, RepairCommand, RepairOwner, RepairReconciliation, RepairedItem,
    SaveResult, SaveVersion, SessionToken, StorageError, StoredInventory, StoredItemOption, WearRecovery, WearResult,
    WearSave,
};
use tracing::warn;

use super::owners::Link;
use super::saves::{Blocked, Checkpoint};
use super::{Played, Playing, Presence, PresenceSession, database_deadline};
use crate::character_inventory::CharacterInventory;
use crate::wear::{Hold, charges, is_own_revision, repair_offer, repair_packets, repair_result};
use crate::world_thread::shop::ShopLease;

/// A versioned item write whose outcome is not known yet.
#[derive(Clone)]
pub(super) enum GearAttempt {
    Wear(WearSave),
    Repair(Box<PendingRepair>),
}

#[derive(Clone)]
pub(super) struct PendingRepair {
    command: RepairCommand,
    charged: SaveVersion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Settled {
    /// Nothing is left in doubt; a repair was not applied.
    Clean,
    Repaired,
    /// Another writer changed the character: this session must stop writing.
    Stale,
    /// The token used does not play the character; the wear stays in doubt for the current one.
    Unowned,
}

impl Settled {
    /// What a position save must answer instead of writing.
    pub(super) fn refusal(self) -> Option<SaveResult> {
        match self {
            Self::Stale => Some(SaveResult::Stale),
            Self::Unowned => Some(SaveResult::NotPlaying),
            Self::Clean | Self::Repaired => None,
        }
    }
}

struct Quote {
    plan: RepairPlan,
    items: Vec<RepairedItem>,
    zen: u64,
}

struct RepairOrder<'a> {
    rules: &'a RepairRules,
    customer: RepairCustomer,
    slot: u8,
}

struct RepairSession<'a> {
    played: &'a Played,
    token: SessionToken,
    link: &'a Link,
}

fn answer(zen: u32) -> Flow {
    repair_result(zen).map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

impl Presence {
    /// Saves pending wear before an operation reads the rows; no wear is added while the hold lives.
    pub(super) async fn flush_wear(&self, played: &Played, token: SessionToken) -> Option<Hold> {
        self.flush_wear_or_why(played, token).await.ok()
    }

    /// Like [`Presence::flush_wear`], saying whether it is worth trying again.
    pub(super) async fn flush_wear_or_why(&self, played: &Played, token: SessionToken) -> Result<Hold, Blocked> {
        let (hold, unsaved) = hold_for_flush(played).ok_or(Blocked::ForNow)?;
        if !unsaved {
            return Ok(hold);
        }
        let wait = self.0.limits.database_timeout;
        let mut checkpoint = tokio::time::timeout(wait, played.progress.checkpoint.lock())
            .await
            .map_err(|_| Blocked::ForNow)?;
        let settled = self.flush_wear_locked(played, token, &mut checkpoint).await;
        if matches!(settled, Ok(settled) if settled.refusal().is_some()) {
            return Err(Blocked::SelectionLost);
        }
        saved(played, settled).then_some(hold).ok_or(Blocked::ForNow)
    }

    /// Like [`Presence::flush_wear`] where a caller may already hold the checkpoint: never waits for it.
    pub(super) async fn flush_wear_if_free(&self, played: &Played, token: SessionToken) -> Option<Hold> {
        let (hold, unsaved) = hold_for_flush(played)?;
        if !unsaved {
            return Some(hold);
        }
        let mut checkpoint = played.progress.checkpoint.try_lock().ok()?;
        let settled = self.flush_wear_locked(played, token, &mut checkpoint).await;
        saved(played, settled).then_some(hold)
    }

    /// Resolves whatever is in doubt and then writes the pending wear. Errors are safe to retry.
    pub(super) async fn flush_wear_locked(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Settled, StorageError> {
        // A position write of unknown outcome decides which revision is current.
        if self.settle_position(played, token, checkpoint).await?.is_some() {
            return Ok(Settled::Stale);
        }
        let earlier = self.settle_gear(played, token, checkpoint).await?;
        if earlier.refusal().is_some() {
            return Ok(earlier);
        }
        let items = wear_writes(played)?;
        if items.is_empty() {
            return Ok(Settled::Clean);
        }
        let id = database_deadline(
            self.0.limits.database_timeout,
            "wear save id",
            self.0.database.new_operation_id(),
        )
        .await?;
        let save = WearSave {
            id,
            character: played.character.id,
            expected: checkpoint.version,
            items,
        };
        checkpoint.gear = Some(GearAttempt::Wear(save.clone()));
        self.write_wear(played, token, &save, checkpoint).await
    }

    /// The revision the pending gear write left, if its receipt says it committed; writes nothing.
    pub(super) async fn committed_gear_revision(
        &self,
        checkpoint: &Checkpoint,
    ) -> Result<Option<SaveVersion>, StorageError> {
        let limit = self.0.limits.database_timeout;
        match &checkpoint.gear {
            None => Ok(None),
            Some(GearAttempt::Wear(save)) => {
                let recovery = database_deadline(limit, "recover_wear", self.0.database.recover_wear(save)).await?;
                Ok(match recovery {
                    WearRecovery::Committed(version) => Some(version),
                    WearRecovery::NotCommitted | WearRecovery::IdConflict => None,
                })
            }
            Some(GearAttempt::Repair(pending)) => {
                let query = self.0.database.reconcile_repair(&pending.command);
                Ok(match database_deadline(limit, "reconcile_repair", query).await? {
                    RepairReconciliation::Resolved {
                        outcome: storage::InventoryOutcome::Applied { .. },
                        ..
                    } => pending.charged.next(),
                    RepairReconciliation::Resolved { .. }
                    | RepairReconciliation::NotCommitted
                    | RepairReconciliation::IdConflict
                    | RepairReconciliation::CharacterGone => None,
                })
            }
        }
    }

    pub(super) async fn settle_gear(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Settled, StorageError> {
        match checkpoint.gear.clone() {
            None => Ok(Settled::Clean),
            Some(GearAttempt::Repair(pending)) => self.settle_repair(played, &pending, checkpoint).await,
            Some(GearAttempt::Wear(save)) => {
                let recovery = database_deadline(
                    self.0.limits.database_timeout,
                    "recover_wear",
                    self.0.database.recover_wear(&save),
                )
                .await?;
                match recovery {
                    WearRecovery::Committed(version) => Ok(finish_wear(played, &save, version, checkpoint)),
                    WearRecovery::NotCommitted => self.write_wear(played, token, &save, checkpoint).await,
                    WearRecovery::IdConflict => Ok(give_up(played, checkpoint)),
                }
            }
        }
    }

    async fn write_wear(
        &self,
        played: &Played,
        token: SessionToken,
        save: &WearSave,
        checkpoint: &mut Checkpoint,
    ) -> Result<Settled, StorageError> {
        let result = database_deadline(
            self.0.limits.database_timeout,
            "save_wear",
            self.0.database.save_wear(self.0.run, token, save),
        )
        .await?;
        Ok(match result {
            WearResult::Saved(version) => finish_wear(played, save, version, checkpoint),
            WearResult::Stale | WearResult::IdConflict => give_up(played, checkpoint),
            WearResult::NotPlaying => Settled::Unowned,
            WearResult::ItemsChanged => return Err(self.reconcile_wear(played, save, checkpoint).await),
        })
    }

    // The save wrote nothing: the next one starts from what the rows hold. Always answers why to retry.
    async fn reconcile_wear(&self, played: &Played, save: &WearSave, checkpoint: &mut Checkpoint) -> StorageError {
        let Some(stored) = self.stored_inventory(played).await else {
            return StorageError::Unavailable("save_wear: cannot reread changed items".into());
        };
        if let Err(error) = adopt_rows(played, save, &stored) {
            return error;
        }
        checkpoint.gear = None;
        StorageError::Unavailable("save_wear: items changed, saving again".into())
    }

    async fn settle_repair(
        &self,
        played: &Played,
        pending: &PendingRepair,
        checkpoint: &mut Checkpoint,
    ) -> Result<Settled, StorageError> {
        let found = database_deadline(
            self.0.limits.database_timeout,
            "reconcile_repair",
            self.0.database.reconcile_repair(&pending.command),
        )
        .await?;
        let settled = match found {
            RepairReconciliation::NotCommitted => Settled::Clean,
            RepairReconciliation::IdConflict | RepairReconciliation::CharacterGone => Settled::Stale,
            RepairReconciliation::Resolved {
                outcome: storage::InventoryOutcome::Rejected(_),
                version,
                ..
            } if version == pending.charged => Settled::Clean,
            RepairReconciliation::Resolved {
                outcome: storage::InventoryOutcome::Applied { .. },
                inventory,
                version,
            } if is_own_revision(pending.charged.next(), version) => {
                if self.install_repair(played, inventory).is_none() {
                    return Ok(give_up(played, checkpoint));
                }
                checkpoint.version = version;
                Settled::Repaired
            }
            RepairReconciliation::Resolved { .. } => Settled::Stale,
        };
        if settled == Settled::Stale {
            return Ok(give_up(played, checkpoint));
        }
        checkpoint.gear = None;
        if let Ok(mut state) = played.inventory.state.lock() {
            state.repair_unsettled = false;
        }
        Ok(settled)
    }

    // Rows and Zen are installed together with the revision that the caller then adopts.
    fn install_repair(&self, played: &Played, stored: storage::StoredInventory) -> Option<()> {
        let mut state = played.inventory.state.lock().ok()?;
        let mut latest = CharacterInventory::load(state.catalog.clone(), stored).ok()?;
        latest.adopt_wear(&state);
        latest.restored_equipment(&played.character).ok()?;
        self.refresh_equipment(played, &state, &latest)?;
        *state = latest;
        Some(())
    }
}

// Says whether something has to be written; nothing can be once the session is stale.
fn hold_for_flush(played: &Played) -> Option<(Hold, bool)> {
    let state = played.inventory.state.lock().ok()?;
    let hold = state.wear.hold();
    let unsaved = !state.wear.pending().is_empty() || state.repair_unsettled;
    (!unsaved || !played.progress.stale.is_completed()).then_some((hold, unsaved))
}

fn saved(played: &Played, settled: Result<Settled, StorageError>) -> bool {
    settled
        .inspect_err(|error| warn!(character = ?played.character.id, %error, "cannot save equipment wear"))
        .is_ok_and(|settled| settled.refusal().is_none())
}

fn adopt_rows(played: &Played, save: &WearSave, stored: &StoredInventory) -> Result<(), StorageError> {
    let mut guard = played
        .inventory
        .state
        .lock()
        .map_err(|_| StorageError::Failed("save_wear: inventory lock poisoned".to_owned()))?;
    let state = &mut *guard;
    for write in &save.items {
        let row = stored.items.iter().find(|row| row.id == write.item);
        let row = row.and_then(|row| u8::try_from(row.durability).ok());
        let held = state.slots.values_mut().find(|item| item.id == write.item);
        let live = held.map(|item| &mut item.instance.durability);
        state.wear.adopt_row(write.item, row, live);
    }
    Ok(())
}

fn give_up(played: &Played, checkpoint: &mut Checkpoint) -> Settled {
    checkpoint.gear = None;
    played.stale_position();
    Settled::Stale
}

fn confirm(played: &Played, save: &WearSave) {
    if let Ok(mut state) = played.inventory.state.lock() {
        for write in &save.items {
            if let Ok(worn) = u8::try_from(write.worn) {
                state.wear.confirm(write.item, worn);
            }
        }
    }
}

fn finish_wear(played: &Played, save: &WearSave, version: SaveVersion, checkpoint: &mut Checkpoint) -> Settled {
    confirm(played, save);
    checkpoint.version = version;
    checkpoint.gear = None;
    Settled::Clean
}

fn wear_writes(played: &Played) -> Result<Vec<DurabilityWrite>, StorageError> {
    let state = played
        .inventory
        .state
        .lock()
        .map_err(|_| StorageError::Failed("save_wear: inventory lock poisoned".to_owned()))?;
    let held = |id| state.slots.values().any(|item| item.id == id);
    Ok(state
        .wear
        .pending()
        .into_iter()
        .filter(|&(item, _)| held(item))
        .map(|(item, wear)| DurabilityWrite {
            item,
            stored: u16::from(wear.stored),
            worn: u16::from(wear.worn),
        })
        .collect())
}

impl PresenceSession {
    /// For operations that run outside this session's lock on the played character.
    pub(crate) async fn hold_wear(&self) -> Option<Hold> {
        let wait = self.presence.0.limits.database_timeout;
        let session = tokio::time::timeout(wait, self.link.playing.lock()).await.ok()?;
        let Some(Playing::Active(played)) = session.as_ref() else {
            return None;
        };
        self.presence.flush_wear(played, self.token).await
    }

    pub(crate) async fn repair_request(&self, request: RepairRequest, index: u16, open: bool) -> Flow {
        if !open {
            return answer(0);
        }
        let wait = self.presence.0.limits.database_timeout;
        let Ok(session) = tokio::time::timeout(wait, self.link.playing.clone().lock_owned()).await else {
            return answer(0);
        };
        let presence = self.presence.clone();
        let token = self.token;
        let link = self.link.clone();
        let (reply, received) = tokio::sync::oneshot::channel();
        let outbox = self.link.outbox.clone();
        // A paid repair is followed to its end even if the connection goes away.
        let task = self.presence.0.jobs.spawn(async move {
            let flow = match session.as_ref() {
                Some(Playing::Active(played)) => {
                    let repair = RepairSession {
                        played,
                        token,
                        link: &link,
                    };
                    presence.transact_repair(repair, request, index).await
                }
                _ => Flow::Close(CloseReason::Refused),
            };
            if reply.send(flow).is_err() {
                outbox.close();
            }
        });
        if task.is_none() {
            return answer(0);
        }
        received.await.unwrap_or(Flow::Close(CloseReason::Refused))
    }
}

impl Presence {
    async fn transact_repair(&self, session: RepairSession<'_>, request: RepairRequest, index: u16) -> Flow {
        let played = session.played;
        let Some(rules) = played.inventory.rules.clone() else {
            return answer(0);
        };
        if played.is_dead() {
            return answer(0);
        }
        let lease = if request.from_inventory == 0 {
            let wait = self.0.limits.database_timeout;
            let reserve = self.0.world.reserve_shop(played.player, index, None);
            tokio::time::timeout(wait, reserve).await.ok().flatten()
        } else {
            None
        };
        let npc = lease.as_ref().map(|lease| lease.npc_class);
        let Some(place) = repair_place(request.from_inventory, npc, &rules.repairers) else {
            return answer(0);
        };
        let Some(_hold) = self.flush_wear(played, session.token).await else {
            return answer(0);
        };
        let customer = RepairCustomer {
            zen: 0,
            level: played.inventory.live.level(),
            place,
        };
        let order = RepairOrder {
            rules: &rules.repair,
            customer,
            slot: request.slot,
        };
        self.price_repair(session, order, lease.as_ref()).await
    }

    // Guards are taken as checkpoint, then economy, and kept until the receipt is read.
    async fn price_repair(
        &self,
        session: RepairSession<'_>,
        order: RepairOrder<'_>,
        lease: Option<&ShopLease>,
    ) -> Flow {
        let played = session.played;
        let wait = self.0.limits.database_timeout;
        let Ok(mut checkpoint) = tokio::time::timeout(wait, played.progress.checkpoint.lock()).await else {
            return answer(0);
        };
        if !matches!(
            self.flush_wear_locked(played, session.token, &mut checkpoint).await,
            Ok(Settled::Clean)
        ) {
            return answer(0);
        }
        // A death charge in progress holds this, and a later one is priced after the repair.
        let Some(_economy) = played.inventory.try_hold() else {
            return answer(0);
        };
        if played.is_dead() {
            return answer(0);
        }
        match quote(played, order.rules, order.customer, order.slot) {
            Ok(quote) => self.pay_repair(session, &mut checkpoint, quote, lease).await,
            Err(flow) => flow,
        }
    }

    async fn pay_repair(
        &self,
        session: RepairSession<'_>,
        checkpoint: &mut Checkpoint,
        quote: Quote,
        lease: Option<&ShopLease>,
    ) -> Flow {
        let played = session.played;
        let Some(command) = self.repair_command(played, &quote, checkpoint.version).await else {
            return answer(0);
        };
        if let Ok(mut state) = played.inventory.state.lock() {
            state.repair_unsettled = true;
        } else {
            return Flow::Close(CloseReason::Refused);
        }
        let pending = PendingRepair {
            command: command.clone(),
            charged: checkpoint.version,
        };
        checkpoint.gear = Some(GearAttempt::Repair(Box::new(pending.clone())));
        self.commit_repair(&session, &command, lease).await;
        match self.wait_repair(played, &pending, checkpoint).await {
            Some(Settled::Repaired) => {
                repair_packets(&quote.plan).map_or(Flow::Close(CloseReason::CannotSend), Flow::Reply)
            }
            Some(Settled::Clean) => answer(0),
            Some(Settled::Stale | Settled::Unowned) | None => Flow::Close(CloseReason::Refused),
        }
    }

    async fn repair_command(&self, played: &Played, quote: &Quote, version: SaveVersion) -> Option<RepairCommand> {
        let id = database_deadline(
            self.0.limits.database_timeout,
            "repair operation id",
            self.0.database.new_operation_id(),
        )
        .await
        .ok()?;
        let owner = RepairOwner {
            character: played.character.id,
            account: played.account,
            version,
        };
        RepairCommand::new(id, owner, quote.zen, quote.items.clone())
            .inspect_err(|error| warn!(character = ?played.character.id, %error, "refusing a repair"))
            .ok()
    }

    async fn commit_repair(&self, session: &RepairSession<'_>, command: &RepairCommand, lease: Option<&ShopLease>) {
        let played = session.played;
        let participant = InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token: session.token,
        };
        let authorized = || {
            self.economy_open()
                && lease.is_none_or(|lease| lease.valid.load(Ordering::Acquire))
                && !session.link.gone.is_cancelled()
                && !session.link.outbox.is_closed()
                && !played.progress.stale.is_completed()
                && !played.is_dead()
        };
        let result = database_deadline(
            self.0.limits.database_timeout,
            "repair_item",
            self.0.database.repair_item(command, participant, authorized),
        )
        .await;
        if let Err(error) = result {
            warn!(%error, "resolving uncertain repair");
        }
    }

    // Gives up only on shutdown; the attempt stays in the checkpoint for the final save.
    async fn wait_repair(
        &self,
        played: &Played,
        pending: &PendingRepair,
        checkpoint: &mut Checkpoint,
    ) -> Option<Settled> {
        loop {
            match self.settle_repair(played, pending, checkpoint).await {
                Ok(settled) => return Some(settled),
                Err(error) => warn!(%error, "repair receipt remains uncertain"),
            }
            if !self.pause_before_retry().await {
                return None;
            }
        }
    }

    async fn pause_before_retry(&self) -> bool {
        tokio::select! {
            () = self.0.jobs.shutdown.cancelled() => false,
            () = tokio::time::sleep(self.0.limits.retry_interval) => true,
        }
    }
}

fn quote(played: &Played, rules: &RepairRules, customer: RepairCustomer, slot: u8) -> Result<Quote, Flow> {
    let state = played.inventory.state.lock().map_err(|_| answer(0))?;
    if played.inventory.trade.is_reserved() || state.pending.is_some() || state.economic_operation_is_pending() {
        return Err(answer(0));
    }
    let offers: Vec<_> = state
        .slots
        .iter()
        .filter_map(|(&slot, item)| {
            let definition = state.catalog.validate_instance(&item.instance).ok()?;
            let attributes = definition.attributes(&item.instance, state.catalog.durability_rules());
            repair_offer(slot, definition, &item.instance, attributes.ok()?.max_durability)
        })
        .collect();
    let customer = RepairCustomer {
        zen: u32::try_from(state.zen).unwrap_or(u32::MAX),
        ..customer
    };
    let plan = match plan_repairs(rules, customer, slot, &offers) {
        Ok(RepairResponse::Plan(plan)) => plan,
        Ok(RepairResponse::Silent) => return Err(Flow::Reply(Vec::new())),
        Err(_) => return Err(answer(0)),
    };
    let items: Vec<_> = charges(&plan)
        .into_iter()
        .filter_map(|charge| repaired_item(&state, charge))
        .collect();
    if items.is_empty() {
        return Err(repair_packets(&plan).map_or(Flow::Close(CloseReason::CannotSend), Flow::Reply));
    }
    Ok(Quote {
        plan,
        items,
        zen: state.zen,
    })
}

// The hold saved every pending unit, so the live durability is what the row holds.
fn repaired_item(state: &CharacterInventory, charge: crate::wear::Charge) -> Option<RepairedItem> {
    let item = state.slots.get(&charge.slot)?;
    let slot = match charge.slot.checked_sub(12) {
        Some(cell) => ItemSlot::Inventory(cell),
        None => ItemSlot::Equipment(charge.slot),
    };
    let options = item.instance.options.iter().map(|(key, rank)| StoredItemOption {
        definition: key.key().into(),
        rank: *rank,
    });
    Some(RepairedItem {
        id: item.id,
        slot,
        level: item.instance.level,
        options: options.collect(),
        stored: u16::from(item.instance.durability),
        repaired: charge.durability,
        cost: charge.cost,
    })
}

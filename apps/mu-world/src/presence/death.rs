//! Charges the carried Zen of each death once, whatever happens between sending and hearing back.

use std::collections::VecDeque;
use std::sync::{Arc, Weak};
use std::time::Duration;

use game::{MAX_CARRIED_ZEN, PenaltyReply, PenaltySettlement, PlayerId, Reputation};
use storage::{
    DeathPenalty, DeathSave, DeathVaultLosses, InventoryOutcome, InventoryParticipant, InventoryRecovery,
    InventoryRejection, InventoryResult, ItemId, OperationId, SaveResult, SessionToken, StorageError, VaultPosition,
    ZenLoss,
};
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::ground::DeathDrop;
use super::saves::{Checkpoint, current_player};
use super::{Account, Played, Presence, ToWorld, database_deadline};
use crate::character_inventory::{CharacterInventory, GroundRequestKind, awaits, claim};
use crate::death::{DeathCause, DeathFacts, DeathHandle};
use crate::death_zen::{DeathAccount, DeathCharge, DeathZen, ReadVaults};

#[cfg(test)]
mod tests;

/// The charging state of one character, shared by its background task and its exit.
pub(crate) struct DeathSession {
    pub(crate) handle: DeathHandle,
    pub(crate) zen_rule: Arc<DeathZen>,
    /// The character is playing again, under a session that can write.
    returned: tokio::sync::Notify,
    ledger: tokio::sync::Mutex<VecDeque<Charge>>,
}

impl DeathSession {
    pub(crate) fn new(handle: DeathHandle, zen_rule: Arc<DeathZen>) -> Self {
        Self {
            handle: handle.held_until_charged(),
            zen_rule,
            returned: tokio::sync::Notify::new(),
            ledger: tokio::sync::Mutex::default(),
        }
    }

    /// A pending charge is tried at once: its retry window may close before the next interval.
    pub(super) fn character_returned(&self) {
        self.returned.notify_one();
    }
}

/// A death keeps its chosen losses across changes of session token during the same stay in the world.
struct Charge<Command = DeathPenalty> {
    facts: DeathFacts,
    price: Option<DeathCharge>,
    /// The vaults the losses were decided over, used by the first command only.
    priced_over: Option<Vaults>,
    settlement: PenaltySettlement<Command>,
    /// The command whose outcome is not final; it is resent as it is.
    command: Option<Command>,
    /// Starts the retry window, which no later command restarts.
    first_sent: Option<Instant>,
    /// Nothing else will be sent for this death.
    closed: bool,
    /// The command whose answer the local inventory has yet to absorb.
    reload: Option<OperationId>,
    item: ItemStage,
}

/// The dropped item of one death is rolled once and handed to the floor once.
enum ItemStage {
    Choosing,
    Chosen(OwedItem),
    /// A transfer was sent and its receipt is still being read.
    InDoubt(OwedItem, oneshot::Receiver<DeathDrop>),
    Done,
}

impl ItemStage {
    fn chosen(item: Option<ItemId>) -> Self {
        item.map_or(Self::Done, |id| Self::Chosen(OwedItem { id, started: None }))
    }
}

/// Named by its identity, so that a retry can never leave a different item.
#[derive(Clone, Copy)]
struct OwedItem {
    id: ItemId,
    started: Option<Instant>,
}

impl<Command: Clone + PartialEq> Charge<Command> {
    fn new(facts: DeathFacts, needs_item_choice: bool) -> Self {
        Self {
            facts,
            price: None,
            priced_over: None,
            settlement: PenaltySettlement::default(),
            command: None,
            first_sent: None,
            closed: matches!(facts.cause, DeathCause::Player(_) | DeathCause::Retaliation(_)),
            reload: None,
            item: if needs_item_choice {
                ItemStage::Choosing
            } else {
                ItemStage::chosen(facts.item)
            },
        }
    }

    fn expired(&self, window: Duration) -> bool {
        self.first_sent.is_some_and(|sent| sent.elapsed() >= window)
    }

    fn needs_replan(&self) -> bool {
        self.first_sent.is_some() && self.command.is_none() && self.reload.is_none() && !self.closed
    }
}

/// The selection and balances of the vaults asked for.
#[derive(Clone)]
struct Vaults {
    selected: u16,
    /// Position and balance.
    balances: Vec<(u16, u64)>,
}

enum VaultRead {
    Read(Vaults),
    Failed,
    SessionGone,
}

/// The vault side of one command.
struct PlannedVaults {
    selected: u16,
    /// Position, balance expected and balance left.
    losses: Vec<(u16, u64, u64)>,
}

/// Whether the character stays in the world after this attempt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Charging {
    WhilePlaying,
    Leaving,
}

/// Closed admissions stop charges while playing, never the one an exit still owes.
fn may_charge(charging: Charging, economy_open: bool) -> bool {
    charging == Charging::Leaving || economy_open
}

/// Why owed deaths are closed without writing anything.
#[derive(Debug, Clone, Copy)]
pub(super) enum Untrusted {
    /// The session was invalidated, so the balances held here cannot be trusted.
    StaleSession,
    /// The simulation gave no final state, so the death itself may not be saved.
    NoFinalState,
    /// The exit waited as long as it may for the charge.
    GaveUp,
}

/// Whether an exit still owes something for a death.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Settlement {
    Done,
    Owing,
    /// A charge was given up unpaid: what the death took must not be stored either.
    Unpaid,
}

/// How far the Zen of a forfeited death got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ZenState {
    /// Nothing is left to send; only the item was still owed.
    Closed,
    Unsent,
    /// Sent with an unknown outcome; `applied` is absent when the receipt could not be read.
    Sent {
        applied: Option<bool>,
    },
}

#[derive(Debug, PartialEq, Eq)]
struct Forfeited {
    serial: u64,
    zen: ZenState,
}

/// What a charge needs from the character it takes from.
trait Wallet {
    /// One write that takes the Zen of one death.
    type Command: Clone + PartialEq;
    /// Keeps other writers of this inventory out for as long as it lives.
    type Hold;

    /// Waits for whoever is writing the inventory.
    async fn hold(&self) -> Self::Hold;
    /// Whether the stay ended for whoever is charging, which leaves the death to the exit.
    fn withdrawn(&self) -> bool;
    /// How long a dropped item that fails to reach the floor is retried.
    fn retry_window(&self) -> Duration;
    /// How long after its first send a charge may still be sent, whatever happened to the connection.
    fn resend_window(&self) -> Duration;
    /// Resolves what an earlier writer left unanswered; `own` is the command of this death, which stays.
    async fn settle_earlier_write(&self, own: Option<OperationId>);
    /// The rank of the character.
    fn reputation(&self) -> Reputation;
    /// The carried balance, or `None` while another operation holds the inventory.
    fn balance(&self) -> Option<u64>;
    async fn read_vaults(&self, positions: Vec<u16>) -> VaultRead;
    async fn new_id(&self) -> Option<OperationId>;
    /// The command for the balance expected and left, and for the vaults if any were consulted.
    fn plan(
        &self,
        id: OperationId,
        carried: (u64, u64),
        vaults: Option<PlannedVaults>,
        save: Option<DeathSave>,
    ) -> Option<Self::Command>;
    fn id(command: &Self::Command) -> OperationId;
    /// Holds the inventory for `command`; `false` while something else holds it.
    fn reserve(&self, command: &Self::Command) -> bool;
    async fn send(&mut self, command: &Self::Command) -> PenaltyReply;
    /// Whether the command is on record as applied; `None` when that cannot be asked.
    async fn recover(&self, command: &Self::Command) -> Option<bool>;
    /// Releases the hold of `id` and updates the balance, showing it only once the charge is settled.
    async fn reload(&self, id: OperationId, settled: bool) -> bool;
    /// The roll from the live inventory once the writers of the lethal turn have finished.
    async fn choose_item(&self, serial: u64) -> Option<Option<ItemId>>;
    /// Leaves the item on the floor where the character died.
    async fn drop_item(&self, item: ItemId, facts: DeathFacts, remaining: Duration) -> DeathDrop;
}

/// What a death still owes after one attempt.
enum Owed {
    Zen,
    Item,
    Nothing,
}

/// Makes one attempt at the Zen and then, on the death's turn, at the item.
async fn attempt<W: Wallet>(
    session: &DeathSession,
    charge: &mut Charge<W::Command>,
    wallet: &mut W,
    item_turn: bool,
) -> Owed {
    if wallet.withdrawn() {
        return Owed::Zen;
    }
    if matches!(charge.item, ItemStage::Choosing)
        && let Some(item) = wallet.choose_item(charge.facts.serial).await
    {
        charge.facts.item = item;
        charge.item = ItemStage::chosen(item);
    }
    let _hold = wallet.hold().await;
    if wallet.withdrawn() {
        return Owed::Zen;
    }
    let own = charge.command.as_ref().map(W::id).or(charge.reload);
    wallet.settle_earlier_write(own).await;
    if charge.facts.cause == DeathCause::Monster && !charge_zen(session, charge, wallet).await {
        return Owed::Zen;
    }
    // The serial only releases a respawn if this death owed Zen.
    session.handle.inbox.zen_settled(charge.facts.serial);
    if item_turn && leave_item(charge, wallet).await {
        session.handle.inbox.item_settled(charge.facts.serial);
        return Owed::Nothing;
    }
    Owed::Item
}

/// `true` once nothing more will be tried for the item. It stays in the inventory unless it was left.
async fn leave_item<W: Wallet>(charge: &mut Charge<W::Command>, wallet: &W) -> bool {
    let (owed, outcome) = match &mut charge.item {
        ItemStage::Chosen(owed) => {
            let started = *owed.started.get_or_insert_with(Instant::now);
            let remaining = wallet.retry_window().saturating_sub(started.elapsed());
            let outcome = if remaining.is_zero() {
                DeathDrop::Abandoned("the retry deadline expired before another attempt")
            } else {
                wallet.drop_item(owed.id, charge.facts, remaining).await
            };
            (*owed, outcome)
        }
        ItemStage::InDoubt(owed, answer) => match answer.try_recv() {
            Ok(outcome) => (*owed, outcome),
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Closed) => (*owed, DeathDrop::Unconfirmed("its transfer was never confirmed")),
        },
        ItemStage::Choosing => return false,
        ItemStage::Done => return true,
    };
    charge.item = next_stage(owed, outcome, charge.facts.serial);
    matches!(charge.item, ItemStage::Done)
}

fn next_stage(owed: OwedItem, outcome: DeathDrop, serial: u64) -> ItemStage {
    match outcome {
        DeathDrop::Left => ItemStage::Done,
        DeathDrop::Busy => ItemStage::Chosen(owed),
        DeathDrop::InDoubt(answer) => ItemStage::InDoubt(owed, answer),
        DeathDrop::Retry(reason) => {
            report_drop(serial, owed.id, reason, true);
            ItemStage::Chosen(owed)
        }
        DeathDrop::Abandoned(reason) | DeathDrop::Unconfirmed(reason) => {
            report_drop(serial, owed.id, reason, false);
            ItemStage::Done
        }
    }
}

fn report_drop(serial: u64, item: ItemId, reason: &str, retrying: bool) {
    warn!(
        serial,
        ?item,
        reason,
        retrying,
        "the item of a death was not left on the floor"
    );
}

/// Makes one attempt and reports whether nothing is left to do about the Zen of this death.
async fn charge_zen<W: Wallet>(session: &DeathSession, charge: &mut Charge<W::Command>, wallet: &mut W) -> bool {
    if !absorb(charge, wallet).await {
        return false;
    }
    if charge.closed {
        return true;
    }
    if charge.expired(wallet.resend_window()) {
        abandon(session, charge, wallet).await;
    } else if price(session, charge, wallet).await {
        send_once(session, charge, wallet).await;
    }
    absorb(charge, wallet).await && charge.closed
}

async fn absorb<W: Wallet>(charge: &mut Charge<W::Command>, wallet: &W) -> bool {
    if let Some(id) = charge.reload
        && wallet.reload(id, charge.closed).await
    {
        charge.reload = None;
    }
    charge.reload.is_none()
}

/// Gives up on a death without sending anything else for it.
async fn abandon<W: Wallet>(session: &DeathSession, charge: &mut Charge<W::Command>, wallet: &W) {
    let charged = match &charge.command {
        Some(command) => wallet.recover(command).await,
        None => Some(false),
    };
    // Closed only after the receipt is read, so a cancelled read is asked again.
    if charged != Some(true) {
        session.handle.inbox.abandon_zen();
    }
    charge.reload = charge.command.as_ref().map(W::id);
    charge.closed = true;
    // `applied` is absent when the receipt could not be asked for.
    warn!(serial = charge.facts.serial, applied = ?charged, "giving up on a death charge: nothing else will be sent");
}

/// Decides the losses once. `false` while the account cannot be priced yet.
async fn price<W: Wallet>(session: &DeathSession, charge: &mut Charge<W::Command>, wallet: &W) -> bool {
    if charge.price.is_some() {
        return true;
    }
    let Some(carried) = wallet.balance() else {
        return false;
    };
    let level = charge.facts.level;
    let reputation = wallet.reputation();
    let rules = &session.handle.rules;
    let positions = session.zen_rule.vaults_to_read(rules.penalty(reputation), level);
    let vaults = match positions {
        None => None,
        Some(positions) => match wallet.read_vaults(positions.collect()).await {
            VaultRead::Read(vaults) => Some(vaults),
            VaultRead::Failed => None,
            VaultRead::SessionGone => return false,
        },
    };
    let account = DeathAccount {
        level,
        reputation,
        map: charge.facts.map,
        carried,
        vaults: vaults.as_ref().map(|read| ReadVaults {
            selected: read.selected,
            balances: &read.balances,
        }),
    };
    // An unread main vault asks the rule nothing and takes nothing; the next attempt reads it again.
    let Ok(price) = session.zen_rule.charge(rules, account).await else {
        return false;
    };
    charge.closed = price.carried == 0 && price.vaults.iter().all(|&(_, loss)| loss == 0);
    charge.price = Some(price);
    charge.priced_over = vaults;
    true
}

/// Sends the command of unknown outcome as it was, or else a new one over the balances of now.
async fn send_once<W: Wallet>(session: &DeathSession, charge: &mut Charge<W::Command>, wallet: &mut W) {
    if charge.closed {
        return;
    }
    let command = match charge.command.clone() {
        Some(command) => {
            // A send that was cancelled never reported: its outcome is unknown, not still on its way.
            charge.settlement.resolve(&command, PenaltyReply::Unknown);
            command
        }
        None => match plan(charge, wallet).await {
            Some(command) => command,
            None => return,
        },
    };
    // Planning waits for the database, so the window is checked again right before sending.
    if charge.expired(wallet.resend_window()) || !wallet.reserve(&command) {
        return;
    }
    let Some(command) = charge.settlement.next_command(false, || command) else {
        return;
    };
    charge.command = Some(command.clone());
    charge.first_sent.get_or_insert_with(Instant::now);
    let reply = wallet.send(&command).await;
    if reply == PenaltyReply::Refused {
        session.handle.inbox.abandon_zen();
    }
    charge.settlement.resolve(&command, reply);
    if reply == PenaltyReply::Unknown {
        return;
    }
    charge.command = None;
    charge.reload = Some(W::id(&command));
    charge.closed = charge.settlement.is_settled();
}

/// Applies the decided losses to the balances of now, never taking more than there is.
async fn plan<W: Wallet>(charge: &mut Charge<W::Command>, wallet: &W) -> Option<W::Command> {
    let taken = &charge.price.as_ref()?.vaults;
    let vaults = if taken.is_empty() {
        None
    } else {
        let read = priced_or_read(&mut charge.priced_over, taken, wallet).await?;
        Some(planned_vaults(taken, &read)?)
    };
    let carried_loss = charge.price.as_ref()?.carried;
    let id = wallet.new_id().await?;
    // Read last: other operations may have run while the database answered.
    let carried = wallet.balance()?;
    wallet.plan(
        id,
        (carried, carried.saturating_sub(carried_loss)),
        vaults,
        charge.facts.save,
    )
}

/// The balances the losses were decided over, or, once a command used them, those of now.
async fn priced_or_read<W: Wallet>(
    priced_over: &mut Option<Vaults>,
    taken: &[(u16, u64)],
    wallet: &W,
) -> Option<Vaults> {
    if let Some(read) = priced_over.take() {
        return Some(read);
    }
    match wallet
        .read_vaults(taken.iter().map(|&(position, _)| position).collect())
        .await
    {
        VaultRead::Read(read) => Some(read),
        VaultRead::Failed | VaultRead::SessionGone => None,
    }
}

fn planned_vaults(taken: &[(u16, u64)], read: &Vaults) -> Option<PlannedVaults> {
    // The vaults are read in the order asked for, which is by position.
    let losses = taken.iter().map(|&(position, loss)| {
        let found = read.balances.binary_search_by_key(&position, |&(held, _)| held);
        let (_, balance) = *read.balances.get(found.ok()?)?;
        Some((position, balance, balance.saturating_sub(loss)))
    });
    Some(PlannedVaults {
        selected: read.selected,
        losses: losses.collect::<Option<_>>()?,
    })
}

fn take_deaths<Command: Clone + PartialEq>(session: &DeathSession, ledger: &mut VecDeque<Charge<Command>>) {
    while let Some(facts) = session.handle.inbox.pop() {
        let deferred = session.handle.inbox.item_choice_is_pending(facts.serial);
        if facts.cause == DeathCause::Monster || deferred || facts.item.is_some() {
            ledger.push_back(Charge::new(facts, deferred));
        }
    }
}

/// Closes every owed death, only reading receipts, and returns them for the log.
async fn forfeit<W: Wallet>(
    session: &DeathSession,
    ledger: &mut VecDeque<Charge<W::Command>>,
    wallet: &W,
) -> Vec<Forfeited> {
    take_deaths(session, ledger);
    let mut owed = Vec::new();
    while let Some(charge) = ledger.front_mut() {
        let zen = match &charge.command {
            _ if charge.closed => ZenState::Closed,
            Some(command) => ZenState::Sent {
                applied: wallet.recover(command).await,
            },
            None => ZenState::Unsent,
        };
        let death = Forfeited {
            serial: charge.facts.serial,
            zen,
        };
        // Marked before the entry goes, so no later exit reads an emptied ledger as paid.
        if zen_unpaid(std::slice::from_ref(&death)) {
            session.handle.inbox.abandon_zen();
        }
        owed.push(death);
        session.handle.inbox.item_settled(charge.facts.serial);
        ledger.pop_front();
    }
    owed
}

/// Whether some forfeited Zen is not on record as charged.
fn zen_unpaid(owed: &[Forfeited]) -> bool {
    owed.iter()
        .any(|death| !matches!(death.zen, ZenState::Closed | ZenState::Sent { applied: Some(true) }))
}

/// Whether the exit must leave the stored character as it was before the death.
fn left_unpaid(session: &DeathSession, owed: &[Forfeited]) -> bool {
    session.handle.inbox.zen_abandoned() || zen_unpaid(owed)
}

/// Takes new deaths and tries each pending charge once. `true` when none is left.
async fn round<W: Wallet>(session: &DeathSession, ledger: &mut VecDeque<Charge<W::Command>>, wallet: &mut W) -> bool {
    take_deaths(session, ledger);
    // Items are left in the order of the deaths, but one that has to wait never delays later Zen.
    let mut waiting = 0;
    while let Some(charge) = ledger.get_mut(waiting) {
        match attempt(session, charge, wallet, waiting == 0).await {
            Owed::Zen => return false,
            Owed::Item => waiting += 1,
            Owed::Nothing => {
                ledger.remove(waiting);
            }
        }
    }
    ledger.is_empty()
}

async fn charge_while_playing<W: Wallet>(
    session: &DeathSession,
    ledger: &mut VecDeque<Charge<W::Command>>,
    wallet: &mut W,
) -> bool {
    let settled = round(session, ledger, wallet).await;
    if ledger.iter().any(Charge::needs_replan) {
        // A confirmed rejection lets a newer checkpoint be used without another delay.
        return round(session, ledger, wallet).await;
    }
    settled
}

/// Tries until the Zen is settled or `patience` has passed. Pending items do not hold an exit.
async fn settle_within<W: Wallet>(
    session: &DeathSession,
    ledger: &mut VecDeque<Charge<W::Command>>,
    wallet: &mut W,
    (patience, pause): (Duration, Duration),
) -> bool {
    let started = Instant::now();
    loop {
        if round(session, ledger, wallet).await || !session.handle.inbox.owes_zen() {
            return true;
        }
        let remaining = patience.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return false;
        }
        tokio::time::sleep(pause.min(remaining)).await;
    }
}

/// A retained character can return during the grace period, never past the shortest receipt.
fn retry_window_of(reconnect_grace: Duration, receipt_floor: Duration, database_timeout: Duration) -> Duration {
    reconnect_grace.min(receipt_floor.saturating_sub(database_timeout))
}

/// What the receipt says to a session that may no longer write.
fn recorded_reply(found: InventoryRecovery) -> PenaltyReply {
    match found {
        // Nothing is on record, and the character's next session can still send it.
        InventoryRecovery::NotCommitted => PenaltyReply::Unknown,
        InventoryRecovery::Resolved(outcome) => reply_of(Ok(InventoryResult::Resolved(outcome))),
        InventoryRecovery::IdConflict => PenaltyReply::Refused,
    }
}

struct SessionWallet<'a> {
    presence: &'a Presence,
    played: &'a Played,
    session: &'a DeathSession,
    token: SessionToken,
    charging: Charging,
    checkpoint: Option<&'a mut Checkpoint>,
}

impl SessionWallet<'_> {
    /// Whether nothing but the command `own` holds the inventory.
    fn free(&self, state: &CharacterInventory, own: Option<OperationId>) -> bool {
        state.pending.as_ref().is_none_or(|pending| Some(pending.id) == own)
            && state.ground_pending != Some(GroundRequestKind::PickUp)
            && state.vault_pending.is_none()
            && !self.played.inventory.trade.is_reserved()
            && !self.played.progress.stale.is_completed()
    }

    fn held_by(&self, id: OperationId) -> Option<bool> {
        let state = self.played.inventory.state.lock().ok()?;
        Some(awaits(&state.pending, id))
    }

    fn show_balance(&self) {
        let zen = match self.played.inventory.state.lock() {
            Ok(state) if state.pending.is_none() => state.zen,
            _ => return,
        };
        let changed = ToWorld::ZenChanged {
            player: self.played.player,
            zen: u32::try_from(zen).unwrap_or(MAX_CARRIED_ZEN),
        };
        let _ = self.presence.0.world.send(changed);
    }
}

impl Presence {
    async fn death_receipt(&self, penalty: &DeathPenalty) -> Result<InventoryRecovery, StorageError> {
        let operation = penalty.operation();
        let query = self.0.database.recover_inventory_operation(&operation);
        let wait = self.0.limits.database_timeout;
        database_deadline(wait, "recover death charge", query)
            .await
            .inspect_err(|error| warn!(%error, "cannot recover a death charge"))
    }

    pub(super) async fn reconcile_death_checkpoint(&self, checkpoint: &mut Checkpoint) -> Result<(), StorageError> {
        if let Some(penalty) = checkpoint.pending_death.clone() {
            let reply = recorded_reply(self.death_receipt(&penalty).await?);
            checkpoint.resolve_death(&penalty, reply == PenaltyReply::Committed);
        }
        Ok(())
    }

    async fn write_death(&self, penalty: &DeathPenalty, owner: InventoryParticipant) -> PenaltyReply {
        let wait = self.0.limits.database_timeout;
        let write = self.0.database.apply_death_penalty(penalty, owner);
        match database_deadline(wait, "death charge", write).await {
            Ok(InventoryResult::NotPlaying) => self.reply_after_refusal(penalty, SaveResult::NotPlaying).await,
            result => reply_of(result),
        }
    }

    async fn reply_after_refusal(&self, penalty: &DeathPenalty, refusal: SaveResult) -> PenaltyReply {
        match self.death_receipt(penalty).await {
            Ok(InventoryRecovery::NotCommitted) if refusal == SaveResult::Stale => PenaltyReply::Refused,
            Ok(found) => recorded_reply(found),
            Err(_) => PenaltyReply::Unknown,
        }
    }

    async fn write_death_at_checkpoint(
        &self,
        played: &Played,
        owner: InventoryParticipant,
        penalty: &DeathPenalty,
        checkpoint: &mut Checkpoint,
    ) -> PenaltyReply {
        let reply = self.send_checkpointed_death(played, owner, penalty, checkpoint).await;
        if reply != PenaltyReply::Unknown {
            checkpoint.resolve_death(penalty, reply == PenaltyReply::Committed);
        }
        reply
    }

    async fn send_checkpointed_death(
        &self,
        played: &Played,
        owner: InventoryParticipant,
        penalty: &DeathPenalty,
        checkpoint: &mut Checkpoint,
    ) -> PenaltyReply {
        match self.settle_before_death(played, owner.token, checkpoint).await {
            Ok(None) => {
                checkpoint.pending_death = Some(penalty.clone());
                self.write_death(penalty, owner).await
            }
            Ok(Some(refusal)) => self.reply_after_refusal(penalty, refusal).await,
            Err(error) => {
                warn!(%error, "cannot settle the preceding save before storing a death");
                PenaltyReply::Unknown
            }
        }
    }

    async fn settle_before_death(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Option<SaveResult>, StorageError> {
        if let Some(refusal) = self.settle_position(played, token, checkpoint).await? {
            return Ok(Some(refusal));
        }
        Ok(self.settle_gear(played, token, checkpoint).await?.refusal())
    }
}

impl Wallet for SessionWallet<'_> {
    type Command = DeathPenalty;
    type Hold = tokio::sync::OwnedMutexGuard<()>;

    async fn hold(&self) -> Self::Hold {
        let hold = self.played.inventory.hold().await;
        // A lost vault reply must be reconciled before the final debit can read either balance.
        if self.charging == Charging::Leaving
            && self
                .played
                .inventory
                .state
                .lock()
                .is_ok_and(|state| state.vault_pending.is_some())
        {
            let _ = self.presence.reconcile_inventory(self.played).await;
        }
        hold
    }

    fn withdrawn(&self) -> bool {
        self.charging == Charging::WhilePlaying && self.played.progress.stopped.is_cancelled()
    }

    fn retry_window(&self) -> Duration {
        self.presence.death_drop_window()
    }

    fn resend_window(&self) -> Duration {
        self.presence.0.limits.receipt_resend
    }

    async fn settle_earlier_write(&self, own: Option<OperationId>) {
        // Every writer keeps the hold until its answer is installed, so another mark was given up on.
        let given_up = self
            .played
            .inventory
            .state
            .lock()
            .is_ok_and(|state| state.pending.as_ref().is_some_and(|pending| Some(pending.id) != own));
        if given_up {
            let _ = self.presence.reconcile_inventory(self.played).await;
        }
    }

    fn reputation(&self) -> Reputation {
        let rules = &self.session.handle.rules;
        rules.rank_on_load(reputation_of(&self.played.character.reputation))
    }

    fn balance(&self) -> Option<u64> {
        let state = self.played.inventory.state.lock().ok()?;
        self.free(&state, None).then_some(state.zen)
    }

    async fn read_vaults(&self, positions: Vec<u16>) -> VaultRead {
        let positions: Vec<_> = positions.into_iter().map(VaultPosition::new).collect();
        let query = self
            .presence
            .0
            .database
            .death_vaults(self.presence.0.run, self.token, &positions);
        match database_deadline(self.presence.0.limits.database_timeout, "death vaults", query).await {
            Ok(Some(read)) => VaultRead::Read(Vaults {
                selected: read.selected.number(),
                balances: read
                    .balances
                    .into_iter()
                    .map(|(position, zen)| (position.number(), zen))
                    .collect(),
            }),
            Ok(None) => VaultRead::SessionGone,
            Err(error) => {
                warn!(%error, character = ?self.played.character.id, "cannot read the vaults for a death charge");
                VaultRead::Failed
            }
        }
    }

    async fn new_id(&self) -> Option<OperationId> {
        let database = &self.presence.0.database;
        let wait = self.presence.0.limits.database_timeout;
        database_deadline(wait, "death operation id", database.new_operation_id())
            .await
            .inspect_err(|error| warn!(%error, "cannot start a death charge"))
            .ok()
    }

    fn plan(
        &self,
        id: OperationId,
        (expected, left): (u64, u64),
        vaults: Option<PlannedVaults>,
        save: Option<DeathSave>,
    ) -> Option<DeathPenalty> {
        let vaults = match vaults {
            None => None,
            Some(planned) => Some(DeathVaultLosses {
                selected: VaultPosition::new(planned.selected),
                losses: planned
                    .losses
                    .into_iter()
                    .map(|(position, expected, left)| {
                        Some((VaultPosition::new(position), ZenLoss::new(expected, left)?))
                    })
                    .collect::<Option<_>>()?,
            }),
        };
        let save = match (save, self.checkpoint.as_deref()) {
            (None, _) => None,
            (Some(save), Some(checkpoint)) => Some(checkpoint.death_write(self.played.account, save)),
            (Some(save), None) => Some(
                self.played
                    .progress
                    .checkpoint
                    .try_lock()
                    .ok()?
                    .death_write(self.played.account, save),
            ),
        };
        Some(DeathPenalty {
            id,
            character: self.played.character.id,
            carried: ZenLoss::new(expected, left)?,
            vaults,
            save,
        })
    }

    fn id(penalty: &DeathPenalty) -> OperationId {
        penalty.id
    }

    fn reserve(&self, penalty: &DeathPenalty) -> bool {
        if !may_charge(self.charging, self.presence.economy_open()) {
            return false;
        }
        // Checked and taken under one lock, so another operation's mark is never replaced.
        let Ok(mut state) = self.played.inventory.state.lock() else {
            return false;
        };
        self.free(&state, Some(penalty.id)) && claim(&mut state.pending, penalty.operation())
    }

    async fn send(&mut self, penalty: &DeathPenalty) -> PenaltyReply {
        let owner = InventoryParticipant {
            character: self.played.character.id,
            run: self.presence.0.run,
            token: self.token,
        };
        if penalty.save.is_none() {
            return self.presence.write_death(penalty, owner).await;
        }
        if let Some(checkpoint) = self.checkpoint.as_deref_mut() {
            return self
                .presence
                .write_death_at_checkpoint(self.played, owner, penalty, checkpoint)
                .await;
        }
        // The exit takes the checkpoint first, so the background charge cannot wait on it.
        let Ok(mut checkpoint) = self.played.progress.checkpoint.try_lock() else {
            return PenaltyReply::Unknown;
        };
        self.presence
            .write_death_at_checkpoint(self.played, owner, penalty, &mut checkpoint)
            .await
    }

    async fn recover(&self, penalty: &DeathPenalty) -> Option<bool> {
        let found = self.presence.death_receipt(penalty).await.ok()?;
        Some(matches!(
            found,
            InventoryRecovery::Resolved(InventoryOutcome::Applied { .. })
        ))
    }

    async fn reload(&self, id: OperationId, settled: bool) -> bool {
        // Only our own hold is resolved; whoever holds it otherwise reloads for itself.
        if self.held_by(id) != Some(false)
            && (self.presence.reconcile_death_charge(self.played, id).await.is_none()
                || self.held_by(id) != Some(false))
        {
            warn!(character = ?self.played.character.id, "cannot reload the balance after a death charge");
            return false;
        }
        if settled {
            self.show_balance();
        }
        true
    }

    async fn choose_item(&self, serial: u64) -> Option<Option<ItemId>> {
        let (reply, received) = oneshot::channel();
        self.presence
            .0
            .world
            .send(ToWorld::ChooseDeathItem {
                player: self.played.player,
                serial,
                reply,
            })
            .ok()?;
        received.await.ok().flatten()
    }

    async fn drop_item(&self, item: ItemId, facts: DeathFacts, remaining: Duration) -> DeathDrop {
        self.presence
            .drop_on_death(self.played, self.token, (item, facts.map, facts.cell), remaining)
            .await
    }
}

fn reply_of(result: Result<InventoryResult, storage::StorageError>) -> PenaltyReply {
    let reply = match &result {
        Ok(InventoryResult::Resolved(InventoryOutcome::Applied { .. })) => PenaltyReply::Committed,
        Ok(InventoryResult::Resolved(InventoryOutcome::Rejected(InventoryRejection::StateChanged))) => {
            PenaltyReply::Stale
        }
        Ok(_) => PenaltyReply::Refused,
        Err(_) => PenaltyReply::Unknown,
    };
    if matches!(reply, PenaltyReply::Refused | PenaltyReply::Unknown) {
        warn!(?result, "a death charge was not confirmed");
    }
    reply
}

fn reputation_of(stored: &str) -> Reputation {
    match stored {
        "great_hero" => Reputation::GreatHero,
        "hero" => Reputation::Hero,
        "warned" => Reputation::Warned,
        "outlaw" => Reputation::Outlaw,
        "murderer" => Reputation::Murderer,
        _ => Reputation::Commoner,
    }
}

impl Played {
    pub(super) fn owes_death_item(&self, item: ItemId) -> bool {
        self.death
            .as_ref()
            .is_some_and(|death| death.handle.inbox.owes_item(item))
    }

    /// Whether this is still the stay in the world that `session` charges.
    fn charges_into(&self, session: &Arc<DeathSession>) -> bool {
        self.death.as_ref().is_some_and(|current| Arc::ptr_eq(current, session))
    }

    /// Whether some death has not taken its Zen, so what it did to the character is not to be kept yet.
    pub(super) fn owes_zen(&self) -> bool {
        self.death
            .as_ref()
            .is_some_and(|session| session.handle.inbox.owes_zen())
    }

    // A level waits for the experience of its snapshot, which an owed charge withholds.
    fn save_what_waited_for_zen(&self) {
        if !self.owes_zen() {
            self.inventory.live.save_unsaved();
        }
    }

    /// Lets requests that never reach the simulation refuse a fallen character.
    pub(super) fn is_dead(&self) -> bool {
        self.death
            .as_ref()
            .is_some_and(|session| session.handle.inbox.is_dead())
    }
}

impl Presence {
    pub(super) fn death_drop_window(&self) -> Duration {
        let limits = &self.0.limits;
        retry_window_of(
            limits.reconnect_grace,
            limits.receipt_retention_floor,
            limits.database_timeout,
        )
    }

    /// Charges the deaths of `player` as they arrive, for as long as it stays in the world.
    pub(super) async fn death_charges(
        &self,
        account: Weak<Account>,
        player: PlayerId,
        stopped: CancellationToken,
        session: Arc<DeathSession>,
    ) {
        let mut unfinished = false;
        loop {
            tokio::select! {
                biased;
                () = self.0.jobs.shutdown.cancelled() => return,
                () = stopped.cancelled() => return,
                () = session.handle.inbox.arrived() => {}
                () = session.returned.notified() => {}
                () = tokio::time::sleep(self.0.limits.retry_interval), if unfinished => {}
            }
            let current = current_player(&account, player).await;
            let Some((token, played)) = current.filter(|(_, played)| played.charges_into(&session)) else {
                return;
            };
            let mut ledger = session.ledger.lock().await;
            let mut wallet = SessionWallet {
                presence: self,
                played: &played,
                session: &session,
                token,
                charging: Charging::WhilePlaying,
                checkpoint: None,
            };
            unfinished = !charge_while_playing(&session, &mut ledger, &mut wallet).await;
            played.save_what_waited_for_zen();
        }
    }

    /// Charges what is still owed before the character is released, even with admissions closed.
    pub(super) async fn settle_deaths(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Settlement {
        let Some(session) = &played.death else {
            return Settlement::Done;
        };
        if played.progress.stale.is_completed() {
            self.forfeit_deaths(played, token, Untrusted::StaleSession).await;
            return Settlement::Done;
        }
        let mut ledger = session.ledger.lock().await;
        let mut wallet = SessionWallet {
            presence: self,
            played,
            session,
            token,
            charging: Charging::Leaving,
            checkpoint: Some(checkpoint),
        };
        let limits = &self.0.limits;
        // Retries last one database deadline, long enough for a hiccup and short enough not to hold the exit.
        let timing = (limits.database_timeout, limits.retry_interval);
        let settled = settle_within(session, &mut ledger, &mut wallet, timing).await;
        // An item still owed is no reason to wait: nothing of this stay will be written.
        if session.handle.inbox.zen_abandoned() {
            return Settlement::Unpaid;
        }
        if settled {
            return Settlement::Done;
        }
        // Another writer may have invalidated the session while this one was retrying.
        if played.progress.stale.is_completed() {
            report_forfeit(
                played,
                Untrusted::StaleSession,
                &forfeit(session, &mut ledger, &wallet).await,
            );
            return Settlement::Done;
        }
        report_unconfirmed(played, &ledger);
        Settlement::Owing
    }

    /// Gives up on what is owed where charging is not safe, and says so.
    pub(super) async fn forfeit_deaths(&self, played: &Played, token: SessionToken, reason: Untrusted) -> bool {
        let Some(session) = &played.death else {
            return false;
        };
        let mut ledger = session.ledger.lock().await;
        self.forfeit_with_ledger(played, (session, &mut ledger), token, reason)
            .await
    }

    /// A blocked inventory writer may still be holding up a charge that owns the ledger.
    pub(super) async fn try_forfeit_deaths(
        &self,
        played: &Played,
        token: SessionToken,
        reason: Untrusted,
    ) -> Option<bool> {
        let session = played.death.as_ref()?;
        let mut ledger = session.ledger.try_lock().ok()?;
        Some(
            self.forfeit_with_ledger(played, (session, &mut ledger), token, reason)
                .await,
        )
    }

    async fn forfeit_with_ledger(
        &self,
        played: &Played,
        (session, ledger): (&DeathSession, &mut VecDeque<Charge>),
        token: SessionToken,
        reason: Untrusted,
    ) -> bool {
        let wallet = SessionWallet {
            presence: self,
            played,
            session,
            token,
            charging: Charging::Leaving,
            checkpoint: None,
        };
        let owed = forfeit(session, ledger, &wallet).await;
        report_forfeit(played, reason, &owed);
        left_unpaid(session, &owed)
    }
}

fn report_unconfirmed(played: &Played, ledger: &VecDeque<Charge>) {
    let pending: Vec<_> = ledger.iter().map(|charge| charge.facts.serial).collect();
    warn!(account = ?played.account, character = ?played.character.id, ?pending,
        "leaving with a death charge that could not be confirmed");
}

fn report_forfeit(played: &Played, reason: Untrusted, owed: &[Forfeited]) {
    if !owed.is_empty() {
        warn!(account = ?played.account, character = ?played.character.id, ?reason, ?owed,
            "death penalties will not be charged");
    }
}

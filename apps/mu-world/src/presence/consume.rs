//! Spends one unit of an item and confirms it before anything comes of it.

use std::sync::Arc;

use game::recovery::{FullResources, PotionUse, RecoveryRules, Stack, UseRefusal, UseState, plan_use};
use game::skills::SkillCatalog;
use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{ItemDurability, ItemRemoved, Life, UseItem};
use runtime::{CloseReason, Flow};
use storage::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryResult, ItemAttributes, ItemModification, ItemPosition, ItemSlot, OperationId, SessionToken,
    StoredItemOption,
};
use tracing::warn;

use super::inventory::Resolution;
use super::learn::{Use, holds_teaching_item};
use super::saves::Blocked;
use super::{Played, Playing, Presence, PresenceSession, database_deadline};
use crate::character_inventory::{CharacterInventory, CharacterItem, release};
use crate::world_thread::{ConsumeRequest, Readiness};

/// The first cell of the backpack, counted over all the places of a character.
pub(super) const BACKPACK: u8 = 12;
pub(super) const PLACES: u8 = BACKPACK + 64;
/// The `26` slot by which the original says that nothing was used.
const REFUSED: u8 = 0xfd;
/// The slot of an `28` that clears no cell of the client.
const NO_SLOT: u8 = 0xff;
/// The mark the original puts on an item spent by drinking or studying it.
pub(super) const USED_UP: u8 = 1;

/// What decides the use of an item.
pub(crate) struct UseRules {
    /// Absent when the generation has no potion numbers.
    pub(crate) recovery: Option<Arc<RecoveryRules>>,
    pub(crate) skills: Arc<SkillCatalog>,
}

/// One unit about to be taken from the item in a place.
pub(super) struct Unit {
    pub(super) slot: u8,
    /// Units left afterwards; zero destroys the item.
    pub(super) remaining: u8,
}

pub(super) enum Spend {
    Spent,
    Refused,
    /// Nobody knows any more what the inventory holds, so the connection has to end.
    Lost,
    /// Nothing was written because the token no longer plays this character.
    Disowned,
}

/// What the client is told about the place the unit came from.
pub(super) fn unit_packet(unit: &Unit, mark: u8) -> Option<Packet> {
    let slot = unit.slot;
    let packet = if unit.remaining == 0 {
        ItemRemoved { slot, flag: mark }.write()
    } else {
        ItemDurability {
            slot,
            durability: unit.remaining,
            flag: mark,
        }
        .write()
    };
    packet
        .inspect_err(|error| warn!(%error, "cannot tell a spent item"))
        .ok()
}

/// What the original sends, by the slot that deletes nothing, when an item cannot teach this character.
pub(super) fn kept_unused() -> Flow {
    let packet = ItemRemoved {
        slot: NO_SLOT,
        flag: USED_UP,
    };
    packet
        .write()
        .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

pub(super) fn refused(life: u16) -> Flow {
    let packet = Life {
        slot: REFUSED,
        amount: life,
    };
    packet
        .write()
        .map_or(Flow::Close(CloseReason::CannotSend), |packet| Flow::Reply(vec![packet]))
}

impl PresenceSession {
    pub(crate) async fn use_item(&self, request: UseItem, rules: UseRules, index: u16, open: bool) -> Flow {
        let wait = self.presence.0.limits.database_timeout;
        // Late for the connection's own guard, the player is still here and waiting for an answer.
        let Ok(session) = tokio::time::timeout(wait, self.link.playing.clone().lock_owned()).await else {
            return refused(0);
        };
        let presence = self.presence.clone();
        let token = self.token;
        let outbox = self.link.outbox.clone();
        let (reply, received) = tokio::sync::oneshot::channel();
        // The job keeps the inventory until the write settles, even if the socket disappears.
        let task = self.presence.0.jobs.spawn(async move {
            let flow = match session.as_ref() {
                Some(Playing::Active(played)) => {
                    let drink = Drink {
                        request,
                        rules,
                        index,
                        open,
                    };
                    presence.drink(played, token, drink).await
                }
                _ => Flow::Close(CloseReason::Refused),
            };
            if reply.send(flow).is_err() {
                outbox.close();
            }
        });
        if task.is_none() {
            return Flow::Ignore;
        }
        received.await.unwrap_or(Flow::Close(CloseReason::Refused))
    }
}

struct Drink {
    request: UseItem,
    rules: UseRules,
    index: u16,
    open: bool,
}

impl Presence {
    async fn drink(&self, played: &Played, token: SessionToken, drink: Drink) -> Flow {
        let asked = self.0.world.readiness(played.player, drink.index);
        let ready = match tokio::time::timeout(self.0.limits.database_timeout, asked).await {
            Ok(Some(ready)) => ready,
            Ok(None) => return Flow::Ignore,
            Err(_) => return refused(0),
        };
        let request = &drink.request;
        let usable = drink.open && !played.progress.stale.is_completed() && request.slot != request.target;
        if !usable {
            return refused(ready.life);
        }
        // Kept until the outcome is installed, so no death charge takes this write for abandoned.
        let Some(_hold) = played.inventory.try_hold() else {
            return refused(ready.life);
        };
        if played.inventory.state.lock().is_ok_and(|state| {
            state
                .slots
                .get(&request.slot)
                .is_some_and(|item| played.owes_death_item(item.id))
        }) {
            return refused(ready.life);
        }
        if refuses_full_potion(played, &drink, ready) {
            return refused(ready.life);
        }
        // Unsaved wear would make the rows differ from memory, and the spend would end the connection.
        let _wear = match self.flush_wear_or_why(played, token).await {
            Ok(hold) => hold,
            Err(blocked) => return self.blocked_use(played, token, blocked, ready.life).await,
        };
        let Some(id) = self.spend_id().await else {
            return refused(ready.life);
        };
        if holds_teaching_item(played, request.slot) {
            let used = Use {
                id,
                slot: request.slot,
                ready,
            };
            return self.study(played, token, used, &drink.rules.skills).await;
        }
        let Some(rules) = drink.rules.recovery else {
            return refused(ready.life);
        };
        let Some((operation, unit, used)) = reserve_potion(played, id, request.slot, &rules, ready) else {
            return refused(ready.life);
        };
        match self.spend(played, token, operation, &unit).await {
            Spend::Spent => self.pour(played, used, &unit),
            Spend::Refused => refused(ready.life),
            Spend::Lost => Flow::Close(CloseReason::Refused),
            Spend::Disowned => {
                self.blocked_use(played, token, Blocked::SelectionLost, ready.life)
                    .await
            }
        }
    }

    pub(super) async fn blocked_use(&self, played: &Played, token: SessionToken, why: Blocked, life: u16) -> Flow {
        match why {
            Blocked::ForNow => refused(life),
            Blocked::SelectionLost => {
                self.discard_if_disowned(played, token).await;
                Flow::Close(CloseReason::Refused)
            }
        }
    }

    pub(super) async fn readiness(&self, played: &Played, index: u16) -> Option<Readiness> {
        let asked = self.0.world.readiness(played.player, index);
        tokio::time::timeout(self.0.limits.database_timeout, asked).await.ok()?
    }

    pub(super) async fn spend_id(&self) -> Option<OperationId> {
        let query = self.0.database.new_operation_id();
        database_deadline(self.0.limits.database_timeout, "item use id", query)
            .await
            .inspect_err(|error| warn!(%error, "cannot start an item use"))
            .ok()
    }

    /// Cures only once the unit is gone for good, so that no cut can give a second cure.
    fn pour(&self, played: &Played, used: PotionUse, unit: &Unit) -> Flow {
        let Some(item) = unit_packet(unit, USED_UP) else {
            return Flow::Close(CloseReason::CannotSend);
        };
        let request = ConsumeRequest::Drink {
            player: played.player,
            potion: used.potion,
            level: played.inventory.live.level(),
            item,
        };
        match self.0.world.consume(request) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }

    /// Writes a reserved unit and leaves the inventory in memory as the database has it.
    pub(super) async fn spend(
        &self,
        played: &Played,
        token: SessionToken,
        operation: InventoryOperation,
        unit: &Unit,
    ) -> Spend {
        match self.write_spend(played, token, &operation).await {
            Ok(InventoryResult::Resolved(outcome)) => self.settle_spend(played, operation.id, unit, &outcome).await,
            Ok(InventoryResult::NotPlaying) => Spend::Disowned,
            Ok(InventoryResult::IdConflict) => Spend::Lost,
            Err(error) => {
                warn!(%error, id = ?operation.id, "checking an uncertain item use");
                self.recover_spend(played, &operation, unit).await
            }
        }
    }

    async fn write_spend(
        &self,
        played: &Played,
        token: SessionToken,
        operation: &InventoryOperation,
    ) -> Result<InventoryResult, storage::StorageError> {
        let owners = [InventoryParticipant {
            character: played.character.id,
            run: self.0.run,
            token,
        }];
        let write = self
            .0
            .database
            .apply_checked_inventory_operation(operation, &owners, |inventories| {
                let [stored] = inventories else { return false };
                self.economy_open()
                    && !played.progress.stale.is_completed()
                    && !(teaches(operation) && played.is_dead())
                    && played.inventory.state.lock().is_ok_and(|state| state.matches(stored))
            });
        database_deadline(self.0.limits.database_timeout, "spend an item", write).await
    }

    /// Waits for the receipt, so that the unit is neither lost in silence nor spent twice.
    async fn recover_spend(&self, played: &Played, operation: &InventoryOperation, unit: &Unit) -> Spend {
        // Without an answer the operation stays pending and a later return reloads the inventory.
        let Some(receipt) = self.wait_shop_receipt(operation).await else {
            return Spend::Lost;
        };
        match receipt {
            // A purged receipt looks the same as a write that never committed.
            InventoryReconciliation::NotCommitted => self.settle_unapplied(played).await,
            InventoryReconciliation::IdConflict => Spend::Lost,
            InventoryReconciliation::Resolved { outcome, .. } => {
                self.settle_spend(played, operation.id, unit, &outcome).await
            }
        }
    }

    async fn settle_spend(&self, played: &Played, id: OperationId, unit: &Unit, outcome: &InventoryOutcome) -> Spend {
        if matches!(outcome, InventoryOutcome::Applied { .. }) {
            let taken = played
                .inventory
                .state
                .lock()
                .is_ok_and(|mut state| take_unit(&mut state, id, unit).is_some());
            return if taken { Spend::Spent } else { Spend::Lost };
        }
        // A refusal can mean that memory fell behind.
        self.settle_unapplied(played).await
    }

    /// The stored inventory decides whether the unit is still there.
    async fn settle_unapplied(&self, played: &Played) -> Spend {
        match self.reconcile_inventory(played).await {
            Some(Resolution::Unchanged) => Spend::Refused,
            Some(Resolution::Applied | Resolution::Reloaded) | None => Spend::Lost,
        }
    }
}

pub(super) fn teaches(operation: &InventoryOperation) -> bool {
    operation
        .changes
        .iter()
        .any(|change| matches!(change, InventoryChange::LearnSkill { .. }))
}

fn take_unit(state: &mut CharacterInventory, id: OperationId, unit: &Unit) -> Option<()> {
    if unit.remaining > 0 {
        state.slots.get_mut(&unit.slot)?.instance.durability = unit.remaining;
    } else {
        let item = state.slots.remove(&unit.slot)?;
        if unit.slot >= BACKPACK {
            state.backpack.remove(item.id).ok()?;
        }
    }
    release(&mut state.pending, id);
    Some(())
}

fn refuses_full_potion(played: &Played, drink: &Drink, ready: Readiness) -> bool {
    let Some(rules) = drink.rules.recovery.as_deref().filter(|rules| rules.refuse_full) else {
        return false;
    };
    if ready.full == FullResources::Neither {
        return false;
    }
    played.inventory.state.lock().is_ok_and(|state| {
        matches!(
            plan_potion(&state, drink.request.slot, rules, ready, false),
            Err(UseRefusal::Full)
        )
    })
}

/// Decides and reserves under one lock, so that nothing else can take the stack in between.
fn reserve_potion(
    played: &Played,
    id: OperationId,
    slot: u8,
    rules: &RecoveryRules,
    ready: Readiness,
) -> Option<(InventoryOperation, Unit, PotionUse)> {
    let mut state = played.inventory.state.lock().ok()?;
    let reserved = ready.busy || inventory_reserved(played, &state);
    let (item, used) = plan_potion(&state, slot, rules, ready, reserved).ok()?;
    let unit = Unit {
        slot,
        remaining: used.remaining,
    };
    let operation = spend_operation(id, played, item, &unit)?;
    state.pending = Some(operation.clone());
    Some((operation, unit, used))
}

fn plan_potion<'a>(
    state: &'a CharacterInventory,
    slot: u8,
    rules: &RecoveryRules,
    ready: Readiness,
    reserved: bool,
) -> Result<(&'a CharacterItem, PotionUse), UseRefusal> {
    let item = (BACKPACK..PLACES)
        .contains(&slot)
        .then(|| state.slots.get(&slot))
        .flatten()
        .ok_or(UseRefusal::EmptySlot)?;
    let stack = Stack {
        definition: &item.instance.definition,
        units: item.instance.durability,
    };
    let allowed = UseState {
        alive: ready.alive,
        // Storage refuses a locked account itself, with the current flag.
        locked: false,
        reserved,
        full: ready.full,
    };
    let used = plan_use(Some(stack), allowed, rules)?;
    Ok((item, used))
}

/// Check while holding the playing lock and the same state lock that will set the pending operation.
pub(super) fn inventory_reserved(played: &Played, state: &CharacterInventory) -> bool {
    played.inventory.trade.is_reserved() || state.pending.is_some() || state.economic_operation_is_pending()
}

/// Where the item in a place of the client is stored.
pub(super) fn item_position(played: &Played, slot: u8) -> Option<ItemPosition> {
    Some(ItemPosition {
        character: played.character.id,
        slot: match slot {
            0..BACKPACK => ItemSlot::Equipment(slot),
            _ => ItemSlot::Inventory(slot.checked_sub(BACKPACK)?),
        },
    })
}

pub(super) fn spend_operation(
    id: OperationId,
    played: &Played,
    item: &CharacterItem,
    unit: &Unit,
) -> Option<InventoryOperation> {
    if played.owes_death_item(item.id) {
        return None;
    }
    let at = item_position(played, unit.slot)?;
    if unit.remaining == 0 {
        return Some(InventoryOperation::spend_last_unit(id, item.id, at));
    }
    let instance = &item.instance;
    let attributes = |durability: u8| ItemAttributes {
        level: instance.level,
        durability: u16::from(durability),
        options: instance
            .options
            .iter()
            .map(|(option, &rank)| StoredItemOption {
                definition: option.key().to_owned(),
                rank,
            })
            .collect(),
    };
    let change = InventoryChange::Modify(ItemModification {
        id: item.id,
        at,
        expected: attributes(instance.durability),
        attributes: attributes(unit.remaining),
    });
    Some(InventoryOperation {
        id,
        changes: vec![change],
    })
}

use game::inventory::equipment::EquipmentItem;
use game::inventory::movement::{ItemMove, PositionedItem, plan_item_move};
use game::inventory::{CharacterSlot, Inventory};
use game::{ClassKey, CombatAttributes, PlayerId};
use protocol::profiles::custom_1_02_09::game::{MoveItem, MoveItemResult};
use runtime::{CloseReason, Flow};
use storage::{
    InventoryChange, InventoryOperation, InventoryOutcome, InventoryParticipant, InventoryReconciliation,
    InventoryRejection, InventoryResult, ItemId, ItemPosition, ItemSlot, OperationId, SessionToken, StoredCharacter,
    StoredInventory,
};
use tracing::warn;

use super::consume::teaches;
use super::saves::Blocked;
use super::{Played, Playing, Presence, PresenceSession, ToWorld, database_deadline};
use crate::character_inventory::{CharacterInventory, awaits, claim, granted_skills, wearer};
use crate::profile::items::{Item, appearance_equipment, inventory_bytes, shown_equipment};
use crate::world_thread::EquipmentChange;

struct DropPlan {
    change: storage::ItemMove,
    backpack: Inventory<ItemId>,
    response: MoveItemResult,
    source: u8,
}

fn reply(result: MoveItemResult) -> Flow {
    match result.write() {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(_) => Flow::Close(CloseReason::CannotSend),
    }
}

fn refused() -> Flow {
    reply(MoveItemResult {
        result: 0xff,
        slot: 0,
        item: vec![0; 7],
    })
}

impl PresenceSession {
    pub(crate) async fn move_item(&self, request: MoveItem, open: bool) -> Flow {
        if request.source_container != 0 || request.target_container != 0 {
            return refused();
        }
        let wait = self.presence.0.limits.database_timeout;
        let Ok(session) = tokio::time::timeout(wait, self.link.playing.clone().lock_owned()).await else {
            return refused();
        };
        let presence = self.presence.clone();
        let token = self.token;
        // Keep the same owner until the write settles, even if the socket disappears.
        let task = self.presence.0.jobs.spawn(async move {
            let Some(Playing::Active(played)) = session.as_ref() else {
                return Flow::Close(CloseReason::Refused);
            };
            if played.is_dead() {
                return refused();
            }
            let Some(_economy) = played.inventory.try_hold() else {
                return refused();
            };
            let Some(_wear) = presence.flush_wear(played, token).await else {
                return refused();
            };
            let wearer = match presence.wearer_of_move(played, token, &request).await {
                Ok(wearer) => wearer,
                Err(flow) => return flow,
            };
            let Some(plan) = prepare(played, &wearer, &request, !open) else {
                return refused();
            };
            presence.commit_drop(played, token, plan).await
        });
        match task {
            Some(task) => task.await.unwrap_or(Flow::Close(CloseReason::Refused)),
            None => refused(),
        }
    }
}

impl Presence {
    /// Whom the requirements of a move are checked against: equipping counts only what is stored.
    async fn wearer_of_move(
        &self,
        played: &Played,
        token: SessionToken,
        request: &MoveItem,
    ) -> Result<StoredCharacter, Flow> {
        if !matches!(
            CharacterSlot::from_index(request.target_slot),
            Some(CharacterSlot::Equipment(_))
        ) {
            return Ok(played.character_now());
        }
        match self.save_and_confirm(played, token).await {
            Ok(character) => Ok(character),
            Err(Blocked::ForNow) => Err(refused()),
            Err(Blocked::SelectionLost) => {
                self.discard_if_disowned(played, token).await;
                Err(Flow::Close(CloseReason::Refused))
            }
        }
    }

    async fn commit_drop(&self, played: &Played, token: SessionToken, plan: DropPlan) -> Flow {
        let database = &self.0.database;
        let wait = self.0.limits.database_timeout;
        let id = match database_deadline(wait, "inventory operation id", database.new_operation_id()).await {
            Ok(id) => id,
            Err(error) => {
                warn!(%error, "cannot start item move");
                return refused();
            }
        };
        let operation = InventoryOperation {
            id,
            changes: vec![InventoryChange::Move(plan.change)],
        };
        let result = self.write_drop(played, token, &operation).await;
        self.finish_drop(played, plan, operation, result).await
    }

    async fn write_drop(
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
        database_deadline(
            self.0.limits.database_timeout,
            "move item",
            self.0
                .database
                .apply_checked_inventory_operation(operation, &owners, |inventories| {
                    let [stored] = inventories else { return false };
                    self.economy_open()
                        && !played.progress.stale.is_completed()
                        && played.inventory.state.lock().is_ok_and(|state| state.matches(stored))
                }),
        )
        .await
    }

    async fn finish_drop(
        &self,
        played: &Played,
        plan: DropPlan,
        operation: InventoryOperation,
        result: Result<InventoryResult, storage::StorageError>,
    ) -> Flow {
        match result {
            Ok(InventoryResult::Resolved(InventoryOutcome::Applied { .. })) => self.publish_move(played, plan),
            Ok(InventoryResult::Resolved(InventoryOutcome::Rejected(
                InventoryRejection::StateChanged | InventoryRejection::SlotOccupied,
            ))) => self.resolve_drop(played, operation, plan).await,
            Ok(InventoryResult::Resolved(InventoryOutcome::Rejected(_))) => refused(),
            Ok(InventoryResult::NotPlaying | InventoryResult::IdConflict) => Flow::Close(CloseReason::Refused),
            Err(error) => {
                warn!(%error, id = ?operation.id, "checking uncertain item move");
                self.resolve_drop(played, operation, plan).await
            }
        }
    }

    async fn resolve_drop(&self, played: &Played, operation: InventoryOperation, plan: DropPlan) -> Flow {
        let claimed = played
            .inventory
            .state
            .lock()
            .is_ok_and(|mut state| claim(&mut state.pending, operation));
        if !claimed {
            return Flow::Close(CloseReason::Refused);
        }
        match self.reconcile_inventory(played).await {
            Some(Resolution::Applied) => reply(plan.response),
            Some(Resolution::Unchanged) => refused(),
            Some(Resolution::Reloaded) | None => Flow::Close(CloseReason::Refused),
        }
    }

    fn publish_move(&self, played: &Played, plan: DropPlan) -> Flow {
        let Ok(mut state) = played.inventory.state.lock() else {
            return Flow::Close(CloseReason::Refused);
        };
        let Some(item) = state.slots.remove(&plan.source) else {
            return Flow::Close(CloseReason::Refused);
        };
        state.slots.insert(plan.response.slot, item);
        state.backpack = plan.backpack;
        if self.show_changes(played, &state, plan.change).is_none() {
            return Flow::Close(CloseReason::CannotSend);
        }
        reply(plan.response)
    }

    /// A busy inventory is settled by whoever holds it; only a lesson in doubt keeps the player out meanwhile.
    pub(super) async fn inventory_fits_return(&self, played: &Played) -> bool {
        match played.inventory.try_hold() {
            Some(_hold) => self.reconcile_inventory(played).await.is_some(),
            None => played
                .inventory
                .state
                .lock()
                .is_ok_and(|state| !state.pending.as_ref().is_some_and(teaches)),
        }
    }

    pub(super) async fn reconcile_inventory(&self, played: &Played) -> Option<Resolution> {
        let (ground_pending, vault_operation, operation) = {
            let state = played.inventory.state.lock().ok()?;
            (
                state.ground_pending.is_some(),
                state.vault_pending.clone(),
                state.pending.clone(),
            )
        };
        match (ground_pending, vault_operation, operation) {
            (true, _, _) => None,
            (false, Some(operation), _) => self.reconcile_vault_operation(played, &operation).await,
            (false, None, Some(operation)) => self.reconcile_inventory_operation(played, &operation).await,
            (false, None, None) => Some(Resolution::Unchanged),
        }
    }

    /// A pending drop changes only the items, so it need not finish before the balance is installed.
    pub(super) async fn reconcile_death_charge(&self, played: &Played, id: OperationId) -> Option<Resolution> {
        let operation = {
            let state = played.inventory.state.lock().ok()?;
            state.pending.as_ref().filter(|operation| operation.id == id)?.clone()
        };
        self.reconcile_inventory_operation(played, &operation).await
    }

    async fn reconcile_inventory_operation(
        &self,
        played: &Played,
        operation: &InventoryOperation,
    ) -> Option<Resolution> {
        let query = self.0.database.reconcile_inventory_operation(operation);
        let resolved = database_deadline(self.0.limits.database_timeout, "recover inventory", query)
            .await
            .inspect_err(|error| warn!(%error, "cannot resolve item move"))
            .ok()?;
        let (outcome, stored) = match resolved {
            // A purged receipt looks the same as a write that never committed, so read what is stored.
            InventoryReconciliation::NotCommitted => (None, self.stored_inventory(played).await?),
            InventoryReconciliation::IdConflict => return None,
            InventoryReconciliation::Resolved { outcome, inventories } => {
                let stored = inventories.into_iter().find(|i| i.character == played.character.id)?;
                (Some(outcome), stored)
            }
        };
        let mut state = played.inventory.state.lock().ok()?;
        // The answer is about `operation`: whatever was marked meanwhile is not ours to release or replace.
        if !awaits(&state.pending, operation.id) {
            return None;
        }
        let unchanged = state.matches(&stored);
        if is_death_charge(operation) {
            // The rows may lag a wear save in doubt, so rereading them would take that wear twice.
            state.zen = stored.zen;
            state.pending = None;
        } else {
            self.install_inventory(played, &mut state, stored)?;
        }
        Some(match outcome {
            Some(InventoryOutcome::Applied { .. }) => Resolution::Applied,
            _ if unchanged => Resolution::Unchanged,
            _ => Resolution::Reloaded,
        })
    }

    fn install_inventory(
        &self,
        played: &Played,
        state: &mut CharacterInventory,
        stored: StoredInventory,
    ) -> Option<()> {
        let mut latest = CharacterInventory::load(state.catalog.clone(), stored).ok()?;
        latest.adopt_wear(state);
        latest.restored_equipment(&played.character).ok()?;
        self.refresh_equipment(played, state, &latest)?;
        *state = latest;
        Some(())
    }

    pub(super) async fn stored_inventory(&self, played: &Played) -> Option<StoredInventory> {
        database_deadline(
            self.0.limits.database_timeout,
            "reload inventory",
            self.0.database.load_inventory(played.character.id),
        )
        .await
        .inspect_err(|error| warn!(%error, "cannot reload inventory"))
        .ok()?
    }

    async fn reconcile_vault_operation(
        &self,
        played: &Played,
        operation: &storage::VaultOperation,
    ) -> Option<Resolution> {
        let recovery = database_deadline(
            self.0.limits.database_timeout,
            "recover vault operation",
            self.0.database.recover_vault_operation(played.account, operation),
        )
        .await
        .inspect_err(|error| warn!(%error, "cannot resolve vault operation"))
        .ok()?;
        match recovery {
            storage::VaultOperationRecovery::IdConflict => None,
            storage::VaultOperationRecovery::NoReceipt | storage::VaultOperationRecovery::Resolved(_) => {
                let stored = self.stored_inventory(played).await?;
                let mut state = played.inventory.state.lock().ok()?;
                if state
                    .vault_pending
                    .as_ref()
                    .is_none_or(|pending| pending.id != operation.id)
                {
                    return None;
                }
                let mut latest = CharacterInventory::load(state.catalog.clone(), stored).ok()?;
                latest.adopt_wear(&state);
                latest.restored_equipment(&played.character).ok()?;
                self.refresh_equipment(played, &state, &latest)?;
                *state = latest;
                Some(Resolution::Reloaded)
            }
        }
    }

    pub(super) fn refresh_equipment(
        &self,
        played: &Played,
        previous: &CharacterInventory,
        latest: &CharacterInventory,
    ) -> Option<()> {
        match equipment_refresh(played, previous, latest)? {
            Some(change) => self.send_equipment(played.player, change),
            None => Some(()),
        }
    }

    fn show_changes(&self, played: &Played, state: &CharacterInventory, change: storage::ItemMove) -> Option<()> {
        let mut changes = Vec::new();
        let equipped = state.equipment().ok()?;
        for slot in [change.from.slot, change.to.slot] {
            if let ItemSlot::Equipment(index) = slot {
                changes.push(shown_equipment(index, equipped[usize::from(index)]).ok()?);
            }
        }
        if changes.is_empty() {
            return Some(());
        }
        let attributes = combat_attributes(played, state)?;
        self.send_equipment(played.player, equipment_change(&equipped, changes, attributes)?)
    }

    pub(super) fn send_equipment(&self, player: PlayerId, change: EquipmentChange) -> Option<()> {
        self.0.world.send(ToWorld::EquipmentChanged { player, change }).ok()
    }
}

/// What the world has to be told about a reloaded inventory; `Some(None)` means nothing changed.
pub(super) fn equipment_refresh(
    played: &Played,
    previous: &CharacterInventory,
    latest: &CharacterInventory,
) -> Option<Option<EquipmentChange>> {
    let before = previous.equipment().ok()?;
    let after = latest.equipment().ok()?;
    let mut changes = Vec::new();
    for (slot, (old, new)) in (0..12).zip(before.into_iter().zip(after)) {
        let piece = shown_equipment(slot, new).ok()?;
        if shown_equipment(slot, old).ok()? != piece {
            changes.push(piece);
        }
    }
    let attributes = combat_attributes(played, latest)?;
    // Rings, options and wear can change the values without changing the looks.
    if changes.is_empty()
        && previous.weapon_items() == latest.weapon_items()
        && combat_attributes(played, previous)? == attributes
        && granted_skills(before) == granted_skills(after)
    {
        return Some(None);
    }
    equipment_change(&after, changes, attributes).map(Some)
}

pub(super) fn equipment_change(
    equipped: &crate::profile::items::Equipment<'_>,
    changes: Vec<[u8; 7]>,
    attributes: CombatAttributes,
) -> Option<EquipmentChange> {
    Some(EquipmentChange {
        equipment: appearance_equipment(equipped).ok()?,
        changes,
        attributes,
        skills: granted_skills(*equipped),
    })
}

pub(super) fn combat_attributes(played: &Played, inventory: &CharacterInventory) -> Option<CombatAttributes> {
    inventory
        .combat_attributes(&played.inventory.class, &played.character_now())
        .inspect_err(|error| warn!(character = ?played.character.id, %error, "cannot calculate combat values"))
        .ok()
}

// The fall marker and balances leave the equipment rows alone.
fn is_death_charge(operation: &InventoryOperation) -> bool {
    operation.changes.iter().all(|change| {
        matches!(
            change,
            InventoryChange::SetZen(_) | InventoryChange::SetVaultZen(_) | InventoryChange::SaveDeath { .. }
        )
    })
}

pub(super) enum Resolution {
    Applied,
    Unchanged,
    Reloaded,
}

fn prepare(played: &Played, character: &StoredCharacter, request: &MoveItem, locked: bool) -> Option<DropPlan> {
    let state = played.inventory.state.lock().ok()?;
    let from = CharacterSlot::from_index(request.source_slot)?;
    let to = CharacterSlot::from_index(request.target_slot)?;
    if !matches!(to, CharacterSlot::Backpack(_)) && played.owes_death_item(state.slots.get(&request.source_slot)?.id) {
        return None;
    }
    let source = lookup(&state, from)?.item;
    let bytes = inventory_bytes(Item {
        definition: source.definition,
        instance: source.instance,
    })
    .ok()?;
    if played.inventory.trade.is_reserved()
        || !matches_cursor(&request.item, &bytes)
        || state.pending.is_some()
        || state.economic_operation_is_pending()
    {
        return None;
    }
    let class = ClassKey(character.class.clone());
    let plan = plan_item_move(
        &state.backpack,
        &wearer(character, &class),
        locked,
        ItemMove { from, to },
        |slot| lookup(&state, slot),
    )
    .ok()?;
    let position = |slot| ItemPosition {
        character: character.id,
        slot: match slot {
            CharacterSlot::Equipment(slot) => ItemSlot::Equipment(slot),
            CharacterSlot::Backpack(cell) => ItemSlot::Inventory(cell),
        },
    };
    Some(DropPlan {
        change: storage::ItemMove {
            id: plan.moved,
            from: position(from),
            to: position(to),
        },
        backpack: plan.backpack,
        source: request.source_slot,
        response: MoveItemResult {
            result: 0,
            slot: request.target_slot,
            item: bytes.to_vec(),
        },
    })
}

fn lookup(state: &CharacterInventory, slot: CharacterSlot) -> Option<PositionedItem<'_, ItemId>> {
    let index = match slot {
        CharacterSlot::Equipment(index) => index,
        CharacterSlot::Backpack(index) => index + 12,
    };
    let item = state.slots.get(&index)?;
    let definition = state.catalog.validate_instance(&item.instance).ok()?;
    Some(PositionedItem {
        id: item.id,
        item: EquipmentItem {
            definition,
            instance: &item.instance,
        },
    })
}

pub(crate) fn matches_cursor(cursor: &[u8], actual: &[u8; 7]) -> bool {
    cursor.len() == 7
        && cursor[..2] == actual[..2]
        && cursor[3] & 0x40 == actual[3] & 0x40
        && cursor[5] >> 4 == actual[5] >> 4
}

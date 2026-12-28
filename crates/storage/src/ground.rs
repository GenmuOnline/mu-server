use sqlx::PgConnection;

use crate::error::classify;
use crate::items::read_inventories;
use crate::operations::{lock_operation, outcome, participants, rejection_name};
use crate::{
    Database, InventoryOutcome, InventoryParticipant, InventoryRejection, InventoryResult, ItemId, ItemPosition,
    OperationId, RunId, StorageError, StoredInventory, WorldId,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundLocation {
    pub world: WorldId,
    pub run: RunId,
    pub map: u8,
    pub x: u8,
    pub y: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundExpiry {
    Expired,
    Gone,
    Replaced,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroundTransfer {
    Drop(ItemPosition),
    PickUp(ItemPosition),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundOperation {
    pub id: OperationId,
    pub item: ItemId,
    pub ground: GroundLocation,
    pub transfer: GroundTransfer,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundItem {
    pub id: ItemId,
    pub location: GroundLocation,
    pub definition: String,
    pub level: u8,
    pub durability: u16,
    pub options: Vec<crate::StoredItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroundReconciliation {
    Resolved {
        outcome: InventoryOutcome,
        inventories: Vec<StoredInventory>,
        item: Option<GroundItem>,
    },
    IdConflict,
    NotCommitted,
    Replaced,
}

impl GroundOperation {
    fn position(self) -> ItemPosition {
        match self.transfer {
            GroundTransfer::Drop(position) | GroundTransfer::PickUp(position) => position,
        }
    }

    fn command(self) -> Vec<u8> {
        let mut bytes = vec![1, u8::from(matches!(self.transfer, GroundTransfer::PickUp(_)))];
        bytes.extend(self.item.0.as_bytes());
        bytes.extend(self.ground.world.number().to_be_bytes());
        bytes.extend(self.ground.run.0.as_bytes());
        bytes.extend([self.ground.map, self.ground.x, self.ground.y]);
        let position = self.position();
        bytes.extend(position.character.0.to_be_bytes());
        bytes.push(u8::from(matches!(position.slot, crate::ItemSlot::Inventory(_))));
        bytes.push(position.slot.index());
        bytes
    }
}

impl Database {
    /// Checks that a session still selects this character on the current world run.
    pub async fn owns_selected_character(
        &self,
        participant: InventoryParticipant,
        world: WorldId,
    ) -> Result<bool, StorageError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("owns_selected_character", &error))?;
        owns_world(&mut connection, participant, world, participant.run).await
    }

    /// Validates locked state for a new transfer; retries return the receipt without calling the callback.
    pub async fn apply_ground_operation(
        &self,
        operation: &GroundOperation,
        participant: InventoryParticipant,
        still_current: impl FnOnce(&StoredInventory, Option<&GroundItem>) -> bool,
    ) -> Result<InventoryResult, StorageError> {
        let position = operation.position();
        let Some(selections) = participants::Selections::for_owners(&[participant], &[position.character.0]) else {
            return Ok(InventoryResult::NotPlaying);
        };
        let command = operation.command();
        let mut transaction = self.lock_transaction("apply_ground_operation").await?;
        if let Some(result) = resolve(&mut transaction, operation.id, &command).await? {
            return Ok(result);
        }
        if !participants::lock(&mut transaction, selections).await?
            || !owns_world(
                &mut transaction,
                participant,
                operation.ground.world,
                operation.ground.run,
            )
            .await?
        {
            return Ok(InventoryResult::NotPlaying);
        }
        let result = apply_locked(&mut transaction, operation, still_current).await?;
        record(&mut transaction, *operation, &command, &result).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("apply_ground_operation", &error))?;
        Ok(InventoryResult::Resolved(result))
    }
}

async fn apply_locked(
    connection: &mut PgConnection,
    operation: &GroundOperation,
    still_current: impl FnOnce(&StoredInventory, Option<&GroundItem>) -> bool,
) -> Result<InventoryOutcome, StorageError> {
    let position = operation.position();
    let inventory = read_inventories(connection, &[position.character.0])
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| StorageError::Failed("apply_ground_operation: missing character".into()))?;
    sqlx::query!("SELECT id FROM items WHERE id = $1 FOR UPDATE", operation.item.0)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("apply_ground_operation", &error))?;
    let ground_item = if matches!(operation.transfer, GroundTransfer::PickUp(_)) {
        read_ground_item(connection, operation.item, operation.ground).await?
    } else {
        None
    };
    if let Some(rejection) = reject(operation, &inventory, ground_item.as_ref(), still_current) {
        return Ok(InventoryOutcome::Rejected(rejection));
    }
    let result = if transfer(connection, *operation).await? {
        InventoryOutcome::Applied { created: vec![] }
    } else {
        InventoryOutcome::Rejected(InventoryRejection::StateChanged)
    };
    Ok(result)
}

fn reject(
    operation: &GroundOperation,
    inventory: &StoredInventory,
    ground_item: Option<&GroundItem>,
    still_current: impl FnOnce(&StoredInventory, Option<&GroundItem>) -> bool,
) -> Option<InventoryRejection> {
    let position = operation.position();
    if inventory.has_items_locked {
        Some(InventoryRejection::ItemsLocked)
    } else if !position.slot.is_in_bounds()
        || matches!(
            operation.transfer,
            GroundTransfer::PickUp(ItemPosition {
                slot: crate::ItemSlot::Equipment(_),
                ..
            })
        )
        || !still_current(inventory, ground_item)
    {
        Some(InventoryRejection::InvalidChange)
    } else if !matches_inventory(operation, inventory) {
        Some(InventoryRejection::StateChanged)
    } else {
        None
    }
}

fn matches_inventory(operation: &GroundOperation, inventory: &StoredInventory) -> bool {
    let position = operation.position();
    match operation.transfer {
        GroundTransfer::Drop(_) => inventory
            .items
            .iter()
            .any(|item| item.id == operation.item && item.slot == position.slot),
        GroundTransfer::PickUp(_) => !inventory.items.iter().any(|item| item.slot == position.slot),
    }
}

async fn owns_world(
    connection: &mut PgConnection,
    participant: InventoryParticipant,
    world: WorldId,
    run: RunId,
) -> Result<bool, StorageError> {
    sqlx::query_scalar!(
        "SELECT EXISTS (SELECT 1 FROM account_sessions JOIN worlds ON worlds.id = account_sessions.world_id WHERE account_sessions.token = $1 AND account_sessions.character_id = $2 AND worlds.id = $3 AND worlds.run_id = $4 AND worlds.last_seen_at IS NOT NULL) AS \"valid!\"",
        participant.token.0, participant.character.0, world.number(), run.0,
    ).fetch_one(connection).await.map_err(|error| classify("ground_world", &error))
}

async fn resolve(
    connection: &mut PgConnection,
    id: OperationId,
    command: &[u8],
) -> Result<Option<InventoryResult>, StorageError> {
    lock_operation(connection, id).await?;
    let row = sqlx::query!(
        "SELECT kind, command, outcome, created_items FROM applied_operations WHERE id = $1",
        id.0
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("recover_ground_operation", &error))?;
    row.map(|row| {
        if row.kind != "ground" || row.command != command {
            Ok(InventoryResult::IdConflict)
        } else {
            outcome(&row.outcome, row.created_items).map(InventoryResult::Resolved)
        }
    })
    .transpose()
}

async fn record(
    connection: &mut PgConnection,
    operation: GroundOperation,
    command: &[u8],
    result: &InventoryOutcome,
) -> Result<(), StorageError> {
    let status = match result {
        InventoryOutcome::Applied { .. } => "applied",
        InventoryOutcome::Rejected(rejection) => rejection_name(*rejection),
    };
    sqlx::query!(
        "INSERT INTO applied_operations (id, kind, character_ids, command, outcome) VALUES ($1, 'ground', $2, $3, $4)",
        operation.id.0,
        &[operation.position().character.0],
        command,
        status
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_ground_operation", &error))?;
    Ok(())
}

async fn transfer(connection: &mut PgConnection, operation: GroundOperation) -> Result<bool, StorageError> {
    match operation.transfer {
        GroundTransfer::Drop(_) => drop_item(connection, operation).await,
        GroundTransfer::PickUp(_) => pick_up_item(connection, operation).await,
    }
}

async fn drop_item(connection: &mut PgConnection, operation: GroundOperation) -> Result<bool, StorageError> {
    let position = operation.position();
    let g = operation.ground;
    let coords = [i16::from(g.map), i16::from(g.x), i16::from(g.y)];
    let row = sqlx::query_scalar!(
            "WITH changed AS (UPDATE items SET character_id = NULL, location = 'ground', slot = NULL, death_owed_run = NULL, ground_world_id = $5, ground_run_id = $6, ground_map = ($7::smallint[])[1], ground_x = ($7::smallint[])[2], ground_y = ($7::smallint[])[3] WHERE id = $2 AND character_id = $3 AND location = $4 AND slot = $8 RETURNING id, definition, old.character_id AS from_character_id, old.location AS from_location, old.slot AS from_slot) INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot, to_ground_world_id, to_ground_run_id, to_ground_map, to_ground_x, to_ground_y) SELECT $1, id, 'moved', definition, from_character_id, from_location, from_slot, $5, $6, ($7::smallint[])[1], ($7::smallint[])[2], ($7::smallint[])[3] FROM changed RETURNING item_id",
            operation.id.0, operation.item.0, position.character.0, position.slot.location(), g.world.number(), g.run.0, &coords, i16::from(position.slot.index()),
        ).fetch_optional(connection).await
        .map_err(|error| classify("transfer_ground_item", &error))?;
    Ok(row.is_some())
}

async fn pick_up_item(connection: &mut PgConnection, operation: GroundOperation) -> Result<bool, StorageError> {
    let position = operation.position();
    let g = operation.ground;
    let coords = [i16::from(g.map), i16::from(g.x), i16::from(g.y)];
    let row = sqlx::query_scalar!(
            "WITH changed AS (UPDATE items SET character_id = $3, location = $4, slot = $8, ground_world_id = NULL, ground_run_id = NULL, ground_map = NULL, ground_x = NULL, ground_y = NULL WHERE id = $2 AND location = 'ground' AND ground_world_id = $5 AND ground_run_id = $6 AND ground_map = ($7::smallint[])[1] AND ground_x = ($7::smallint[])[2] AND ground_y = ($7::smallint[])[3] RETURNING id, definition) INSERT INTO item_history_entries (operation_id, item_id, kind, definition, to_character_id, to_location, to_slot, from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) SELECT $1, id, 'moved', definition, $3, $4, $8, $5, $6, ($7::smallint[])[1], ($7::smallint[])[2], ($7::smallint[])[3] FROM changed RETURNING item_id",
            operation.id.0, operation.item.0, position.character.0, position.slot.location(), g.world.number(), g.run.0, &coords, i16::from(position.slot.index()),
        ).fetch_optional(connection).await
        .map_err(|error| classify("transfer_ground_item", &error))?;
    Ok(row.is_some())
}

impl Database {
    /// Removes only the ground item created by the given drop occasion.
    pub async fn expire_ground_item(
        &self,
        item: ItemId,
        ground: GroundLocation,
        drop: OperationId,
    ) -> Result<GroundExpiry, StorageError> {
        let mut transaction = self.lock_transaction("expire_ground_item").await?;
        let valid = sqlx::query_scalar!("SELECT run_id IS NOT DISTINCT FROM $2 AS \"valid!\" FROM worlds WHERE id = $1 AND last_seen_at IS NOT NULL FOR SHARE", ground.world.number(), ground.run.0)
            .fetch_optional(&mut *transaction).await.map_err(|error| classify("expire_ground_item", &error))?;
        if valid != Some(true) {
            return Ok(GroundExpiry::Replaced);
        }
        let latest = latest_ground_history(&mut transaction, item).await?;
        if latest != Some(drop.0) {
            return Ok(GroundExpiry::Gone);
        }
        let removed = remove_expired(&mut transaction, item, ground, drop).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("expire_ground_item", &error))?;
        Ok(if removed {
            GroundExpiry::Expired
        } else {
            GroundExpiry::Gone
        })
    }
}

async fn latest_ground_history(
    connection: &mut PgConnection,
    item: ItemId,
) -> Result<Option<uuid::Uuid>, StorageError> {
    sqlx::query!("SELECT id FROM items WHERE id = $1 FOR UPDATE", item.0)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("expire_ground_item", &error))?;
    // A fresh READ COMMITTED snapshot sees transfers committed while the item lock was pending.
    let latest = sqlx::query_scalar!(
        "SELECT operation_id FROM item_history_entries WHERE item_id = $1 ORDER BY id DESC LIMIT 1",
        item.0
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| classify("expire_ground_item", &error))?;
    Ok(latest)
}

async fn remove_expired(
    connection: &mut PgConnection,
    item: ItemId,
    ground: GroundLocation,
    drop: OperationId,
) -> Result<bool, StorageError> {
    let coords = [i16::from(ground.map), i16::from(ground.x), i16::from(ground.y)];
    let command = [
        b"expiry".as_slice(),
        item.0.as_bytes(),
        &ground.world.number().to_be_bytes(),
        ground.run.0.as_bytes(),
        &[ground.map, ground.x, ground.y],
        drop.0.as_bytes(),
    ]
    .concat();
    let removed = sqlx::query_scalar!(
        "WITH removed AS (DELETE FROM items WHERE id = $1 AND location = 'ground' AND ground_world_id = $2 AND ground_run_id = $3 AND ground_map = ($4::smallint[])[1] AND ground_x = ($4::smallint[])[2] AND ground_y = ($4::smallint[])[3] RETURNING *), operation AS (INSERT INTO applied_operations (id, kind, character_ids, command, outcome) SELECT uuidv7(), 'ground_cleanup', '{}'::bigint[], $5, 'applied' WHERE EXISTS (SELECT 1 FROM removed) RETURNING id) INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) SELECT operation.id, removed.id, 'destroyed', removed.definition, removed.ground_world_id, removed.ground_run_id, removed.ground_map, removed.ground_x, removed.ground_y FROM removed CROSS JOIN operation RETURNING item_id",
        item.0, ground.world.number(), ground.run.0, &coords, &command,
    ).fetch_optional(connection).await.map_err(|error| classify("expire_ground_item", &error))?;
    Ok(removed.is_some())
}

impl Database {
    /// Deletes and records prior runs' ground items only while this run still owns the world.
    pub async fn clear_ground_of(&self, world: WorldId, run: RunId) -> Result<crate::Renewal, StorageError> {
        let mut transaction = self.lock_transaction("clear_ground_of").await?;
        let valid = sqlx::query_scalar!("SELECT run_id IS NOT DISTINCT FROM $2 AS \"valid!\" FROM worlds WHERE id = $1 AND last_seen_at IS NOT NULL FOR UPDATE", world.number(), run.0)
            .fetch_optional(&mut *transaction).await.map_err(|error| classify("clear_ground_of", &error))?;
        if valid != Some(true) {
            return Ok(crate::Renewal::Replaced);
        }
        sqlx::query!(
            "WITH removed AS (DELETE FROM items WHERE location = 'ground' AND ground_world_id = $1 AND ground_run_id <> $2 RETURNING *), operation AS (INSERT INTO applied_operations (id, kind, character_ids, command, outcome) SELECT uuidv7(), 'ground_cleanup', '{}'::bigint[], $3, 'applied' WHERE EXISTS (SELECT 1 FROM removed) RETURNING id) INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_ground_world_id, from_ground_run_id, from_ground_map, from_ground_x, from_ground_y) SELECT operation.id, removed.id, 'destroyed', removed.definition, removed.ground_world_id, removed.ground_run_id, removed.ground_map, removed.ground_x, removed.ground_y FROM removed CROSS JOIN operation",
            world.number(), run.0, &[world.number().to_be_bytes().as_slice(), run.0.as_bytes()].concat(),
        ).execute(&mut *transaction).await.map_err(|error| classify("clear_ground_of", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("clear_ground_of", &error))?;
        Ok(crate::Renewal::Renewed)
    }
}

impl Database {
    /// Resolves a receipt and reads the affected inventory and item while their rows are locked.
    pub async fn reconcile_ground_operation(
        &self,
        operation: &GroundOperation,
    ) -> Result<GroundReconciliation, StorageError> {
        let mut transaction = self.lock_transaction("reconcile_ground_operation").await?;
        let result = resolve(&mut transaction, operation.id, &operation.command()).await?;
        let Some(result) = result else {
            return Ok(GroundReconciliation::NotCommitted);
        };
        let InventoryResult::Resolved(outcome) = result else {
            return Ok(GroundReconciliation::IdConflict);
        };
        let ground = operation.ground;
        let valid = sqlx::query_scalar!("SELECT run_id IS NOT DISTINCT FROM $2 AS \"valid!\" FROM worlds WHERE id = $1 AND last_seen_at IS NOT NULL FOR SHARE", ground.world.number(), ground.run.0)
            .fetch_optional(&mut *transaction).await.map_err(|error| classify("reconcile_ground_operation", &error))?;
        if valid != Some(true) {
            return Ok(GroundReconciliation::Replaced);
        }
        lock_reconciliation(&mut transaction, operation).await?;
        let item = read_ground_item(&mut transaction, operation.item, ground).await?;
        let inventories = read_inventories(&mut transaction, &[operation.position().character.0]).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("reconcile_ground_operation", &error))?;
        Ok(GroundReconciliation::Resolved {
            outcome,
            inventories,
            item,
        })
    }
}

async fn lock_reconciliation(connection: &mut PgConnection, operation: &GroundOperation) -> Result<(), StorageError> {
    sqlx::query!(
        "SELECT id FROM characters WHERE id = $1 FOR NO KEY UPDATE",
        operation.position().character.0
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(|error| classify("reconcile_ground_operation", &error))?;
    sqlx::query!("SELECT id FROM items WHERE id = $1 FOR UPDATE", operation.item.0)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("reconcile_ground_operation", &error))?;
    Ok(())
}

async fn read_ground_item(
    connection: &mut PgConnection,
    item: ItemId,
    ground: GroundLocation,
) -> Result<Option<GroundItem>, StorageError> {
    let rows = sqlx::query!(
        r#"SELECT items.definition, items.level, items.durability, items.ground_map AS "map!", items.ground_x AS "x!", items.ground_y AS "y!", item_options.definition AS "option_definition?", item_options.rank AS "option_rank?"
           FROM items LEFT JOIN item_options ON item_options.item_id = items.id
           WHERE items.id = $1 AND items.location = 'ground' AND items.ground_world_id = $2 AND items.ground_run_id = $3
           ORDER BY item_options.definition"#,
        item.0, ground.world.number(), ground.run.0,
    ).fetch_all(connection).await.map_err(|error| classify("read_ground_item", &error))?;
    let Some(first) = rows.first() else {
        return Ok(None);
    };
    let integer = |column: &str| StorageError::Failed(format!("read_ground_item: {column} is out of range"));
    let mut result = GroundItem {
        id: item,
        location: GroundLocation {
            world: ground.world,
            run: ground.run,
            map: u8::try_from(first.map).map_err(|_| integer("map"))?,
            x: u8::try_from(first.x).map_err(|_| integer("x"))?,
            y: u8::try_from(first.y).map_err(|_| integer("y"))?,
        },
        definition: first.definition.clone(),
        level: u8::try_from(first.level).map_err(|_| integer("level"))?,
        durability: u16::try_from(first.durability).map_err(|_| integer("durability"))?,
        options: vec![],
    };
    for row in rows {
        if let Some(definition) = row.option_definition {
            let rank = row.option_rank.ok_or_else(|| integer("option rank"))?;
            result.options.push(crate::StoredItemOption {
                definition,
                rank: u8::try_from(rank).map_err(|_| integer("option rank"))?,
            });
        }
    }
    Ok(Some(result))
}

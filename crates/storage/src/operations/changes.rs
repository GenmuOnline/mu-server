use std::collections::BTreeSet;

use sqlx::PgConnection;

use super::{
    InventoryChange, InventoryOperation, InventoryRejection, ItemModification, ItemMove, ItemPosition, ZenChange,
    vault_zen,
};
use crate::characters::skills;
use crate::error::classify;
use crate::items::{insert_item, insert_options};
use crate::{
    CharacterId, DeathSave, DeathWrite, ItemId, OperationId, StorageError, StoredInventory, StoredItem,
    StoredItemOption, StoredSkill,
};

pub(super) fn validate(changes: &[InventoryChange], inventories: &[StoredInventory]) -> Result<(), InventoryRejection> {
    let mut items = BTreeSet::new();
    let mut balances = BTreeSet::new();
    let mut versions = BTreeSet::new();
    let mut snapshots = BTreeSet::new();
    if vault_zen::repeats_owner(changes) || skills::teaches_more_than_once(changes) {
        return Err(InventoryRejection::InvalidChange);
    }
    for change in changes {
        if change.item_id().is_some_and(|id| !items.insert(id)) {
            return Err(InventoryRejection::InvalidChange);
        }
        if let InventoryChange::SetZen(balance) = change
            && !balances.insert(balance.character.0)
        {
            return Err(InventoryRejection::InvalidChange);
        }
        if let InventoryChange::CheckVersion { character, .. }
        | InventoryChange::AdvanceVersion { character, .. }
        | InventoryChange::SaveDeath { character, .. } = change
            && !versions.insert(character.0)
        {
            return Err(InventoryRejection::InvalidChange);
        }
        if let InventoryChange::CheckItem(item) = change
            && !snapshots.insert(item.id)
        {
            return Err(InventoryRejection::InvalidChange);
        }
        validate_change(change, inventories)?;
    }
    Ok(())
}

impl InventoryChange {
    fn item_id(&self) -> Option<ItemId> {
        match self {
            Self::Move(movement) => Some(movement.id),
            Self::Destroy { id, .. } | Self::LearnSkill { id, .. } => Some(*id),
            Self::Modify(modification) => Some(modification.id),
            Self::Create { .. }
            | Self::SetZen(_)
            | Self::SetVaultZen(_)
            | Self::SaveDeath { .. }
            | Self::CheckVersion { .. }
            | Self::AdvanceVersion { .. }
            | Self::CheckItem(_) => None,
        }
    }
}

fn validate_change(change: &InventoryChange, inventories: &[StoredInventory]) -> Result<(), InventoryRejection> {
    match change {
        InventoryChange::CheckVersion { character, .. }
        | InventoryChange::AdvanceVersion { character, .. }
        | InventoryChange::SaveDeath { character, .. } => {
            inventory(inventories, *character)?;
        }
        InventoryChange::CheckItem(expected) => {
            if !has_valid_name(&expected.definition) || !has_valid_options(&expected.attributes.options) {
                return Err(InventoryRejection::InvalidChange);
            }
            let item = item_at(inventories, expected.at, expected.id)?;
            if item.definition != expected.definition || !same_attributes(item, &expected.attributes) {
                return Err(InventoryRejection::StateChanged);
            }
        }
        InventoryChange::Move(movement) => {
            if !movement.to.slot.is_in_bounds() {
                return Err(InventoryRejection::InvalidChange);
            }
            item_at(inventories, movement.from, movement.id)?;
            unlocked(inventories, movement.to.character)?;
        }
        InventoryChange::Create { character, item } => {
            unlocked(inventories, *character)?;
            if !item.slot.is_in_bounds() || !has_valid_name(&item.definition) || !has_valid_options(&item.options) {
                return Err(InventoryRejection::InvalidChange);
            }
        }
        InventoryChange::Destroy { id, at } | InventoryChange::LearnSkill { id, at, .. } => {
            item_at(inventories, *at, *id)?;
        }
        InventoryChange::Modify(change) => {
            validate_modification(change, inventories)?;
        }
        InventoryChange::SetZen(change) => {
            validate_balance(*change, inventories)?;
        }
        InventoryChange::SetVaultZen(change) => {
            inventory(inventories, change.character)?;
            vault_zen::validate(change)?;
        }
    }
    Ok(())
}

fn inventory(inventories: &[StoredInventory], character: CharacterId) -> Result<&StoredInventory, InventoryRejection> {
    inventories
        .iter()
        .find(|inventory| inventory.character == character)
        .ok_or(InventoryRejection::StateChanged)
}

fn unlocked(inventories: &[StoredInventory], character: CharacterId) -> Result<&StoredInventory, InventoryRejection> {
    let inventory = inventory(inventories, character)?;
    if inventory.has_items_locked {
        return Err(InventoryRejection::ItemsLocked);
    }
    Ok(inventory)
}

fn item_at(
    inventories: &[StoredInventory],
    position: ItemPosition,
    item_id: ItemId,
) -> Result<&StoredItem, InventoryRejection> {
    unlocked(inventories, position.character)?
        .items
        .iter()
        .find(|item| item.id == item_id && item.slot == position.slot)
        .ok_or(InventoryRejection::StateChanged)
}

fn validate_modification(change: &ItemModification, inventories: &[StoredInventory]) -> Result<(), InventoryRejection> {
    if !has_valid_options(&change.attributes.options) || !has_valid_options(&change.expected.options) {
        return Err(InventoryRejection::InvalidChange);
    }
    let item = item_at(inventories, change.at, change.id)?;
    if !same_attributes(item, &change.expected) {
        return Err(InventoryRejection::StateChanged);
    }
    Ok(())
}

fn same_attributes(item: &StoredItem, expected: &super::ItemAttributes) -> bool {
    item.level == expected.level
        && item.durability == expected.durability
        && item.options.len() == expected.options.len()
        && expected.options.iter().all(|option| item.options.contains(option))
}

fn validate_balance(change: ZenChange, inventories: &[StoredInventory]) -> Result<(), InventoryRejection> {
    if i64::try_from(change.balance).is_err() {
        return Err(InventoryRejection::InvalidChange);
    }
    if inventory(inventories, change.character)?.zen != change.expected {
        return Err(InventoryRejection::StateChanged);
    }
    Ok(())
}

fn has_valid_options(options: &[StoredItemOption]) -> bool {
    let mut names = BTreeSet::new();
    options
        .iter()
        .all(|option| option.rank > 0 && has_valid_name(&option.definition) && names.insert(&option.definition))
}

fn has_valid_name(value: &str) -> bool {
    value.as_bytes().split_first().is_some_and(|(first, rest)| {
        first.is_ascii_lowercase()
            && rest
                .iter()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_')
    })
}

pub(super) async fn versions_current(
    connection: &mut PgConnection,
    changes: &[InventoryChange],
) -> Result<bool, StorageError> {
    for change in changes {
        let (InventoryChange::CheckVersion {
            character,
            account,
            expected,
        }
        | InventoryChange::AdvanceVersion {
            character,
            account,
            expected,
        }
        | InventoryChange::SaveDeath {
            character,
            save: DeathWrite { account, expected, .. },
        }) = change
        else {
            continue;
        };
        let row = sqlx::query!(
            "SELECT save_version, map_number, position_x, position_y, facing_direction
             FROM characters
             WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL",
            character.0,
            account.0,
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("check_inventory_version", &error))?;
        if row.is_none_or(|row| row.save_version != expected.0) {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) async fn write(
    connection: &mut PgConnection,
    operation: &InventoryOperation,
) -> Result<Vec<ItemId>, StorageError> {
    let mut created = Vec::new();
    for change in &operation.changes {
        created.extend(write_change(connection, operation.id, change).await?);
    }
    Ok(created)
}

async fn write_change(
    connection: &mut PgConnection,
    operation: OperationId,
    change: &InventoryChange,
) -> Result<Option<ItemId>, StorageError> {
    let written = match change {
        InventoryChange::CheckVersion { .. } | InventoryChange::CheckItem(_) => Ok(()),
        InventoryChange::AdvanceVersion { character, .. } => advance_version(connection, *character).await,
        InventoryChange::Move(movement) => move_item(connection, operation, *movement).await,
        InventoryChange::Create { character, item } => {
            return insert_item(connection, operation, *character, item).await.map(Some);
        }
        InventoryChange::Destroy { id, .. } => destroy_item(connection, operation, *id).await,
        InventoryChange::Modify(modification) => modify_item(connection, operation, modification).await,
        InventoryChange::SetZen(balance) => set_zen(connection, *balance).await,
        InventoryChange::SetVaultZen(change) => vault_zen::write(connection, change).await,
        InventoryChange::SaveDeath { character, save } => write_death_save(connection, *character, save.save).await,
        InventoryChange::LearnSkill { id, at, skill } => learn_skill(connection, operation, *id, *at, skill).await,
    };
    written.map(|()| None)
}

async fn learn_skill(
    connection: &mut PgConnection,
    operation: OperationId,
    item: ItemId,
    at: ItemPosition,
    skill: &StoredSkill,
) -> Result<(), StorageError> {
    destroy_item(connection, operation, item).await?;
    skills::insert_skill(connection, at.character, skill).await
}

async fn write_death_save(
    connection: &mut PgConnection,
    character: CharacterId,
    save: DeathSave,
) -> Result<(), StorageError> {
    let position = save.position;
    let location = [position.map_number, position.x, position.y, position.facing_direction].map(i16::from);
    let points = save.stat_points.map(crate::StatPoints::columns);
    let condition = save.condition;
    let experience = condition
        .experience
        .map(i64::try_from)
        .transpose()
        .map_err(|_| StorageError::Failed("write_death_save: experience out of range".into()))?;
    sqlx::query_scalar!(
        "UPDATE characters
         SET map_number = ($2::smallint[])[1], position_x = ($2::smallint[])[2],
             position_y = ($2::smallint[])[3], facing_direction = ($2::smallint[])[4],
             experience = COALESCE($3, experience), current_health = $4, current_mana = $5, level = $6,
             strength = COALESCE(($7::integer[])[2], strength), agility = COALESCE(($7::integer[])[3], agility),
             vitality = COALESCE(($7::integer[])[4], vitality), energy = COALESCE(($7::integer[])[5], energy),
             command = COALESCE(($7::integer[])[6], command),
             unspent_stat_points = COALESCE(($7::integer[])[7], unspent_stat_points)
         WHERE id = $1 RETURNING id",
        character.0,
        &location,
        experience,
        condition.health,
        condition.mana,
        i32::from(save.level),
        points.as_ref().map(<[i32; 7]>::as_slice),
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| classify("write_death_save", &error))?;
    advance_version(connection, character).await
}

// The version was checked under the owner lock in this transaction.
async fn advance_version(connection: &mut PgConnection, character: CharacterId) -> Result<(), StorageError> {
    sqlx::query_scalar!(
        "UPDATE characters SET save_version = save_version + 1 WHERE id = $1 RETURNING id",
        character.0
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("advance_character_version", &error))?;
    Ok(())
}

async fn move_item(
    connection: &mut PgConnection,
    operation: OperationId,
    movement: ItemMove,
) -> Result<(), StorageError> {
    sqlx::query_scalar!(
        "WITH moved AS (
             UPDATE items SET character_id = $3, location = $4, slot = $5 WHERE id = $2
             RETURNING id, definition, old.character_id AS from_character_id, old.location AS from_location,
                       old.slot AS from_slot, new.character_id, new.location, new.slot
         )
         INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot,
                                   to_character_id, to_location, to_slot)
         SELECT $1, id, 'moved', definition, from_character_id, from_location, from_slot, character_id, location, slot
         FROM moved RETURNING item_id",
        operation.0,
        movement.id.0,
        movement.to.character.0,
        movement.to.slot.location(),
        i16::from(movement.to.slot.index()),
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("move_item", &error))?;
    Ok(())
}

async fn modify_item(
    connection: &mut PgConnection,
    operation: OperationId,
    change: &ItemModification,
) -> Result<(), StorageError> {
    sqlx::query_scalar!(
        "WITH modified AS (UPDATE items SET level = $3, durability = $4 WHERE id = $2 RETURNING *)
         INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot,
                                   to_character_id, to_location, to_slot)
         SELECT $1, id, 'modified', definition, character_id, location, slot, character_id, location, slot
         FROM modified RETURNING item_id",
        operation.0,
        change.id.0,
        i16::from(change.attributes.level),
        i32::from(change.attributes.durability),
    )
    .fetch_one(&mut *connection)
    .await
    .map_err(|error| classify("modify_item", &error))?;
    sqlx::query!("DELETE FROM item_options WHERE item_id = $1", change.id.0)
        .execute(&mut *connection)
        .await
        .map_err(|error| classify("replace_item_options", &error))?;
    insert_options(connection, change.id, &change.attributes.options).await
}

async fn destroy_item(connection: &mut PgConnection, operation: OperationId, item: ItemId) -> Result<(), StorageError> {
    sqlx::query_scalar!(
        "WITH destroyed AS (DELETE FROM items WHERE id = $2 RETURNING *)
         INSERT INTO item_history_entries (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot)
         SELECT $1, id, 'destroyed', definition, character_id, location, slot FROM destroyed RETURNING item_id",
        operation.0,
        item.0,
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("destroy_item", &error))?;
    Ok(())
}

async fn set_zen(connection: &mut PgConnection, change: ZenChange) -> Result<(), StorageError> {
    let balance =
        i64::try_from(change.balance).map_err(|_| StorageError::Failed("set_zen: balance is out of range".into()))?;
    sqlx::query_scalar!(
        "UPDATE characters SET zen = $2 WHERE id = $1 RETURNING id",
        change.character.0,
        balance
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("set_zen", &error))?;
    Ok(())
}

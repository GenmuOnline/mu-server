use sqlx::PgConnection;

use crate::error::classify;
use crate::items::insert_item;
use crate::operations::lock_operation;
use crate::{CharacterId, Database, NewItem, OperationId, StorageError};

pub(super) async fn grant_starter_items(
    connection: &mut PgConnection,
    operation: OperationId,
    character: CharacterId,
    items: &[NewItem],
) -> Result<(), StorageError> {
    let mut created = Vec::with_capacity(items.len());
    for item in items {
        created.push(insert_item(connection, operation, character, item).await?.0);
    }
    sqlx::query!(
        "INSERT INTO applied_operations (id, kind, character_ids, command, outcome, created_items)
         VALUES ($1, 'starter_items', ARRAY[$2::bigint], '', 'applied', $3)",
        operation.0,
        character.0,
        &created,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_starter_items", &error))?;
    Ok(())
}

pub(super) async fn creation_committed(
    database: &Database,
    operation: OperationId,
    character: CharacterId,
) -> Result<bool, StorageError> {
    let mut transaction = database.lock_transaction("recover_character_creation").await?;
    lock_operation(&mut transaction, operation).await?;
    let committed = sqlx::query_scalar!(
        r#"SELECT EXISTS (
               SELECT 1 FROM applied_operations
               WHERE id = $1 AND kind = 'starter_items' AND character_ids = ARRAY[$2::bigint] AND outcome = 'applied'
           ) AS "committed!""#,
        operation.0,
        character.0,
    )
    .fetch_one(&mut *transaction)
    .await
    .map_err(|error| classify("recover_character_creation", &error))?;
    Ok(committed)
}

pub(super) async fn purge_items(connection: &mut PgConnection, characters: &[i64]) -> Result<(), StorageError> {
    sqlx::query!(
        "WITH purged AS (
             DELETE FROM items WHERE character_id = ANY($1)
             RETURNING id, definition, character_id, location, slot
         ), operations AS (
             INSERT INTO applied_operations (kind, character_ids, command, outcome)
             SELECT 'character_purge', ARRAY[character_id], '', 'applied' FROM purged GROUP BY character_id
             RETURNING id, character_ids[1] AS character_id
         )
         INSERT INTO item_history_entries
             (operation_id, item_id, kind, definition, from_character_id, from_location, from_slot)
         SELECT operations.id, purged.id, 'purged', purged.definition, purged.character_id, purged.location, purged.slot
         FROM purged JOIN operations USING (character_id)",
        characters,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("purge_character_items", &error))?;
    Ok(())
}

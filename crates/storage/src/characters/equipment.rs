use sqlx::PgConnection;

use super::{CharacterCreationRecovery, SummaryRow};
use crate::error::classify;
use crate::items::insert_item;
use crate::{AccountId, CharacterId, NewItem, OperationId, StorageError};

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
         SELECT $1, 'starter_items', ARRAY[id],
                convert_to(jsonb_build_object('slot', slot, 'class', class, 'level', level, 'is_blocked', is_blocked)::text, 'UTF8'),
                'applied', $3
         FROM characters WHERE id = $2",
        operation.0,
        character.0,
        &created,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("record_starter_items", &error))?;
    Ok(())
}

pub(super) async fn recover_creation(
    connection: &mut PgConnection,
    operation: OperationId,
    account: AccountId,
) -> Result<CharacterCreationRecovery, StorageError> {
    let recorded = sqlx::query!(
        r#"SELECT characters.id AS "id?", characters.name AS "name?", original.slot AS "slot?",
                  original.class AS "class?", original.level AS "level?", original.is_blocked AS "is_blocked?"
           FROM applied_operations AS operations
           LEFT JOIN characters ON characters.id = operations.character_ids[1]
              AND characters.account_id = $2 AND characters.deleted_at IS NULL
           LEFT JOIN LATERAL jsonb_to_record(NULLIF(convert_from(operations.command, 'UTF8'), '')::jsonb)
               AS original(slot smallint, class text, level integer, is_blocked boolean) ON true
           WHERE operations.id = $1 AND operations.kind = 'starter_items' AND operations.outcome = 'applied'"#,
        operation.0,
        account.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("recover_character_creation", &error))?;
    let Some(recorded) = recorded else {
        return Ok(CharacterCreationRecovery::NotCommitted);
    };
    let (Some(id), Some(name), Some(slot), Some(class), Some(level), Some(is_blocked)) = (
        recorded.id,
        recorded.name,
        recorded.slot,
        recorded.class,
        recorded.level,
        recorded.is_blocked,
    ) else {
        return Ok(CharacterCreationRecovery::Unknown);
    };
    SummaryRow {
        id,
        name,
        slot,
        class,
        level,
        is_blocked,
    }
    .read()
    .map(CharacterCreationRecovery::Created)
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

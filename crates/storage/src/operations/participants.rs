use sqlx::PgConnection;
use uuid::Uuid;

use super::InventoryParticipant;
use crate::StorageError;
use crate::error::classify;

pub(super) async fn lock(
    connection: &mut PgConnection,
    participants: &[InventoryParticipant],
    owners: &[i64],
) -> Result<bool, StorageError> {
    let mut selections = Selections::new(participants);
    if selections.characters != owners {
        return Ok(false);
    }
    // Session changes also lock the world or account before locking the session.
    selections.worlds = lock_worlds(connection, &selections).await?;
    lock_accounts(connection, owners).await?;
    if lock_sessions(connection, &selections).await? != owners.len() {
        return Ok(false);
    }
    let characters = sqlx::query_scalar!(
        "SELECT id FROM characters WHERE id = ANY($1) AND deleted_at IS NULL ORDER BY id FOR NO KEY UPDATE",
        owners,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_item_owners", &error))?;
    Ok(characters == owners)
}

struct Selections {
    tokens: Vec<Uuid>,
    runs: Vec<Uuid>,
    characters: Vec<i64>,
    worlds: Vec<i16>,
}

impl Selections {
    fn new(participants: &[InventoryParticipant]) -> Self {
        let mut selections = Self {
            characters: Vec::new(),
            runs: Vec::new(),
            tokens: Vec::new(),
            worlds: Vec::new(),
        };
        let mut participants = participants.to_vec();
        participants.sort_unstable_by_key(|participant| participant.character.0);
        for participant in participants {
            selections.characters.push(participant.character.0);
            selections.runs.push(participant.run.0);
            selections.tokens.push(participant.token.0);
        }
        selections
    }
}

async fn lock_worlds(connection: &mut PgConnection, selections: &Selections) -> Result<Vec<i16>, StorageError> {
    sqlx::query_scalar!(
        "SELECT worlds.id FROM worlds WHERE last_seen_at IS NOT NULL AND EXISTS (
             SELECT 1 FROM unnest($1::uuid[], $2::uuid[]) AS wanted(token, run_id)
             JOIN account_sessions USING (token)
             WHERE account_sessions.world_id = worlds.id AND wanted.run_id = worlds.run_id
         ) ORDER BY worlds.id FOR SHARE",
        &selections.tokens,
        &selections.runs,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_inventory_worlds", &error))
}

async fn lock_accounts(connection: &mut PgConnection, owners: &[i64]) -> Result<(), StorageError> {
    sqlx::query!(
        "SELECT accounts.id FROM accounts WHERE EXISTS (
             SELECT 1 FROM characters WHERE characters.id = ANY($1) AND characters.account_id = accounts.id
         ) ORDER BY accounts.id FOR SHARE",
        owners,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_inventory_accounts", &error))?;
    Ok(())
}

async fn lock_sessions(connection: &mut PgConnection, selections: &Selections) -> Result<usize, StorageError> {
    let accounts = sqlx::query_scalar!(
        "SELECT sessions.account_id
         FROM unnest($1::uuid[], $2::uuid[], $3::bigint[]) AS wanted(token, run_id, character_id)
         JOIN account_sessions sessions USING (token, character_id)
         JOIN worlds ON worlds.id = sessions.world_id AND worlds.run_id = wanted.run_id
         WHERE worlds.id = ANY($4) AND worlds.last_seen_at IS NOT NULL
         ORDER BY sessions.account_id FOR UPDATE OF sessions",
        &selections.tokens,
        &selections.runs,
        &selections.characters,
        &selections.worlds,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_inventory_sessions", &error))?;
    Ok(accounts.len())
}

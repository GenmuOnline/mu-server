use sqlx::PgConnection;

use crate::error::classify;
use crate::{AccountId, CharacterId, Database, RunId, SaveVersion, SessionToken, StorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterPosition {
    pub map_number: u8,
    pub x: u8,
    pub y: u8,
    pub facing_direction: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionSave {
    pub character: CharacterId,
    pub expected: SaveVersion,
    pub position: CharacterPosition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterSave {
    KeepPlaying,
    ReturnToSelection,
    CloseSession,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveResult {
    Saved(SaveVersion),
    /// The character has a newer saved position.
    Stale,
    /// The world, the session or the selected character changed.
    NotPlaying,
}

impl Database {
    /// Commits the position and the requested session change together.
    pub async fn save_position(
        &self,
        run: RunId,
        token: SessionToken,
        save: PositionSave,
        after: AfterSave,
    ) -> Result<SaveResult, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("save_position", &error))?;
        let Some(owner) = lock_selection(&mut transaction, run, token, save.character).await? else {
            return Ok(SaveResult::NotPlaying);
        };
        let Some(version) = write_position(&mut transaction, owner, save).await? else {
            return Ok(SaveResult::Stale);
        };
        finish_session(&mut transaction, token, after).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("save_position", &error))?;
        Ok(SaveResult::Saved(version))
    }
}

async fn lock_selection(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    character: CharacterId,
) -> Result<Option<AccountId>, StorageError> {
    // Lock the world before the selection, in the same order as a takeover.
    sqlx::query_scalar!(
        "WITH running AS (
             SELECT id FROM worlds
             WHERE id = (SELECT world_id FROM account_sessions WHERE token = $1)
               AND run_id = $2 AND last_seen_at IS NOT NULL
             FOR SHARE
         )
         SELECT account_id FROM account_sessions
         WHERE token = $1 AND character_id = $3 AND world_id = (SELECT id FROM running)
         FOR UPDATE",
        token.0,
        run.0,
        character.0,
    )
    .fetch_optional(connection)
    .await
    .map(|owner| owner.map(AccountId))
    .map_err(|error| classify("save_position", &error))
}

async fn write_position(
    connection: &mut PgConnection,
    owner: AccountId,
    save: PositionSave,
) -> Result<Option<SaveVersion>, StorageError> {
    let position = save.position;
    sqlx::query_scalar!(
        "UPDATE characters
         SET map_number = $4, position_x = $5, position_y = $6, facing_direction = $7,
             save_version = save_version + 1
         WHERE id = $1 AND account_id = $2 AND save_version = $3 AND deleted_at IS NULL
         RETURNING save_version",
        save.character.0,
        owner.0,
        save.expected.0,
        i16::from(position.map_number),
        i16::from(position.x),
        i16::from(position.y),
        i16::from(position.facing_direction),
    )
    .fetch_optional(connection)
    .await
    .map(|version| version.map(SaveVersion))
    .map_err(|error| classify("save_position", &error))
}

async fn finish_session(
    connection: &mut PgConnection,
    token: SessionToken,
    after: AfterSave,
) -> Result<(), StorageError> {
    let changed = match after {
        AfterSave::KeepPlaying => return Ok(()),
        AfterSave::ReturnToSelection => {
            sqlx::query!(
                "UPDATE account_sessions SET character_id = NULL WHERE token = $1",
                token.0
            )
            .execute(connection)
            .await
        }
        AfterSave::CloseSession => {
            sqlx::query!("DELETE FROM account_sessions WHERE token = $1", token.0)
                .execute(connection)
                .await
        }
    }
    .map_err(|error| classify("save_position", &error))?;
    if changed.rows_affected() != 1 {
        return Err(StorageError::Failed(
            "save_position: the selected session could not be released".to_owned(),
        ));
    }
    Ok(())
}

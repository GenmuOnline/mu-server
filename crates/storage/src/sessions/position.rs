use sqlx::{PgConnection, Postgres, Transaction};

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
    /// The stored revision conflicts with this request.
    Stale,
    /// The world, the session or the selected character changed.
    NotPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// The expected revision is still current, so the caller can retry.
    NotCommitted,
    /// The next revision contains the attempted position.
    Committed(SaveVersion),
    /// The revision or the position conflicts with this attempt.
    Stale,
    /// Losing the selection alone cannot confirm a requested exit.
    NotPlaying,
}

impl Database {
    async fn position_transaction(&self, operation: &str) -> Result<Transaction<'static, Postgres>, StorageError> {
        let mut transaction = self
            .pool
            .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
            .await
            .map_err(|error| classify(operation, &error))?;
        // A cancelled query can still hold the world lock and stall the heartbeat in PostgreSQL.
        let wait = self.pool.options().get_acquire_timeout();
        let milliseconds = i32::try_from(wait.as_millis()).unwrap_or(i32::MAX).max(1);
        sqlx::query!("SELECT set_config('lock_timeout', $1, true)", milliseconds.to_string())
            .fetch_one(&mut *transaction)
            .await
            .map_err(|error| classify(operation, &error))?;
        Ok(transaction)
    }

    /// Commits the position and the requested session change together.
    pub async fn save_position(
        &self,
        run: RunId,
        token: SessionToken,
        save: PositionSave,
        after: AfterSave,
    ) -> Result<SaveResult, StorageError> {
        let mut transaction = self.position_transaction("save_position").await?;
        let Some(owner) = lock_selection(&mut transaction, run, token, save.character, "save_position").await? else {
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

    /// Resolves an uncertain save without writing or releasing the session.
    pub async fn recover_position(
        &self,
        run: RunId,
        token: SessionToken,
        attempted: PositionSave,
    ) -> Result<Recovery, StorageError> {
        let mut transaction = self.position_transaction("recover_position").await?;
        let Some(owner) = lock_selection(&mut transaction, run, token, attempted.character, "recover_position").await?
        else {
            return Ok(Recovery::NotPlaying);
        };
        // A separate statement sees the commit that released the selection lock.
        let stored = sqlx::query!(
            "SELECT save_version, map_number, position_x, position_y, facing_direction
             FROM characters
             WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL",
            attempted.character.0,
            owner.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("recover_position", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("recover_position", &error))?;
        let Some(stored) = stored else {
            return Ok(Recovery::NotPlaying);
        };
        let actual = SaveVersion(stored.save_version);
        if actual == attempted.expected {
            return Ok(Recovery::NotCommitted);
        }
        let position = attempted.position;
        let matches = stored.map_number == i16::from(position.map_number)
            && stored.position_x == i16::from(position.x)
            && stored.position_y == i16::from(position.y)
            && stored.facing_direction == i16::from(position.facing_direction);
        if actual.immediately_follows(attempted.expected) && matches {
            Ok(Recovery::Committed(actual))
        } else {
            Ok(Recovery::Stale)
        }
    }
}

async fn lock_selection(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    character: CharacterId,
    operation: &str,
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
    .map_err(|error| classify(operation, &error))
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

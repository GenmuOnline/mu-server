use std::fmt;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::accounts::AccountId;
use crate::characters::CharacterId;
use crate::database::Database;
use crate::error::{StorageError, classify};
use crate::worlds::{RunId, WorldId, seconds};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SessionToken(Uuid);

impl fmt::Debug for SessionToken {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("SessionToken").finish_non_exhaustive()
    }
}

/// The session and world heartbeat seen when an account was already connected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionObservation {
    token: SessionToken,
    world: WorldId,
    run: Option<Uuid>,
    heartbeat: Option<Vec<u8>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opening {
    Opened(SessionToken),
    AlreadyOpen {
        world: WorldId,
        world_seconds_since_seen: Option<u32>,
        observation: SessionObservation,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takeover {
    Replaced(SessionToken),
    /// The session closed or was replaced, or its other world renewed. Observe again before retrying.
    Changed,
}

impl Database {
    pub async fn open_session(&self, account: AccountId, world: WorldId) -> Result<Opening, StorageError> {
        loop {
            if let Some(token) = self.insert_session(account, world).await? {
                return Ok(Opening::Opened(token));
            }
            // A close that removed the conflicting row makes the slot available for another attempt.
            if let Some(opening) = self.opened_session(account).await? {
                return Ok(opening);
            }
        }
    }

    async fn insert_session(&self, account: AccountId, world: WorldId) -> Result<Option<SessionToken>, StorageError> {
        let token = sqlx::query_scalar!(
            "INSERT INTO account_sessions (account_id, world_id, token)
             VALUES ($1, $2, gen_random_uuid())
             ON CONFLICT (account_id) DO NOTHING
             RETURNING token",
            account.0,
            world.number(),
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("open_session", &error))?;
        Ok(token.map(SessionToken))
    }

    async fn opened_session(&self, account: AccountId) -> Result<Option<Opening>, StorageError> {
        let opened = sqlx::query!(
            r#"SELECT account_sessions.world_id, account_sessions.token, worlds.run_id,
                      pg_catalog.timestamptz_send(worlds.last_seen_at) AS "heartbeat?",
                      CASE WHEN isfinite(worlds.last_seen_at)
                           THEN floor(extract(epoch FROM now() - worlds.last_seen_at))::bigint
                      END AS "seconds_since_seen?"
               FROM account_sessions
               JOIN worlds ON worlds.id = account_sessions.world_id
               WHERE account_sessions.account_id = $1"#,
            account.0,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("open_session", &error))?;
        Ok(opened.map(|row| Opening::AlreadyOpen {
            world: WorldId::new(row.world_id),
            world_seconds_since_seen: row.seconds_since_seen.map(seconds),
            observation: SessionObservation {
                token: SessionToken(row.token),
                world: WorldId::new(row.world_id),
                run: row.run_id,
                heartbeat: row.heartbeat,
            },
        }))
    }

    /// Replaces the observed session, preserving the character in the same world.
    pub async fn take_over_session(
        &self,
        account: AccountId,
        world: WorldId,
        observed: &SessionObservation,
    ) -> Result<Takeover, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("take_over_session", &error))?;
        if world != observed.world && !observed_world_unchanged(&mut transaction, observed).await? {
            return Ok(Takeover::Changed);
        }
        let token = sqlx::query_scalar!(
            r#"UPDATE account_sessions
               SET world_id = $2, token = gen_random_uuid(), started_at = statement_timestamp(),
                   character_id = CASE WHEN world_id = $2 THEN character_id END
               WHERE account_id = $1 AND token = $3 AND world_id = $4
               RETURNING token"#,
            account.0,
            world.number(),
            observed.token.0,
            observed.world.number(),
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("take_over_session", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("take_over_session", &error))?;
        Ok(token.map_or(Takeover::Changed, |token| Takeover::Replaced(SessionToken(token))))
    }

    /// Changes the character of a current session. `None` returns to character selection.
    pub async fn play_character(
        &self,
        token: SessionToken,
        character: Option<CharacterId>,
    ) -> Result<(), StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("play_character", &error))?;
        // Serialize character selection with soft deletion for the account.
        sqlx::query_scalar!(
            "SELECT accounts.id FROM accounts
             JOIN account_sessions ON account_sessions.account_id = accounts.id
             WHERE account_sessions.token = $1
             FOR NO KEY UPDATE OF accounts",
            token.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("play_character", &error))?;
        let played = sqlx::query!(
            "UPDATE account_sessions
             SET character_id = $2
             WHERE token = $1 AND ($2::bigint IS NULL OR EXISTS (
                 SELECT 1 FROM characters
                 WHERE id = $2 AND account_id = account_sessions.account_id AND deleted_at IS NULL
             ))",
            token.0,
            character.map(|character| character.0),
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| classify("play_character", &error))?;
        if played.rows_affected() == 0 {
            return Err(StorageError::Failed(
                "play_character: session or character is no longer available".to_owned(),
            ));
        }
        transaction
            .commit()
            .await
            .map_err(|error| classify("play_character", &error))
    }

    pub async fn close_session(&self, token: SessionToken) -> Result<(), StorageError> {
        sqlx::query!("DELETE FROM account_sessions WHERE token = $1", token.0)
            .execute(&self.pool)
            .await
            .map_err(|error| classify("close_session", &error))?;
        Ok(())
    }

    /// Clears sessions only while this run owns the world.
    pub async fn clear_sessions_of(&self, world: WorldId, run: RunId) -> Result<u64, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("clear_sessions_of", &error))?;
        let owned = sqlx::query_scalar!(
            "SELECT id FROM worlds WHERE id = $1 AND run_id = $2 FOR SHARE",
            world.number(),
            run.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("clear_sessions_of", &error))?;
        let Some(world) = owned else {
            return Ok(0);
        };
        let cleared = sqlx::query!("DELETE FROM account_sessions WHERE world_id = $1", world)
            .execute(&mut *transaction)
            .await
            .map_err(|error| classify("clear_sessions_of", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("clear_sessions_of", &error))?;
        Ok(cleared.rows_affected())
    }
}

async fn observed_world_unchanged(
    connection: &mut PgConnection,
    observed: &SessionObservation,
) -> Result<bool, StorageError> {
    // Lock the heartbeat until the replacement commits so a renewal cannot pass between the checks.
    let unchanged = sqlx::query_scalar!(
        r#"SELECT (run_id IS NOT DISTINCT FROM $2 AND
                    pg_catalog.timestamptz_send(last_seen_at) IS NOT DISTINCT FROM $3) AS "unchanged!"
           FROM worlds WHERE id = $1 FOR SHARE"#,
        observed.world.number(),
        observed.run,
        observed.heartbeat.as_deref(),
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("take_over_session", &error))?;
    Ok(unchanged.unwrap_or(false))
}

#[cfg(test)]
mod tests;

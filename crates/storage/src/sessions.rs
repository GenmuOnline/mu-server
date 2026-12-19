mod position;

pub use position::{
    AfterSave, CharacterPosition, PaidTravel, PositionSave, Recovery, SaveResult, TravelRecovery, TravelResult,
};

use std::fmt;

use sqlx::PgConnection;
use uuid::Uuid;

use crate::accounts::{AccountId, lock_account};
use crate::characters::CharacterId;
use crate::database::Database;
use crate::error::{StorageError, classify};
use crate::worlds::{RunId, WorldId, seconds};

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SessionToken(pub(crate) Uuid);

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

impl SessionObservation {
    pub fn owns(&self, token: SessionToken) -> bool {
        self.token == token
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opening {
    Opened(SessionToken),
    /// Another run owns the target world.
    WorldTaken,
    VipRequired,
    AlreadyOpen {
        world: WorldId,
        world_seconds_since_seen: Option<u32>,
        observation: SessionObservation,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Takeover {
    Replaced(SessionToken),
    /// Another run owns the target world.
    WorldTaken,
    VipRequired,
    /// The transfer was cancelled or its observed session or world changed. Observe again before retrying.
    Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Selection {
    Selected,
    /// This token no longer owns the account.
    SessionGone,
    /// The character is missing, deleted or belongs to another account.
    CharacterUnavailable,
}

impl Database {
    pub async fn open_session(&self, account: AccountId, world: WorldId) -> Result<Opening, StorageError> {
        self.open_session_with_run(account, world, None, None).await
    }

    /// Checks a session after an outage without claiming the account if it was released.
    pub async fn owns_session(
        &self,
        account: AccountId,
        run: RunId,
        token: SessionToken,
    ) -> Result<bool, StorageError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("owns_session", &error))?;
        Ok(matches!(
            opened_session(&mut connection, account).await?,
            Some(Opening::AlreadyOpen { observation, .. })
                if observation.owns(token) && observation.run == Some(run.0)
        ))
    }

    /// Opens a session while the given run owns the world.
    pub async fn open_session_for_run(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
    ) -> Result<Opening, StorageError> {
        self.open_session_with_run(account, world, Some(run), None).await
    }

    /// Opens a session when the required package is active in this world or globally.
    /// An applicable administrator role also permits entry; `VipRequired` is a normal outcome.
    ///
    /// # Errors
    /// Returns an error if the session or current grants cannot be read or stored.
    pub async fn open_session_for_vip_run(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
        required: Option<&str>,
    ) -> Result<Opening, StorageError> {
        self.open_session_with_run(account, world, Some(run), required).await
    }

    async fn open_session_with_run(
        &self,
        account: AccountId,
        world: WorldId,
        run: Option<RunId>,
        required: Option<&str>,
    ) -> Result<Opening, StorageError> {
        let mut transaction = if required.is_some() {
            self.lock_transaction("open_session").await?
        } else {
            self.pool
                .begin_with("BEGIN ISOLATION LEVEL READ COMMITTED")
                .await
                .map_err(|error| classify("open_session", &error))?
        };
        if let Some(run) = run
            && !lock_world_run(&mut transaction, world, run, "open_session").await?
        {
            return Ok(Opening::WorldTaken);
        }
        lock_account(&mut transaction, account).await?;
        let opening = match opened_session(&mut transaction, account).await? {
            Some(opening) => opening,
            None => open_permitted_session(&mut transaction, account, world, required).await?,
        };
        if opening == Opening::VipRequired {
            return Ok(opening);
        }
        transaction
            .commit()
            .await
            .map_err(|error| classify("open_session", &error))?;
        Ok(opening)
    }

    /// Replaces the observed session, preserving the character in the same world.
    pub async fn take_over_session(
        &self,
        account: AccountId,
        world: WorldId,
        observed: &SessionObservation,
    ) -> Result<Takeover, StorageError> {
        self.take_over_session_with_run(account, (world, None, None), observed, || false)
            .await
    }

    /// Replaces the session while the target run owns the world, unless cancelled before commit.
    pub async fn take_over_for_run(
        &self,
        account: AccountId,
        target: (WorldId, RunId),
        observed: &SessionObservation,
        cancelled: impl Fn() -> bool,
    ) -> Result<Takeover, StorageError> {
        let (world, run) = target;
        self.take_over_session_with_run(account, (world, Some(run), None), observed, cancelled)
            .await
    }

    /// Replaces the observed session if the required package remains active in this world or globally.
    /// An applicable administrator role also permits entry; `VipRequired` is a normal outcome.
    ///
    /// # Errors
    /// Returns an error if the session or current grants cannot be read or stored.
    pub async fn take_over_for_vip_run(
        &self,
        account: AccountId,
        target: (WorldId, RunId, Option<&str>),
        observed: &SessionObservation,
        cancelled: impl Fn() -> bool,
    ) -> Result<Takeover, StorageError> {
        self.take_over_session_with_run(account, (target.0, Some(target.1), target.2), observed, cancelled)
            .await
    }

    async fn take_over_session_with_run(
        &self,
        account: AccountId,
        target: (WorldId, Option<RunId>, Option<&str>),
        observed: &SessionObservation,
        cancelled: impl Fn() -> bool,
    ) -> Result<Takeover, StorageError> {
        let (world, run, required) = target;
        let mut transaction = if required.is_some() {
            self.lock_transaction("take_over_session").await?
        } else {
            self.pool
                .begin()
                .await
                .map_err(|error| classify("take_over_session", &error))?
        };
        if let Some(run) = run
            && !lock_world_run(&mut transaction, world, run, "take_over_session").await?
        {
            return Ok(Takeover::WorldTaken);
        }
        if !target_observation_valid(&mut transaction, world, observed).await? {
            return Ok(Takeover::Changed);
        }
        let token = replace_session(&mut transaction, account, world, observed).await?;
        if !vip_allowed(&mut transaction, account, world, required.filter(|_| token.is_some())).await? {
            return Ok(Takeover::VipRequired);
        }
        if cancelled() {
            return Ok(Takeover::Changed);
        }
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
    ) -> Result<Selection, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("play_character", &error))?;
        if lock_session_account(&mut transaction, token, "play_character")
            .await?
            .is_none()
        {
            return Ok(Selection::SessionGone);
        }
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
            return Ok(Selection::CharacterUnavailable);
        }
        transaction
            .commit()
            .await
            .map_err(|error| classify("play_character", &error))?;
        Ok(Selection::Selected)
    }

    /// Returns the current session to character selection.
    pub async fn stop_playing(&self, token: SessionToken) -> Result<Selection, StorageError> {
        self.play_character(token, None).await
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
        if !lock_world_run(&mut transaction, world, run, "clear_sessions_of").await? {
            return Ok(0);
        }
        let cleared = sqlx::query!("DELETE FROM account_sessions WHERE world_id = $1", world.number())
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

async fn open_permitted_session(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
    required: Option<&str>,
) -> Result<Opening, StorageError> {
    if !vip_allowed(connection, account, world, required).await? {
        return Ok(Opening::VipRequired);
    }
    let token = insert_session(connection, account, world).await?;
    if !vip_allowed(connection, account, world, required).await? {
        return Ok(Opening::VipRequired);
    }
    Ok(Opening::Opened(token))
}

async fn replace_session(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
    observed: &SessionObservation,
) -> Result<Option<Uuid>, StorageError> {
    sqlx::query_scalar!(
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
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("take_over_session", &error))
}

async fn target_observation_valid(
    connection: &mut PgConnection,
    world: WorldId,
    observed: &SessionObservation,
) -> Result<bool, StorageError> {
    if world == observed.world {
        return Ok(true);
    }
    observed_world_unchanged(connection, observed).await
}

async fn vip_allowed(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
    required: Option<&str>,
) -> Result<bool, StorageError> {
    match required {
        Some(package) => crate::vip::can_enter(connection, account, world, package).await,
        None => Ok(true),
    }
}

// Serialize account mutations, character selection and replacement of the token in the same order.
pub(crate) async fn lock_session_account(
    connection: &mut PgConnection,
    token: SessionToken,
    operation: &str,
) -> Result<Option<AccountId>, StorageError> {
    let owner = sqlx::query_scalar!(
        "SELECT accounts.id FROM accounts
             JOIN account_sessions ON account_sessions.account_id = accounts.id
             WHERE account_sessions.token = $1
             FOR NO KEY UPDATE OF accounts, account_sessions",
        token.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify(operation, &error))?;
    Ok(owner.map(AccountId))
}

pub(crate) async fn lock_session_account_for_run(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    operation: &str,
) -> Result<Option<AccountId>, StorageError> {
    // A replacement run can own the world before it has cleared the previous run's sessions.
    let owner = sqlx::query_scalar!(
        "WITH running AS (
             SELECT id FROM worlds
             WHERE id = (SELECT world_id FROM account_sessions WHERE token = $1)
               AND run_id = $2 AND last_seen_at IS NOT NULL
             FOR SHARE
         )
         SELECT accounts.id FROM accounts
         JOIN account_sessions ON account_sessions.account_id = accounts.id
         WHERE token = $1 AND world_id = (SELECT id FROM running)
         FOR NO KEY UPDATE OF accounts, account_sessions",
        token.0,
        run.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify(operation, &error))?;
    Ok(owner.map(AccountId))
}

async fn lock_world_run(
    connection: &mut PgConnection,
    world: WorldId,
    run: RunId,
    operation: &str,
) -> Result<bool, StorageError> {
    let owned = sqlx::query_scalar!(
        "SELECT id FROM worlds WHERE id = $1 AND run_id = $2 FOR SHARE",
        world.number(),
        run.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify(operation, &error))?;
    Ok(owned.is_some())
}

async fn opened_session(connection: &mut PgConnection, account: AccountId) -> Result<Option<Opening>, StorageError> {
    let opened = sqlx::query!(
        r#"SELECT account_sessions.world_id, account_sessions.token, worlds.run_id,
                  pg_catalog.timestamptz_send(worlds.last_seen_at) AS "heartbeat?",
                  CASE WHEN isfinite(worlds.last_seen_at)
                       THEN floor(extract(epoch FROM statement_timestamp() - worlds.last_seen_at))::bigint
                  END AS "seconds_since_seen?"
           FROM account_sessions
           JOIN worlds ON worlds.id = account_sessions.world_id
           WHERE account_sessions.account_id = $1"#,
        account.0,
    )
    .fetch_optional(connection)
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

async fn insert_session(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
) -> Result<SessionToken, StorageError> {
    let token = sqlx::query_scalar!(
        "INSERT INTO account_sessions (account_id, world_id, token, started_at)
         VALUES ($1, $2, gen_random_uuid(), statement_timestamp())
         RETURNING token",
        account.0,
        world.number(),
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("open_session", &error))?;
    Ok(SessionToken(token))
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

use sqlx::{PgConnection, Postgres, Transaction};

use crate::error::classify;
use crate::{AccountId, CharacterId, Database, RunId, SessionToken, StorageError, WorldId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacterRole {
    Moderator,
    GameMaster,
    Administrator,
}

/// The selected character's role and the locks that protect it through the authorized action.
#[must_use]
pub struct LockedSessionRole {
    role: Option<CharacterRole>,
    _transaction: Transaction<'static, Postgres>,
}

impl LockedSessionRole {
    pub fn role(&self) -> Option<CharacterRole> {
        self.role
    }
}

impl Database {
    /// Returns no session if the token or world run is stale, or a session with its optional staff role.
    pub async fn active_session_role(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
        token: SessionToken,
    ) -> Result<Option<Option<CharacterRole>>, StorageError> {
        let operation = "active_session_role";
        let role = sqlx::query_scalar!(
            "SELECT characters.staff_role FROM account_sessions
             JOIN worlds ON worlds.id = account_sessions.world_id
             LEFT JOIN characters ON characters.id = account_sessions.character_id AND characters.deleted_at IS NULL
             WHERE account_sessions.account_id = $1 AND account_sessions.world_id = $2
               AND worlds.run_id = $3 AND worlds.last_seen_at IS NOT NULL AND account_sessions.token = $4",
            account.0,
            world.number(),
            run.0,
            token.0,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify(operation, &error))?;
        role.map(|role| parse_role(role.as_deref(), operation)).transpose()
    }

    /// Accounts with a selected, marked staff role in the current world run.
    pub async fn active_staff_accounts(
        &self,
        world: WorldId,
        run: RunId,
    ) -> Result<std::collections::HashSet<AccountId>, StorageError> {
        let rows = sqlx::query_scalar!(
            "SELECT account_sessions.account_id FROM account_sessions
             JOIN worlds ON worlds.id = account_sessions.world_id
             JOIN characters ON characters.id = account_sessions.character_id
             WHERE worlds.id = $1 AND worlds.run_id = $2 AND worlds.last_seen_at IS NOT NULL
               AND characters.deleted_at IS NULL AND characters.staff_role IN ('game_master', 'administrator')",
            world.number(),
            run.0,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("active_staff_accounts", &error))?;
        Ok(rows.into_iter().map(AccountId).collect())
    }

    /// Locks the world, session and selected character until the guard is dropped.
    pub async fn lock_active_session_role(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
        token: SessionToken,
    ) -> Result<Option<LockedSessionRole>, StorageError> {
        let operation = "lock_active_session_role";
        let mut transaction = self.lock_transaction(operation).await?;
        let Some(character) = lock_role_session(&mut transaction, account, world, run, token).await? else {
            return Ok(None);
        };
        let Some(role) = sqlx::query_scalar!(
            "SELECT staff_role FROM characters WHERE id = $1 AND deleted_at IS NULL FOR SHARE",
            character.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify(operation, &error))?
        else {
            return Ok(None);
        };
        Ok(Some(LockedSessionRole {
            role: parse_role(role.as_deref(), operation)?,
            _transaction: transaction,
        }))
    }
}

async fn lock_role_session(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
    run: RunId,
    token: SessionToken,
) -> Result<Option<CharacterId>, StorageError> {
    sqlx::query_scalar!(
        r#"WITH running AS (
               SELECT id FROM worlds WHERE id = $2 AND run_id = $3 AND last_seen_at IS NOT NULL FOR SHARE
           )
           SELECT character_id AS "character_id!" FROM account_sessions
           WHERE account_id = $1 AND world_id = (SELECT id FROM running) AND token = $4 AND character_id IS NOT NULL
           FOR SHARE"#,
        account.0,
        world.number(),
        run.0,
        token.0,
    )
    .fetch_optional(connection)
    .await
    .map(|character| character.map(CharacterId))
    .map_err(|error| classify("lock_active_session_role", &error))
}

fn parse_role(role: Option<&str>, operation: &str) -> Result<Option<CharacterRole>, StorageError> {
    match role {
        None => Ok(None),
        Some("moderator") => Ok(Some(CharacterRole::Moderator)),
        Some("game_master") => Ok(Some(CharacterRole::GameMaster)),
        Some("administrator") => Ok(Some(CharacterRole::Administrator)),
        Some(_) => Err(StorageError::Failed(format!(
            "{operation}: unknown character staff role"
        ))),
    }
}

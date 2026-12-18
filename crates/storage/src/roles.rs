use sqlx::{PgConnection, Postgres, Transaction};

use crate::error::classify;
use crate::{AccountId, Database, RunId, SessionToken, StorageError, WorldId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountRole {
    Moderator,
    GameMaster,
    Administrator,
}

/// Current role grants and the database locks that protect them through the authorized action.
#[must_use]
pub struct LockedSessionRoles {
    roles: Vec<AccountRole>,
    _transaction: Transaction<'static, Postgres>,
}

impl LockedSessionRoles {
    pub fn roles(&self) -> &[AccountRole] {
        &self.roles
    }
}

impl Database {
    /// Reads current grants, returning `None` when the session no longer belongs to the world run.
    pub async fn active_session_roles(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
        token: SessionToken,
    ) -> Result<Option<Vec<AccountRole>>, StorageError> {
        let roles = sqlx::query_scalar!(
            r#"SELECT ARRAY(
                   SELECT DISTINCT role FROM account_roles
                   WHERE account_id = account_sessions.account_id
                     AND (world_id IS NULL OR world_id = account_sessions.world_id)
                   ORDER BY role
               ) AS "roles!"
               FROM account_sessions
               JOIN worlds ON worlds.id = account_sessions.world_id
               WHERE account_sessions.account_id = $1 AND account_sessions.world_id = $2
                 AND worlds.run_id = $3 AND worlds.last_seen_at IS NOT NULL AND account_sessions.token = $4"#,
            account.0,
            world.number(),
            run.0,
            token.0,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("active_session_roles", &error))?;
        roles.map(parse_roles).transpose()
    }

    /// Locks the world, selected session and its current role grants until the guard is dropped.
    pub async fn lock_active_session_roles(
        &self,
        account: AccountId,
        world: WorldId,
        run: RunId,
        token: SessionToken,
    ) -> Result<Option<LockedSessionRoles>, StorageError> {
        let operation = "lock_active_session_roles";
        let mut transaction = self.lock_transaction(operation).await?;
        if !lock_role_session(&mut transaction, account, world, run, token).await? {
            return Ok(None);
        }
        let mut roles = sqlx::query_scalar!(
            "SELECT role FROM account_roles
             WHERE account_id = $1 AND (world_id IS NULL OR world_id = $2)
             ORDER BY id FOR SHARE",
            account.0,
            world.number(),
        )
        .fetch_all(&mut *transaction)
        .await
        .map_err(|error| classify(operation, &error))?;
        roles.sort_unstable();
        roles.dedup();
        Ok(Some(LockedSessionRoles {
            roles: parse_roles(roles)?,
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
) -> Result<bool, StorageError> {
    sqlx::query_scalar!(
        "WITH running AS (
             SELECT id FROM worlds WHERE id = $2 AND run_id = $3 AND last_seen_at IS NOT NULL FOR SHARE
         )
         SELECT account_id FROM account_sessions
         WHERE account_id = $1 AND world_id = (SELECT id FROM running) AND token = $4 AND character_id IS NOT NULL
         FOR SHARE",
        account.0,
        world.number(),
        run.0,
        token.0,
    )
    .fetch_optional(connection)
    .await
    .map(|owner| owner.is_some())
    .map_err(|error| classify("lock_active_session_roles", &error))
}

fn parse_roles(roles: Vec<String>) -> Result<Vec<AccountRole>, StorageError> {
    roles.into_iter().map(|role| parse_role(&role)).collect()
}

fn parse_role(role: &str) -> Result<AccountRole, StorageError> {
    match role {
        "moderator" => Ok(AccountRole::Moderator),
        "game_master" => Ok(AccountRole::GameMaster),
        "administrator" => Ok(AccountRole::Administrator),
        _ => Err(StorageError::Failed(
            "active_session_roles: unknown account role".to_owned(),
        )),
    }
}

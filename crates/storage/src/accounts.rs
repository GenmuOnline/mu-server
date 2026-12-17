use sqlx::PgConnection;

use crate::database::Database;
use crate::error::{StorageError, classify};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AccountId(pub(crate) i64);

// Serialize the per-account operations even when there are no characters or sessions yet.
pub(crate) async fn lock_account(connection: &mut PgConnection, account: AccountId) -> Result<(), StorageError> {
    sqlx::query_scalar!("SELECT id FROM accounts WHERE id = $1 FOR NO KEY UPDATE", account.0)
        .fetch_optional(connection)
        .await
        .map_err(|error| classify("lock_account", &error))?;
    Ok(())
}

/// What the login needs to decide; the hashes are never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct AccountForLogin {
    pub id: AccountId,
    pub password_hash: String,
    pub personal_code_hash: Option<String>,
    pub is_banned: bool,
}

impl std::fmt::Debug for AccountForLogin {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AccountForLogin")
            .field("id", &self.id)
            .field("is_banned", &self.is_banned)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewAccount {
    Created(AccountId),
    NameTaken,
}

/// Whether an account may log in, and until when it may not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ban {
    None,
    /// The moment it ends, as `YYYY-MM-DD HH:MM UTC`.
    Until(String),
    Forever,
}

/// What an operator reads about an account; never the hashes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSummary {
    pub id: AccountId,
    pub login_name: String,
    pub ban: Ban,
    /// As `YYYY-MM-DD HH:MM UTC`.
    pub created_at: String,
}

impl Database {
    pub async fn create_account(
        &self,
        login_name: &str,
        password_hash: &str,
        personal_code_hash: &str,
    ) -> Result<NewAccount, StorageError> {
        let created = sqlx::query_scalar!(
            "INSERT INTO accounts (login_name, password_hash, personal_code_hash)
             VALUES ($1, $2, $3)
             ON CONFLICT (lower(login_name)) DO NOTHING
             RETURNING id",
            login_name,
            password_hash,
            personal_code_hash,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("create_account", &error))?;
        Ok(created.map_or(NewAccount::NameTaken, |id| NewAccount::Created(AccountId(id))))
    }

    pub async fn find_account_for_login(&self, login_name: &str) -> Result<Option<AccountForLogin>, StorageError> {
        let found = sqlx::query!(
            r#"SELECT id, password_hash, personal_code_hash,
                      COALESCE(banned_until > now(), false) AS "is_banned!"
               FROM accounts
               WHERE lower(login_name) = lower($1)"#,
            login_name,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("find_account_for_login", &error))?;
        Ok(found.map(|row| AccountForLogin {
            id: AccountId(row.id),
            password_hash: row.password_hash,
            personal_code_hash: row.personal_code_hash,
            is_banned: row.is_banned,
        }))
    }

    pub async fn find_account(&self, login_name: &str) -> Result<Option<AccountSummary>, StorageError> {
        let found = sqlx::query!(
            r#"SELECT id, login_name,
                      COALESCE(banned_until > now(), false) AS "is_banned!",
                      COALESCE(banned_until = 'infinity', false) AS "is_forever!",
                      to_char(banned_until AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI "UTC"') AS ban_ends_at,
                      to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI "UTC"') AS "created_at!"
               FROM accounts
               WHERE lower(login_name) = lower($1)"#,
            login_name,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("find_account", &error))?;
        Ok(found.map(|row| AccountSummary {
            id: AccountId(row.id),
            login_name: row.login_name,
            ban: ban_of(row.is_banned, row.is_forever, row.ban_ends_at),
            created_at: row.created_at,
        }))
    }

    pub async fn change_password(&self, account: AccountId, password_hash: &str) -> Result<(), StorageError> {
        sqlx::query!(
            "UPDATE accounts SET password_hash = $2 WHERE id = $1",
            account.0,
            password_hash
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("change_password", &error))?;
        Ok(())
    }

    /// `None` bans for ever.
    pub async fn ban_account(&self, account: AccountId, days: Option<u32>) -> Result<(), StorageError> {
        let days = days.map(i64::from);
        sqlx::query!(
            "UPDATE accounts
             SET banned_until = CASE WHEN $2::bigint IS NULL THEN 'infinity'::timestamptz
                                     ELSE now() + $2::bigint * interval '1 day' END
             WHERE id = $1",
            account.0,
            days,
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("ban_account", &error))?;
        Ok(())
    }

    pub async fn lift_ban(&self, account: AccountId) -> Result<(), StorageError> {
        sqlx::query!("UPDATE accounts SET banned_until = NULL WHERE id = $1", account.0)
            .execute(&self.pool)
            .await
            .map_err(|error| classify("lift_ban", &error))?;
        Ok(())
    }
}

fn ban_of(is_banned: bool, is_forever: bool, ends_at: Option<String>) -> Ban {
    match (is_banned, is_forever, ends_at) {
        (true, true, _) => Ban::Forever,
        (true, false, Some(ends_at)) => Ban::Until(ends_at),
        _ => Ban::None,
    }
}

#[cfg(test)]
mod tests;

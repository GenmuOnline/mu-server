use crate::database::Database;
use crate::error::{StorageError, classify};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccountId(i64);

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

#[cfg(test)]
mod tests;

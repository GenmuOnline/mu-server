use super::{
    AccountId, CharacterId, Database, PgConnection, RunId, SessionToken, StorageError, classify,
    lock_session_account_for_run,
};

/// The three fields saved together for a reputation checkpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StoredReputation {
    pub rank: String,
    pub murders: i32,
    pub progress: i32,
}

impl Database {
    /// Saves a transition for the current selection. Repeating the same transition confirms it.
    pub async fn save_reputation(
        &self,
        run: RunId,
        session: SessionToken,
        character: CharacterId,
        (before, after): (&StoredReputation, &StoredReputation),
    ) -> Result<bool, StorageError> {
        let mut transaction = self.lock_transaction("save_reputation").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, session, "save_reputation").await?
        else {
            return Ok(false);
        };
        let changed = write_checkpoint(&mut transaction, account, session, character, (before, after))
            .await
            .map_err(|error| classify("save_reputation", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("save_reputation", &error))?;
        Ok(changed.rows_affected() == 1)
    }
}

fn write_checkpoint<'a>(
    connection: &'a mut PgConnection,
    account: AccountId,
    session: SessionToken,
    character: CharacterId,
    (before, after): (&'a StoredReputation, &'a StoredReputation),
) -> impl Future<Output = Result<sqlx::postgres::PgQueryResult, sqlx::Error>> + 'a {
    sqlx::query!(
        "UPDATE characters
             SET reputation = $6, murder_count = $7, reputation_progress = $8
             WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL
               AND (reputation, murder_count, reputation_progress) IN (($3, $4, $5), ($6, $7, $8))
               AND EXISTS (SELECT 1 FROM account_sessions WHERE token = $9 AND character_id = $1)",
        character.0,
        account.0,
        before.rank,
        before.murders,
        before.progress,
        after.rank,
        after.murders,
        after.progress,
        session.0,
    )
    .execute(connection)
}

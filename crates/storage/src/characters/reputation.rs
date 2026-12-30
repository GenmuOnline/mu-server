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

/// How a guarded reputation write settled.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReputationSave {
    /// The checkpoint was written or was already the current value.
    Confirmed,
    /// The supplied world run and session no longer own this character selection.
    NotSelected,
    /// The current owner has a checkpoint that matches neither side of the transition.
    Conflict,
}

impl Database {
    /// Checks whether an uncertain attempt is still current after its account lock is released.
    pub async fn recover_reputation(
        &self,
        run: RunId,
        session: SessionToken,
        character: CharacterId,
        attempted: &StoredReputation,
    ) -> Result<Option<bool>, StorageError> {
        const OPERATION: &str = "recover_reputation";
        let mut transaction = self.lock_transaction(OPERATION).await?;
        if lock_session_account_for_run(&mut transaction, run, session, OPERATION)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        sqlx::query_scalar!(
            r#"SELECT (reputation, murder_count, reputation_progress) = ($3, $4, $5) AS "matches!"
               FROM characters
               JOIN account_sessions AS sessions ON sessions.character_id = characters.id
                   AND sessions.account_id = characters.account_id
               WHERE sessions.token = $1 AND characters.id = $2 AND characters.deleted_at IS NULL"#,
            session.0,
            character.0,
            attempted.rank,
            attempted.murders,
            attempted.progress,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify(OPERATION, &error))
    }

    /// Saves a transition for the current selection. Repeating the same transition confirms it.
    pub async fn save_reputation(
        &self,
        run: RunId,
        session: SessionToken,
        character: CharacterId,
        (before, after): (&StoredReputation, &StoredReputation),
    ) -> Result<ReputationSave, StorageError> {
        let mut transaction = self.lock_transaction("save_reputation").await?;
        let Some(account) = lock_session_account_for_run(&mut transaction, run, session, "save_reputation").await?
        else {
            return Ok(ReputationSave::NotSelected);
        };
        let changed = write_checkpoint(&mut transaction, account, session, character, (before, after))
            .await
            .map_err(|error| classify("save_reputation", &error))?;
        let result = if changed.rows_affected() == 1 {
            ReputationSave::Confirmed
        } else {
            refused_checkpoint(&mut transaction, session, character).await?
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify("save_reputation", &error))?;
        Ok(result)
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

async fn refused_checkpoint(
    connection: &mut PgConnection,
    session: SessionToken,
    character: CharacterId,
) -> Result<ReputationSave, StorageError> {
    let selected = sqlx::query_scalar!(
        r#"SELECT EXISTS (
             SELECT 1 FROM account_sessions AS sessions
             JOIN characters ON characters.id = sessions.character_id AND characters.account_id = sessions.account_id
             WHERE sessions.token = $1 AND characters.id = $2 AND characters.deleted_at IS NULL
           ) AS "selected!""#,
        session.0,
        character.0,
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("save_reputation", &error))?;
    Ok(if selected {
        ReputationSave::Conflict
    } else {
        ReputationSave::NotSelected
    })
}

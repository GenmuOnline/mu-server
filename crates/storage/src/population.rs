use sqlx::PgConnection;

use crate::Database;
use crate::error::{StorageError, classify};

mod statements;

/// One published revision of the monsters of a generation and the areas where they are born.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Population {
    pub revision: i64,
    /// JSON array with the records of `monsters.toml`, in catalog order.
    pub monsters: String,
    /// JSON array with the records of `spawns.toml`, in catalog order.
    pub rows: String,
}

impl Database {
    /// The latest revision when `revision` is `None`; `None` when there is no such publication.
    pub async fn population(
        &self,
        generation: &str,
        revision: Option<i64>,
    ) -> Result<Option<Population>, StorageError> {
        sqlx::query_as::<_, Population>(statements::READ)
            .bind(generation)
            .bind(revision)
            .fetch_optional(&self.pool)
            .await
            .map_err(|error| classify("population", &error))
    }

    /// Published revision numbers, newest first.
    pub async fn population_history(&self, generation: &str) -> Result<Vec<i64>, StorageError> {
        sqlx::query_scalar::<_, i64>(statements::HISTORY)
            .bind(generation)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| classify("population_history", &error))
    }

    /// Publishes the revision after `base`, or returns `None` when `base` is no longer the latest (0: none yet).
    pub async fn publish_population(
        &self,
        generation: &str,
        base: i64,
        monsters: &str,
        rows: &str,
    ) -> Result<Option<i64>, StorageError> {
        let mut transaction = self.lock_transaction("publish_population").await?;
        let Some((catalog, revision)) = claim_revision(&mut transaction, generation, base).await? else {
            return Ok(None);
        };
        insert_records(&mut transaction, statements::INSERT_DEFINITIONS, catalog, monsters).await?;
        insert_records(&mut transaction, statements::INSERT_AREAS, catalog, rows).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("publish_population", &error))?;
        Ok(Some(revision))
    }
}

// The unique revision makes a concurrent writer wait for the first one and then insert nothing.
async fn claim_revision(
    connection: &mut PgConnection,
    generation: &str,
    base: i64,
) -> Result<Option<(i64, i64)>, StorageError> {
    sqlx::query_as::<_, (i64, i64)>(statements::CLAIM_REVISION)
        .bind(generation)
        .bind(base)
        .fetch_optional(connection)
        .await
        .map_err(|error| classify("publish_population", &error))
}

async fn insert_records(
    connection: &mut PgConnection,
    statement: &'static str,
    catalog: i64,
    records: &str,
) -> Result<(), StorageError> {
    sqlx::query(statement)
        .bind(catalog)
        .bind(records)
        .execute(connection)
        .await
        .map(drop)
        .map_err(|error| classify("publish_population", &error))
}

#[cfg(test)]
mod tests;

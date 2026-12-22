use std::time::Duration;

use sqlx::migrate::{Migrate, MigrateError, Migrator};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

use crate::error::{StorageError, classify};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimits {
    pub connections: u32,
    pub acquire: Duration,
}

static MIGRATIONS: Migrator = sqlx::migrate!("./migrations");

/// A migration the program carries and the database has not applied yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingMigration {
    pub version: i64,
    pub description: String,
}

/// Where a database stands against the migrations of this program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaState {
    /// Nothing applied yet: a new installation.
    Empty,
    UpToDate,
    Behind(Vec<PendingMigration>),
}

/// A pool of connections: cloning it shares them.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: PgPool,
}

impl Database {
    pub(crate) async fn lock_transaction(
        &self,
        operation: &str,
    ) -> Result<Transaction<'static, Postgres>, StorageError> {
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

    pub async fn connect(url: &str, limits: PoolLimits) -> Result<Database, StorageError> {
        let pool = PgPoolOptions::new()
            .max_connections(limits.connections)
            .acquire_timeout(limits.acquire)
            .connect(url)
            .await
            .map_err(|error| classify("connect", &error))?;
        Ok(Database { pool })
    }

    /// Does not touch the network: the first query connects, and fails as `Unavailable` while the database is down.
    pub fn connect_lazy(url: &str, limits: PoolLimits) -> Result<Database, StorageError> {
        let pool = PgPoolOptions::new()
            .max_connections(limits.connections)
            .acquire_timeout(limits.acquire)
            .connect_lazy(url)
            .map_err(|error| classify("connect_lazy", &error))?;
        Ok(Database { pool })
    }

    /// SQLx pings reused connections on acquisition, within the configured pool timeout.
    pub async fn check_connection(&self) -> Result<(), StorageError> {
        self.pool
            .acquire()
            .await
            .map(drop)
            .map_err(|error| classify("check_connection", &error))
    }

    /// Reads only: a database without the migrations table is `Empty`, and nothing is created.
    pub async fn schema_state(&self) -> Result<SchemaState, StorageError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("schema_state", &error))?;
        require_supported_version(connection.server_version_num())?;
        let table = MIGRATIONS.table_name.as_ref();
        let has_table: bool = sqlx::query_scalar("SELECT to_regclass($1) IS NOT NULL")
            .bind(table)
            .fetch_one(&mut *connection)
            .await
            .map_err(|error| classify("schema_state", &error))?;
        if !has_table {
            return Ok(SchemaState::Empty);
        }
        let applied = connection
            .list_applied_migrations(table)
            .await
            .map_err(|error| match error {
                MigrateError::Execute(cause) => classify("schema_state", &cause),
                other => StorageError::Failed(format!("schema_state: {other}")),
            })?;
        if applied.is_empty() {
            return Ok(SchemaState::Empty);
        }
        if let Some(unknown) = applied
            .iter()
            .find(|done| !MIGRATIONS.iter().any(|known| known.version == done.version))
        {
            return Err(StorageError::Failed(format!(
                "the database has migration {} that this program does not know: it is newer, update the program",
                unknown.version
            )));
        }
        let pending: Vec<PendingMigration> = MIGRATIONS
            .iter()
            .filter(|known| !known.migration_type.is_down_migration())
            .filter(|known| !applied.iter().any(|done| done.version == known.version))
            .map(|known| PendingMigration {
                version: known.version,
                description: known.description.to_string(),
            })
            .collect();
        Ok(if pending.is_empty() {
            SchemaState::UpToDate
        } else {
            SchemaState::Behind(pending)
        })
    }

    /// The name of the database the pool points to, for messages.
    pub fn name(&self) -> String {
        self.pool
            .connect_options()
            .get_database()
            .unwrap_or("the database")
            .to_owned()
    }

    /// Safe to run on every start: what already ran is skipped.
    pub async fn migrate(&self) -> Result<(), StorageError> {
        let mut connection = self.pool.acquire().await.map_err(|error| classify("migrate", &error))?;
        require_supported_version(connection.server_version_num())?;
        // A failed or cancelled SQLx migration can leave the session's advisory lock held.
        connection.close_on_drop();
        MIGRATIONS
            .run_direct(None, &mut *connection, false)
            .await
            .map_err(|error| match error {
                MigrateError::Execute(cause) => classify("migrate", &cause),
                other => StorageError::Failed(format!("migrate: {other}")),
            })
    }
}

fn require_supported_version(version: Option<u32>) -> Result<(), StorageError> {
    match version {
        Some(180_000..) => Ok(()),
        Some(number) => Err(StorageError::Failed(format!(
            "PostgreSQL 18 or newer is required, found {}.{}",
            number / 10_000,
            number % 10_000
        ))),
        None => Err(StorageError::Failed(
            "PostgreSQL 18 or newer is required, server version unknown".into(),
        )),
    }
}

#[cfg(test)]
mod tests;

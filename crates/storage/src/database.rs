use std::time::Duration;

use sqlx::PgPool;
use sqlx::migrate::MigrateError;
use sqlx::postgres::PgPoolOptions;

use crate::error::{StorageError, classify};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimits {
    pub connections: u32,
    pub acquire: Duration,
}

/// A pool of connections: cloning it shares them.
#[derive(Clone)]
pub struct Database {
    pub(crate) pool: PgPool,
}

impl Database {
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

    /// Safe to run on every start: what already ran is skipped.
    pub async fn migrate(&self) -> Result<(), StorageError> {
        sqlx::migrate!("./migrations")
            .run(&self.pool)
            .await
            .map_err(|error| match error {
                MigrateError::Execute(cause) => classify("migrate", &cause),
                other => StorageError::Failed(format!("migrate: {other}")),
            })
    }
}

#[cfg(test)]
mod tests;

//! A notice only asks the reader to check the committed rows again.

use sqlx::postgres::{PgListener, PgPoolOptions};

use crate::Database;
use crate::error::{StorageError, classify};

pub struct WorldChanges(PgListener);

impl Database {
    /// LISTEN holds its connection for life, so it must not use up a query slot.
    pub async fn listen_for_world_changes(&self) -> Result<WorldChanges, StorageError> {
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .acquire_timeout(self.pool.options().get_acquire_timeout())
            .connect_lazy_with(self.pool.connect_options().as_ref().clone());
        let mut listener = PgListener::connect_with(&pool)
            .await
            .map_err(|error| classify("world listener", &error))?;
        listener
            .listen("mu_worlds")
            .await
            .map_err(|error| classify("listen", &error))?;
        Ok(WorldChanges(listener))
    }
}

impl WorldChanges {
    /// SQLx also returns on reconnect. Changes made during the gap need a fresh read.
    pub async fn changed(&mut self) -> Result<(), StorageError> {
        self.0
            .try_recv()
            .await
            .map(|_| ())
            .map_err(|error| classify("world changes", &error))
    }
}

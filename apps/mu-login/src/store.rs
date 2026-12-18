//! The database as `mu-login` uses it: opened without waiting for it, and migrated the first time it answers.

use std::sync::Arc;

use storage::{Database, PoolLimits, StorageError};
use tokio::sync::OnceCell;

use config::DatabaseConfig;

use crate::startup::Startup;

pub struct Store {
    startup: Option<Arc<Startup>>,
    database: Database,
    migrated: OnceCell<()>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the address in `{variable}` is not valid: {source}")]
    InvalidAddress { variable: String, source: StorageError },
}

impl Store {
    /// `None` when the variable that holds the address is not set: the server still runs, without accounts.
    pub fn open(config: &DatabaseConfig) -> Result<Option<Store>, StoreError> {
        let Ok(url) = std::env::var(&config.url_env) else {
            return Ok(None);
        };
        let database =
            Database::connect_lazy(&url, PoolLimits::from(config)).map_err(|source| StoreError::InvalidAddress {
                variable: config.url_env.clone(),
                source,
            })?;
        Ok(Some(Store::new(database)))
    }

    pub fn new(database: Database) -> Store {
        Store {
            startup: None,
            database,
            migrated: OnceCell::new(),
        }
    }

    pub(crate) fn with_startup(mut self, seconds: u32) -> Self {
        self.startup = Startup::configured(seconds).map(Arc::new);
        self
    }

    pub(crate) fn startup(&self) -> Option<&Arc<Startup>> {
        self.startup.as_ref()
    }

    /// The database, once its tables are there; fails while it does not answer, and tries again next time.
    pub async fn ready(&self) -> Result<&Database, StorageError> {
        self.migrated.get_or_try_init(|| self.database.migrate()).await?;
        Ok(&self.database)
    }
}

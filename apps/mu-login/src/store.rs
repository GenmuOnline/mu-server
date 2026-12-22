//! The database as `mu-login` uses it: opened without waiting for it, and migrated the first time it answers.

use std::sync::Arc;

use storage::{Database, PoolLimits, StorageError};
use tokio::sync::OnceCell;

use config::{DatabaseConfig, SchemaUpdateError, SchemaUpdates, When};

use crate::startup::Startup;

pub struct Store {
    startup: Option<Arc<Startup>>,
    database: Database,
    schema_updates: SchemaUpdates,
    migrated: OnceCell<()>,
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the address in `{variable}` is not valid: {source}")]
    InvalidAddress { variable: String, source: StorageError },
    #[error("the database schema is not ready: {0}")]
    Schema(#[from] SchemaUpdateError),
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
        Ok(Some(Store::new(database).with_schema_updates(config.schema_updates)))
    }

    /// Applies migrations without asking, since nobody is there to answer.
    pub fn new(database: Database) -> Store {
        Store {
            startup: None,
            database,
            schema_updates: SchemaUpdates::Apply,
            migrated: OnceCell::new(),
        }
    }

    pub fn with_schema_updates(mut self, schema_updates: SchemaUpdates) -> Self {
        self.schema_updates = schema_updates;
        self
    }

    /// The one moment a person can be asked. A database that does not answer yet is left for `ready`.
    pub async fn settle_schema_at_start(&self) -> Result<(), StoreError> {
        match config::bring_up_to_date(&self.database, self.schema_updates, When::AtStart).await {
            Ok(()) => {
                let _ = self.migrated.set(());
                Ok(())
            }
            Err(SchemaUpdateError::Storage(StorageError::Unavailable(reason))) => {
                tracing::warn!(%reason, "the database does not answer yet: the schema is checked when it does");
                Ok(())
            }
            Err(error) => Err(error.into()),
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
        self.migrated
            .get_or_try_init(|| async {
                config::bring_up_to_date(&self.database, self.schema_updates, When::Later)
                    .await
                    .map_err(|error| match error {
                        SchemaUpdateError::Storage(error) => error,
                        other => StorageError::Failed(other.to_string()),
                    })
            })
            .await?;
        Ok(&self.database)
    }
}

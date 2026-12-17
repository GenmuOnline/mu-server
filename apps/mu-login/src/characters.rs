//! Restores deleted characters on request and purges them after their retention period.

use std::num::NonZeroU8;
use std::time::Duration;

use storage::{Restoration, StorageError};
use tokio::time::{MissedTickBehavior, interval};
use tracing::{info, warn};

use crate::config::CharactersConfig;
use crate::store::Store;

pub(crate) async fn restore(store: Option<&Store>, name: &str, per_account: NonZeroU8) -> String {
    let Some(store) = store else {
        return "there is no database: the variable of `[database] url_env` is not set".to_owned();
    };
    match restore_character(store, name, per_account.get()).await {
        Ok(Restoration::Restored(character)) => format!("character `{}` restored", character.name),
        Ok(Restoration::NotFound) => format!("there is no deleted character `{name}`"),
        Ok(Restoration::NoFreeSlot) => format!("cannot restore `{name}`: the account has no free character slot"),
        Err(error) => error.to_string(),
    }
}

async fn restore_character(store: &Store, name: &str, per_account: u8) -> Result<Restoration, StorageError> {
    store.ready().await?.restore_character(name, per_account).await
}

pub(crate) async fn keep_purging(store: &Store, config: CharactersConfig) {
    let mut ticks = interval(Duration::from_secs(config.purge_interval_seconds.get().into()));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let retention_days = config.retention_days.get();
    loop {
        ticks.tick().await;
        report_purge(purge(store, retention_days).await);
    }
}

fn report_purge(result: Result<u64, StorageError>) {
    match result {
        Ok(0) => (),
        Ok(purged) => info!(purged, "purged deleted characters"),
        Err(error) => warn_purge_failure(&error),
    }
}

fn warn_purge_failure(error: &StorageError) {
    warn!(%error, "cannot purge deleted characters");
}

async fn purge(store: &Store, retention_days: u32) -> Result<u64, StorageError> {
    store.ready().await?.purge_deleted_characters(retention_days).await
}

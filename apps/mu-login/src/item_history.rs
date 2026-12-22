//! Deletes the item history and its receipts after their retention period.

use std::time::Duration;

use storage::{ItemHistoryCursor, StorageError};
use tokio::time::{MissedTickBehavior, interval, sleep};
use tracing::{info, warn};

use crate::config::{ItemHistoryConfig, Retention};
use crate::store::Store;

pub(crate) async fn keep_cleaning(store: &Store, config: ItemHistoryConfig) {
    let Retention::Days(retention) = config.retention_days else {
        return;
    };
    let mut ticks = interval(Duration::from_secs(config.purge_interval_seconds.get().into()));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        ticks.tick().await;
        let pause = Duration::from_millis(config.batch_pause_milliseconds.into());
        match clean(store, &config, retention, pause).await {
            Ok(0) => (),
            Ok(removed) => info!(removed, "deleted old item history"),
            Err(error) => warn_clean_failure(&error),
        }
    }
}

fn warn_clean_failure(error: &StorageError) {
    warn!(%error, "cannot delete old item history");
}

async fn clean(
    store: &Store,
    config: &ItemHistoryConfig,
    retention: std::num::NonZeroU32,
    pause: Duration,
) -> Result<u64, StorageError> {
    let database = store.ready().await?;
    let mut removed = 0;
    let mut cursor = Some(ItemHistoryCursor::start());
    while let Some(current) = cursor {
        let step = database
            .purge_item_history_step(retention, current, config.batch_rows)
            .await?;
        removed += step.removed;
        cursor = step.next;
        if cursor.is_some() {
            sleep(pause).await;
        }
    }
    Ok(removed)
}

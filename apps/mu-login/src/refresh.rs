//! Keeps the directory current by reading the worlds from the database, and keeps the last list while it does not answer.

use std::sync::Arc;
use std::time::Duration;

use storage::{ListedWorld, StorageError};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::directory::Directory;
use crate::listing::{ListingRules, listing_of};
use crate::store::Store;

struct LastRead {
    at: Instant,
    worlds: Vec<ListedWorld>,
}

/// Reads at once and then every `every`, until `shutdown`.
pub async fn keep_current(
    store: Arc<Store>,
    every: Duration,
    rules: ListingRules,
    directory: Arc<watch::Sender<Arc<Directory>>>,
    shutdown: CancellationToken,
) {
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last: Option<LastRead> = None;
    let mut skipped_before = Vec::new();
    let mut answering = true;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => return,
            _ = ticks.tick() => {}
        }
        let read = read_worlds(&store).await;
        note_whether_it_answers(&read, &mut answering);
        if let Ok(worlds) = read {
            last = Some(LastRead {
                at: Instant::now(),
                worlds,
            });
        }
        let Some(last) = &last else { continue };
        let listing = listing_of(&last.worlds, last.at.elapsed(), &rules);
        if listing.skipped != skipped_before {
            note_skipped(&listing.skipped, &rules);
            skipped_before = listing.skipped;
        }
        directory.send_replace(Arc::new(listing.directory));
    }
}

async fn read_worlds(store: &Store) -> Result<Vec<ListedWorld>, StorageError> {
    store.ready().await?.list_worlds().await
}

fn note_whether_it_answers(read: &Result<Vec<ListedWorld>, StorageError>, answering: &mut bool) {
    match (read, *answering) {
        (Err(error), true) => note_silence(error),
        (Ok(_), false) => note_return(),
        _ => {}
    }
    *answering = read.is_ok();
}

fn note_silence(error: &StorageError) {
    warn!(%error, "cannot read the worlds; the last list stays and grows older");
}

fn note_return() {
    info!("the database answers again");
}

fn note_skipped(skipped: &[i16], rules: &ListingRules) {
    if !skipped.is_empty() {
        warn!(
            worlds = ?skipped,
            highest = rules.highest_code.number(),
            "worlds the client cannot choose are not listed"
        );
    }
}

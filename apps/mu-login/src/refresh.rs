//! Keeps the directory current by reading the worlds from the database, and keeps the last list while it does not answer.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use storage::{ListedWorld, StorageError, UnreadableWorld, WorldList};
use tokio::sync::{Notify, watch};
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::directory::Directory;
use crate::listing::{ListingRules, listing_of};
use crate::store::Store;

type Read = Result<(Instant, WorldList), StorageError>;

/// Reads at once and then every `every`, until `shutdown`; cached worlds expire even while a read hangs.
pub async fn keep_current(
    store: Arc<Store>,
    every: Duration,
    rules: ListingRules,
    directory: Arc<watch::Sender<Arc<Directory>>>,
    shutdown: CancellationToken,
) {
    let changes = Notify::new();
    let listener = listen(&store, &changes, every);
    tokio::pin!(listener);
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut kept = KeptList::new(rules);
    let mut reading = JoinSet::new();
    let mut expires = None;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            () = expire_at(expires) => {},
            never = &mut listener => match never {},
            () = changes.notified(), if reading.is_empty() => {
                ticks.reset();
                reading.spawn(read_worlds(Arc::clone(&store)));
                continue;
            }
            _ = ticks.tick() => kept.poll(&mut reading, &store),
            Some(read) = reading.join_next() => kept.take(read),
        }
        expires = kept.publish(&directory);
    }
    reading.shutdown().await;
}

// One pending refresh covers every notice received while a read is running.
async fn listen(store: &Store, changes: &Notify, retry: Duration) -> Infallible {
    let mut reported = false;
    let mut last_retry = None;
    loop {
        match receive_changes(store, changes, &mut reported).await {
            Ok(()) if last_retry.is_none_or(|at: Instant| at.elapsed() >= retry) => {
                last_retry = Some(Instant::now());
                continue;
            }
            Ok(()) => note_disconnect(),
            Err(error) if !reported => {
                note_unavailable(&error);
                reported = true;
            }
            Err(_) => {}
        }
        sleep(retry).await;
    }
}

async fn receive_changes(store: &Store, changes: &Notify, reported: &mut bool) -> Result<(), StorageError> {
    let mut listener = store.ready().await?.listen_for_world_changes().await?;
    if *reported {
        note_subscribed();
        *reported = false;
    }
    // Read after LISTEN commits to cover changes that happened before the subscription.
    changes.notify_one();
    while listener.next_change().await?.is_some() {
        changes.notify_one();
        tokio::task::consume_budget().await;
    }
    Ok(())
}

fn note_disconnect() {
    warn!("world listener disconnected again, delaying reconnection");
}

fn note_unavailable(error: &StorageError) {
    warn!(%error, "world notifications unavailable; periodic reads continue");
}

fn note_subscribed() {
    info!("world notifications available again");
}

async fn read_worlds(store: Arc<Store>) -> Read {
    let (at, mut list) = store.ready().await?.list_worlds_timed(Instant::now).await?;
    if let Some(startup) = store.startup() {
        startup.check_owner(&mut list.worlds).await;
    }
    Ok((at, list))
}

async fn expire_at(deadline: Option<Instant>) {
    match deadline {
        Some(when) => sleep_until(when).await,
        None => std::future::pending().await,
    }
}

struct LastRead {
    at: Instant,
    worlds: Vec<ListedWorld>,
}

/// The last list read, and what was already said about it in the log.
struct KeptList {
    rules: ListingRules,
    last: Option<LastRead>,
    skipped_before: Vec<i16>,
    skipped_for_address_before: Vec<i16>,
    unreadable_before: Vec<UnreadableWorld>,
    answering: bool,
}

impl KeptList {
    fn new(rules: ListingRules) -> Self {
        Self {
            rules,
            last: None,
            skipped_before: Vec::new(),
            skipped_for_address_before: Vec::new(),
            unreadable_before: Vec::new(),
            answering: true,
        }
    }

    fn poll(&mut self, reading: &mut JoinSet<Read>, store: &Arc<Store>) {
        if reading.is_empty() {
            reading.spawn(read_worlds(Arc::clone(store)));
        } else {
            self.note_still_reading();
        }
    }

    fn take(&mut self, result: Result<Read, tokio::task::JoinError>) {
        let read = result
            .unwrap_or_else(|error| Err(StorageError::Failed(format!("the read of the worlds stopped: {error}"))));
        match read {
            Ok((started, list)) => {
                if !self.answering {
                    note_return();
                }
                self.answering = true;
                note_unreadable(list.unreadable, &mut self.unreadable_before);
                self.last = Some(LastRead {
                    at: started,
                    worlds: list.worlds,
                });
            }
            Err(error) => self.note_silence(|| note_failure(&error)),
        }
    }

    fn note_still_reading(&mut self) {
        self.note_silence(note_slowness);
    }

    fn note_silence(&mut self, note: impl FnOnce()) {
        if self.answering {
            note();
        }
        self.answering = false;
    }

    /// The last list, aged by the time since it was read; `None` before the first read.
    fn publish(&mut self, directory: &watch::Sender<Arc<Directory>>) -> Option<Instant> {
        let last = self.last.as_ref()?;
        let listing = listing_of(&last.worlds, last.at, Instant::now(), &self.rules);
        if listing.skipped != self.skipped_before {
            note_skipped(&listing.skipped, &self.rules);
            self.skipped_before = listing.skipped;
        }
        if listing.skipped_for_address != self.skipped_for_address_before {
            if !listing.skipped_for_address.is_empty() {
                warn!(
                    worlds = ?listing.skipped_for_address,
                    "worlds with addresses outside graphic ASCII are omitted from the directory"
                );
            }
            self.skipped_for_address_before = listing.skipped_for_address;
        }
        // An age exactly equal to seen_within is still valid.
        let expires = listing
            .valid_through
            .and_then(|age| age.checked_add(Duration::from_nanos(1)))
            .and_then(|age| last.at.checked_add(age));
        directory.send_replace(Arc::new(listing.directory));
        expires
    }
}

fn note_failure(error: &StorageError) {
    warn!(%error, "cannot read the worlds; the last list stays and grows older");
}

fn note_slowness() {
    warn!("the database is slow to give the worlds; the last list stays and grows older");
}

fn note_return() {
    info!("the database answers again");
}

/// Once per change, so a row that stays bad does not fill the log.
fn note_unreadable(unreadable: Vec<UnreadableWorld>, before: &mut Vec<UnreadableWorld>) {
    if unreadable != *before {
        for row in &unreadable {
            warn!(world = row.id.number(), problem = %row.problem, "a world row cannot be read; the list leaves it out");
        }
        *before = unreadable;
    }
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

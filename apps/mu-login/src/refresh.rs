//! Keeps the directory current by reading the worlds from the database, and keeps the last list while it does not answer.

use std::sync::Arc;
use std::time::Duration;

use storage::{ListedWorld, StorageError, UnreadableWorld, WorldList};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};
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
    let mut ticks = interval(every);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut kept = KeptList::new(rules);
    let mut reading: Option<JoinHandle<Read>> = None;
    let mut expires = None;
    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,
            () = expire_at(expires) => {},
            _ = ticks.tick() => match &reading {
                Some(_) => kept.note_still_reading(),
                None => reading = Some(tokio::spawn(read_worlds(Arc::clone(&store)))),
            },
            read = finished(&mut reading) => {
                reading = None;
                kept.take(read);
            }
        }
        if let Some((current, deadline)) = kept.directory() {
            expires = deadline;
            directory.send_replace(Arc::new(current));
        }
    }
    if let Some(read) = reading {
        read.abort();
    }
}

async fn read_worlds(store: Arc<Store>) -> Read {
    store.ready().await?.list_worlds_timed(Instant::now).await
}

async fn expire_at(deadline: Option<Instant>) {
    match deadline {
        Some(when) => sleep_until(when).await,
        None => std::future::pending().await,
    }
}

/// Never ends while nothing is being read.
async fn finished(reading: &mut Option<JoinHandle<Read>>) -> Read {
    match reading {
        Some(read) => read
            .await
            .unwrap_or_else(|error| Err(StorageError::Failed(format!("the read of the worlds stopped: {error}")))),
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

    fn take(&mut self, read: Read) {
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
    fn directory(&mut self) -> Option<(Directory, Option<Instant>)> {
        let last = self.last.as_ref()?;
        let mut listing = listing_of(&last.worlds, last.at.elapsed(), &self.rules);
        listing.directory.read_at = Some(last.at);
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
        Some((listing.directory, expires))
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

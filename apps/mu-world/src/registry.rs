//! Keeps the world's row in the database: announces it, renews it while it lives and retires it when it stops.

use std::time::Duration;

use storage::{Announcement, Database, Renewal, RunId, StorageError, WorldAnnouncement};
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval_at, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistrySettings {
    pub renew_every: Duration,
    /// A world renewed within this time is not taken by another run.
    pub takeover_after: Duration,
}

/// What the world tells the login server about itself on each renewal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    pub player_count: u32,
    pub is_accepting_players: bool,
}

impl Presence {
    pub const CLOSED: Presence = Presence {
        player_count: 0,
        is_accepting_players: false,
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    /// Another run of this world number is alive, and this one waits for it to leave or to go quiet.
    Waiting,
    Registered,
    /// The database does not answer; the row grows older and the world shows closed.
    Unreachable,
    Replaced,
    Retired,
}

impl Registration {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Waiting => "waiting: another mu-world has this number and is alive",
            Self::Registered => "registered",
            Self::Unreachable => "the database does not answer",
            Self::Replaced => "replaced by another mu-world",
            Self::Retired => "retired",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// It was asked to stop, and the world is retired.
    Stopped,
    /// Another run announced this world number: this one must stop.
    Replaced,
}

pub struct Registry {
    pub database: Database,
    pub world: WorldAnnouncement,
    pub settings: RegistrySettings,
    pub presence: watch::Receiver<Presence>,
    pub registration: watch::Sender<Registration>,
}

impl Registry {
    pub async fn run(self, shutdown: CancellationToken) -> Outcome {
        let Some(run) = self.announce(&shutdown).await else {
            return Outcome::Stopped;
        };
        let outcome = self.renew_until_the_end(run, &shutdown).await;
        match outcome {
            Outcome::Stopped => self.retire(run).await,
            Outcome::Replaced => {
                self.registration.send_replace(Registration::Replaced);
            }
        }
        outcome
    }

    /// `None` when the stop came first.
    async fn announce(&self, shutdown: &CancellationToken) -> Option<RunId> {
        loop {
            let wait = match self.try_to_announce().await {
                Ok(Announcement::Started(run)) => return Some(run),
                Ok(Announcement::Occupied { retry_after }) => {
                    self.registration.send_replace(Registration::Waiting);
                    note_occupied(&self.world, retry_after);
                    retry_after
                }
                Err(error) => {
                    self.registration.send_replace(Registration::Unreachable);
                    note_unreachable(&error);
                    self.settings.renew_every
                }
            };
            tokio::select! {
                () = shutdown.cancelled() => return None,
                () = sleep(wait) => {}
            }
        }
    }

    async fn try_to_announce(&self) -> Result<Announcement, StorageError> {
        let result = self
            .database
            .announce_world(&self.world, self.settings.takeover_after)
            .await?;
        if let Announcement::Started(_) = result {
            self.registration.send_replace(Registration::Registered);
            info!(
                world = self.world.id.number(),
                name = self.world.name,
                "world announced"
            );
        }
        Ok(result)
    }

    async fn renew_until_the_end(&self, run: RunId, shutdown: &CancellationToken) -> Outcome {
        let every = self.settings.renew_every;
        let mut ticks = interval_at(tokio::time::Instant::now() + every, every);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return Outcome::Stopped,
                _ = ticks.tick() => {}
            }
            if self.renew(run).await == Some(Renewal::Replaced) {
                return Outcome::Replaced;
            }
        }
    }

    /// `None` while the database does not answer.
    async fn renew(&self, run: RunId) -> Option<Renewal> {
        let presence = *self.presence.borrow();
        let renewal = self
            .database
            .renew_world(self.world.id, run, presence.player_count, presence.is_accepting_players)
            .await;
        match renewal {
            Ok(renewal) => {
                self.note_answering();
                Some(renewal)
            }
            Err(error) => {
                self.note_silence(&error);
                None
            }
        }
    }

    fn note_answering(&self) {
        let before = self.registration.send_replace(Registration::Registered);
        if before == Registration::Unreachable {
            info!("the database answers again");
        }
    }

    fn note_silence(&self, error: &StorageError) {
        let before = self.registration.send_replace(Registration::Unreachable);
        if before != Registration::Unreachable {
            warn!(%error, "cannot renew the world; its row grows older and the login server will show it closed");
        }
    }

    async fn retire(&self, run: RunId) {
        let retired = self.database.retire_world(self.world.id, run).await;
        note_retirement(self.world.id.number(), retired.as_ref().err());
        self.registration.send_replace(Registration::Retired);
    }
}

fn note_retirement(world: i16, failure: Option<&StorageError>) {
    match failure {
        None => note_retired(world),
        Some(error) => note_not_retired(error),
    }
}

fn note_retired(world: i16) {
    info!(world, "world retired");
}

fn note_not_retired(error: &StorageError) {
    warn!(%error, "cannot retire the world; it shows closed when its time runs out");
}

fn note_occupied(world: &WorldAnnouncement, retry_after: Duration) {
    warn!(
        world = world.id.number(),
        retry_in_seconds = retry_after.as_secs(),
        "another mu-world has this number and renewed recently; waiting for it to leave or to go quiet"
    );
}

fn note_unreachable(error: &StorageError) {
    warn!(%error, "cannot announce the world yet; trying again");
}

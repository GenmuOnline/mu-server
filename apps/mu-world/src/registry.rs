//! Keeps the world's row in the database: announces it, renews it while it lives and retires it when it stops.

use std::{future::pending, time::Duration};

use storage::{Announcement, Database, Renewal, RunId, StorageError, WorldAnnouncement};
use tokio::sync::watch;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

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
    /// The database answers with a refusal; the log says which.
    Refused,
    Replaced,
    Retired,
}

impl Registration {
    pub fn describe(self) -> &'static str {
        match self {
            Self::Waiting => "waiting: another mu-world has this number and is alive",
            Self::Registered => "registered",
            Self::Unreachable => "the database does not answer",
            Self::Refused => "the database refuses the world; the log says why",
            Self::Replaced => "replaced by another mu-world",
            Self::Retired => "retired",
        }
    }

    fn unavailable(error: &StorageError) -> Self {
        match error {
            StorageError::Unavailable(_) => Self::Unreachable,
            StorageError::Failed(_) => Self::Refused,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was asked to stop and retired the world if it owned it.
    Stopped,
    /// The database failed to clear sessions or retire the world when asked to stop.
    CleanupFailed(StorageError),
    /// Another run announced this world number: this one must stop.
    Replaced,
    /// The database refused the announcement or its preparation.
    Refused(StorageError),
}

pub struct Registry {
    pub database: Database,
    pub world: WorldAnnouncement,
    pub settings: RegistrySettings,
    pub presence: watch::Receiver<Presence>,
    pub registration: watch::Sender<Registration>,
}

#[derive(Clone, Copy)]
pub(crate) struct Confirmation {
    pub(crate) at: Instant,
    pub(crate) continuous_since: Instant,
    pub(crate) accepting: bool,
}

pub(crate) struct Renewals {
    pub(crate) confirmed: watch::Sender<Confirmation>,
    pub(crate) close_after: Duration,
}

impl Renewals {
    pub(crate) fn confirm(&self, presence: Presence) {
        let now = Instant::now();
        self.confirmed.send_modify(|confirmation| {
            if now.duration_since(confirmation.at) >= self.close_after {
                confirmation.continuous_since = now;
            }
            confirmation.at = now;
            confirmation.accepting = presence.is_accepting_players;
        });
    }
}

impl Registry {
    pub async fn run(self, shutdown: CancellationToken) -> Outcome {
        self.run_with_owner(shutdown, None, |_| {}).await
    }

    pub(crate) async fn run_with_owner(
        mut self,
        shutdown: CancellationToken,
        renewals: Option<Renewals>,
        ready: impl FnOnce(RunId),
    ) -> Outcome {
        let run = match self.announce(&shutdown).await {
            Ok(run) => run,
            Err(early) => return early,
        };
        if let Err(early) = self.prepare(run, &shutdown).await {
            return early;
        }
        if !shutdown.is_cancelled() {
            if let Some(updates) = &renewals {
                updates.confirm(Presence::CLOSED);
            }
            ready(run);
            self.announce_ready();
        }
        self.renew_until_the_end(run, &shutdown, renewals.as_ref()).await
    }

    /// Ends early with `Stopped` when the stop comes first, or with `Refused` when trying again cannot help.
    async fn announce(&self, shutdown: &CancellationToken) -> Result<RunId, Outcome> {
        loop {
            let wait = match self
                .database
                .announce_world(&self.world, self.settings.takeover_after)
                .await
            {
                Ok(Announcement::Started(run)) => return Ok(run),
                Ok(Announcement::Occupied { retry_after }) => {
                    self.registration.send_replace(Registration::Waiting);
                    note_occupied(&self.world, retry_after);
                    retry_after
                }
                Err(silence @ StorageError::Unavailable(_)) => {
                    self.registration.send_replace(Registration::Unreachable);
                    note_unreachable(&silence);
                    self.settings.renew_every
                }
                Err(refusal @ StorageError::Failed(_)) => return Err(self.refused(refusal)),
            };
            tokio::select! {
                () = shutdown.cancelled() => return Err(Outcome::Stopped),
                () = sleep(wait) => {}
            }
        }
    }

    fn refused(&self, refusal: StorageError) -> Outcome {
        self.registration.send_replace(Registration::Refused);
        error!(%refusal, "cannot announce the world; the database refuses it");
        Outcome::Refused(refusal)
    }

    async fn prepare(&self, run: RunId, shutdown: &CancellationToken) -> Result<(), Outcome> {
        let verified = tokio::select! {
            biased;
            () = shutdown.cancelled() => return Err(self.stop(run).await),
            verified = self.verify_clean_ownership(run) => verified,
        };
        self.finish_preparation(run, verified).await
    }

    async fn finish_preparation(&self, run: RunId, verified: Result<Renewal, StorageError>) -> Result<(), Outcome> {
        match verified {
            Ok(Renewal::Renewed) => Ok(()),
            Ok(Renewal::Replaced) => Err(self.replaced()),
            Err(refusal) => {
                let _ = self.retire(run).await;
                Err(self.refused(refusal))
            }
        }
    }

    async fn verify_clean_ownership(&self, run: RunId) -> Result<Renewal, StorageError> {
        self.database.clear_sessions_of(self.world.id, run).await?;
        // Zero cleared sessions also means the run may have lost ownership.
        self.renew_presence(run, Presence::CLOSED).await
    }

    fn announce_ready(&self) {
        self.registration.send_replace(Registration::Registered);
        info!(
            world = self.world.id.number(),
            name = self.world.name,
            "world announced"
        );
    }

    async fn renew_until_the_end(
        &mut self,
        run: RunId,
        shutdown: &CancellationToken,
        renewals: Option<&Renewals>,
    ) -> Outcome {
        let every = self.settings.renew_every;
        let mut ticks = interval_at(tokio::time::Instant::now() + every, every);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => break,
                _ = ticks.tick() => {},
                () = presence_changed(&mut self.presence) => {},
            }
            if self.renew(run, renewals).await == Some(Renewal::Replaced) {
                return self.replaced();
            }
        }
        self.stop(run).await
    }

    async fn renew(&mut self, run: RunId, renewals: Option<&Renewals>) -> Option<Renewal> {
        let presence = *self.presence.borrow_and_update();
        // Wait for the UPDATE because a timed-out write could still commit after a newer announcement.
        match self.renew_presence(run, presence).await {
            Ok(Renewal::Renewed) => {
                self.note_answering();
                if let Some(updates) = renewals {
                    updates.confirm(presence);
                }
                Some(Renewal::Renewed)
            }
            Ok(Renewal::Replaced) => Some(Renewal::Replaced),
            Err(error) => {
                self.note_trouble(&error);
                None
            }
        }
    }

    async fn renew_presence(&self, run: RunId, presence: Presence) -> Result<Renewal, StorageError> {
        self.database
            .renew_world(self.world.id, run, presence.player_count, presence.is_accepting_players)
            .await
    }

    fn replaced(&self) -> Outcome {
        self.registration.send_replace(Registration::Replaced);
        warn!(world = self.world.id.number(), "another run took the world");
        Outcome::Replaced
    }

    fn note_answering(&self) {
        let before = self.registration.send_replace(Registration::Registered);
        match before {
            Registration::Unreachable => note_answers_again(),
            Registration::Refused => note_takes_renewals_again(),
            _ => {}
        }
    }

    /// Once per change, so a database that stays down or keeps refusing does not fill the log.
    fn note_trouble(&self, error: &StorageError) {
        let now = Registration::unavailable(error);
        let before = self.registration.send_replace(now);
        if before != now {
            warn!(%error, "cannot renew the world; its row grows older and the login server will show it closed");
        }
    }

    async fn stop(&self, run: RunId) -> Outcome {
        match self.renew_presence(run, Presence::CLOSED).await {
            Ok(Renewal::Renewed) => {}
            Ok(Renewal::Replaced) => return self.replaced(),
            Err(error) => note_closing_failure(self.world.id.number(), &error),
        }
        self.clear_and_retire(run).await
    }

    async fn clear_and_retire(&self, run: RunId) -> Outcome {
        let cleared = self.database.clear_sessions_of(self.world.id, run).await;
        if let Err(error) = &cleared {
            note_session_cleanup_failure(self.world.id.number(), error);
        }
        let retired = self.retire(run).await;
        self.registration.send_replace(
            retired
                .as_ref()
                .map_or_else(Registration::unavailable, |_| Registration::Retired),
        );
        retired
            .and(cleared)
            .map_or_else(Outcome::CleanupFailed, |_| Outcome::Stopped)
    }

    async fn retire(&self, run: RunId) -> Result<(), StorageError> {
        let result = self.database.retire_world(self.world.id, run).await;
        note_retirement(self.world.id.number(), result.as_ref());
        result
    }
}

async fn presence_changed(presence: &mut watch::Receiver<Presence>) {
    if presence.changed().await.is_err() {
        // A closed watch leaves only the scheduled renewals.
        pending::<()>().await;
    }
}

fn note_session_cleanup_failure(world: i16, error: &StorageError) {
    warn!(%error, world, "cannot clear the world's sessions");
}

fn note_closing_failure(world: i16, error: &StorageError) {
    warn!(%error, world, "cannot mark the world closed before clearing its sessions");
}

fn note_retirement(world: i16, result: Result<&(), &StorageError>) {
    match result {
        Ok(()) => info!(world, "world retired"),
        Err(error) => note_retirement_failure(world, error),
    }
}

fn note_retirement_failure(world: i16, error: &StorageError) {
    warn!(%error, world, "cannot retire the world; it shows closed when its time runs out");
}

fn note_answers_again() {
    info!("the database answers again");
}

fn note_takes_renewals_again() {
    info!("the database takes the renewals again");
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

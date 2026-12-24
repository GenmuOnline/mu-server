//! Spends free points and stores the milestone of each one as it happens.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};

use game::Stat;
use runtime::{CloseReason, Flow};
use storage::{AfterSave, CharacterSave, PositionSave, SaveResult, SessionToken, StatPoints, StorageError};
use tokio::time::timeout;
use tracing::warn;

use super::owners::{Link, Played, Playing};
use super::saves::{Checkpoint, Progress};
use super::{Account, Presence, PresenceSession, database_deadline};
use crate::world_thread::stats::{StatOutcome, refused_stat};

/// A write found the selection lost: ownership has to be settled once the playing lock is free.
pub(super) struct SelectionLost;

impl PresenceSession {
    /// The simulation answers the client; this keeps what it says was spent.
    pub(crate) async fn add_stat_point(&self, stat: Stat, index: u16) -> Flow {
        let presence = self.presence.clone();
        let (link, token) = (self.link.clone(), self.token);
        let account = Arc::downgrade(&self.account);
        // A dropped connection must not leave a spent point out of the checkpoint.
        let task = self
            .presence
            .0
            .jobs
            .spawn(async move { presence.spend_point(&link, (token, account), (stat, index)).await });
        match task {
            Some(task) => task.await.unwrap_or(Flow::Close(CloseReason::Shutdown)),
            None => refused_stat(),
        }
    }
}

impl Presence {
    async fn spend_point(&self, link: &Link, owner: (SessionToken, Weak<Account>), (stat, index): (Stat, u16)) -> Flow {
        let Ok(mut playing) = timeout(self.0.limits.database_timeout, link.playing.lock()).await else {
            return refused_stat();
        };
        let Some(Playing::Active(played)) = playing.as_mut() else {
            return refused_stat();
        };
        if !played.progress.may_spend() {
            return refused_stat();
        }
        match self.0.world.add_stat_point(played.player, index, stat).await {
            StatOutcome::Spent(points) => {
                keep(played, points);
                self.queue_milestone(played.clone(), owner);
                Flow::Reply(Vec::new())
            }
            StatOutcome::Refused => Flow::Reply(Vec::new()),
            StatOutcome::Unanswered => refused_stat(),
        }
    }

    /// Stores any pending progress before an item is spent on it; false while some stays unsaved.
    pub(super) async fn confirm_growth(&self, played: &Played, token: SessionToken) -> Result<bool, SelectionLost> {
        let (live, progress) = (&played.inventory.live, &played.progress);
        let pending = || progress.may_spend() && live.unsaved().is_some();
        if pending() {
            let wait = self.0.limits.database_timeout;
            let Ok(mut checkpoint) = timeout(wait, progress.checkpoint.lock()).await else {
                return Ok(false);
            };
            // The wait may have cost the session, or let another writer store it all.
            if pending() {
                self.save_before_spending(played, token, &mut checkpoint).await?;
            }
        }
        // Only a confirmed write clears what was unsaved.
        Ok(progress.may_spend() && live.unsaved().is_none())
    }

    async fn save_before_spending(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<(), SelectionLost> {
        match self.save_points(played, token, checkpoint).await {
            Ok(Some(SaveResult::NotPlaying | SaveResult::Stale)) => {
                // Vetoed while the caller still holds the playing lock, so nothing else is spent.
                played.progress.disowned.store(true, Ordering::Release);
                return Err(SelectionLost);
            }
            Ok(_) => {}
            Err(error) => {
                warn!(character = ?played.character.id, %error, "cannot save progress before spending an item");
            }
        }
        Ok(())
    }

    // The session never waits for PostgreSQL; one waiting writer takes whatever is pending.
    fn queue_milestone(&self, played: Arc<Played>, owner: (SessionToken, Weak<Account>)) {
        if played.progress.milestone_queued.swap(true, Ordering::AcqRel) {
            return;
        }
        let presence = self.clone();
        // Refused only while shutting down, where the final save carries the points.
        drop(
            self.0
                .jobs
                .spawn(async move { presence.write_milestone(&played, owner).await }),
        );
    }

    async fn write_milestone(&self, played: &Played, (token, account): (SessionToken, Weak<Account>)) {
        let mut checkpoint = played.progress.checkpoint.lock().await;
        played.progress.milestone_queued.store(false, Ordering::Release);
        // A final save carries the points itself.
        if played.progress.stopped.is_cancelled() || played.progress.stale.is_completed() {
            return;
        }
        let outcome = self.save_points(played, token, &mut checkpoint).await;
        drop(checkpoint);
        self.follow_milestone(played, &account, outcome).await;
    }

    async fn follow_milestone(
        &self,
        played: &Played,
        account: &Weak<Account>,
        outcome: Result<Option<SaveResult>, StorageError>,
    ) {
        match outcome {
            Ok(Some(SaveResult::NotPlaying | SaveResult::Stale)) => self.confirm_ownership(played, account).await,
            Ok(_) => {}
            // What failed stays pending, and the next save carries it.
            Err(error) => warn!(character = ?played.character.id, %error, "cannot save a spent point yet"),
        }
    }

    // A rotated token looks the same as a lost selection until the account is checked.
    pub(super) async fn confirm_ownership(&self, played: &Played, account: &Weak<Account>) {
        let progress = &played.progress;
        progress.disowned.store(true, Ordering::Release);
        while progress.disowned.load(Ordering::Acquire) {
            let Some(account) = account.upgrade() else { return };
            match self.reconcile_account(&account).await {
                // Settled for whoever the account holds now; a character it no longer plays stays vetoed.
                Ok(true) => return,
                Ok(false) => {}
                Err(error) => warn!(character = ?played.character.id, %error, "cannot confirm who plays the character"),
            }
            if !self.pause_before_checking_again(progress).await {
                return;
            }
        }
    }

    /// False once nothing is left to check: the character is stored or the world is stopping.
    async fn pause_before_checking_again(&self, progress: &Progress) -> bool {
        let pause = timeout(self.0.limits.retry_interval, progress.stopped.cancelled());
        matches!(self.0.jobs.shutdown.run_until_cancelled(pause).await, Some(Err(_)))
    }

    // Wear goes first: an earlier wear write of unknown outcome holds the revision this one would take.
    async fn save_points(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Option<SaveResult>, StorageError> {
        let wear = self.flush_wear_locked(played, token, checkpoint).await?;
        if let Some(refusal) = wear.refusal() {
            return Ok(Some(refusal));
        }
        let Some(save) = self.milestone(played, checkpoint).await else {
            return Ok(None);
        };
        checkpoint.uncertain = Some(save);
        let write = self
            .0
            .database
            .save_character(self.0.run, token, save, AfterSave::KeepPlaying);
        let result = database_deadline(self.0.limits.database_timeout, "save_stat_point", write).await?;
        checkpoint.uncertain = None;
        match result {
            SaveResult::Saved(version) => checkpoint.confirm(version, save),
            SaveResult::Stale => drop(played.stale_position()),
            SaveResult::NotPlaying => {}
        }
        Ok(Some(result))
    }

    /// The unsaved points, with their experience when they also bring a level.
    async fn milestone(&self, played: &Played, checkpoint: &Checkpoint) -> Option<CharacterSave> {
        let position = PositionSave {
            character: played.character.id,
            expected: checkpoint.version,
            position: checkpoint.position(),
        };
        let (condition, stat_points) = self.growth_to_store(played, checkpoint).await?;
        Some(CharacterSave {
            position,
            condition,
            stat_points: Some(stat_points),
        })
    }
}

/// What later equipment rules and the next entry read.
fn keep(played: &mut Arc<Played>, points: StatPoints) {
    let character = Arc::make_mut(&mut Arc::make_mut(played).character);
    character.strength = points.strength;
    character.agility = points.agility;
    character.vitality = points.vitality;
    character.energy = points.energy;
    character.command = points.command;
    character.unspent_stat_points = points.unspent_stat_points;
}

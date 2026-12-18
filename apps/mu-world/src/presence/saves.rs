use std::sync::{Arc, Weak};

use game::PlayerId;
use storage::{
    AfterSave, CharacterPosition, PositionSave, SaveResult, SaveVersion, SessionToken, StorageError, StoredCharacter,
};
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::schedule::{first_save, next_save};
use super::{Account, OwnerState, Played, Presence, PresenceSession, database_deadline};
use crate::profile::direction_byte;

mod reconcile;

// Shared across reconnects and copy-on-write updates of the walk and settings caches.
pub(super) struct Progress {
    checkpoint: Mutex<Checkpoint>,
    pub(super) stopped: CancellationToken,
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.stopped.cancel();
    }
}

struct Checkpoint {
    version: SaveVersion,
    position: CharacterPosition,
    uncertain: Option<PositionSave>,
}

fn stored_position(character: &StoredCharacter) -> CharacterPosition {
    CharacterPosition {
        map_number: character.map_number,
        x: character.position_x,
        y: character.position_y,
        facing_direction: character.facing_direction,
    }
}

impl PresenceSession {
    pub(super) fn prepare_position(
        &self,
        character: &StoredCharacter,
    ) -> (Arc<Progress>, tokio::sync::oneshot::Sender<PlayerId>) {
        let stopped = CancellationToken::new();
        let progress = Arc::new(Progress {
            checkpoint: Mutex::new(Checkpoint {
                version: character.save_version,
                position: stored_position(character),
                uncertain: None,
            }),
            stopped: stopped.clone(),
        });
        let account = Arc::downgrade(&self.account);
        let presence = self.presence.clone();
        let (confirmed, entered) = tokio::sync::oneshot::channel();
        let _ = self.presence.0.jobs.spawn(async move {
            let Some(Ok(player)) = presence.0.jobs.shutdown.run_until_cancelled(entered).await else {
                return;
            };
            let due = first_save(Instant::now(), presence.0.limits.save_interval, player);
            presence.periodic_saves(account, player, stopped, due).await;
        });
        (progress, confirmed)
    }
}

// Release both guards before calling the simulation or SQL so this player can keep walking.
async fn current_player(account: &Weak<Account>, player: PlayerId) -> Option<(SessionToken, Arc<Played>)> {
    let account = account.upgrade()?;
    let owner = account.owner.lock().await;
    let current = owner.as_ref()?;
    let played = match &current.state {
        OwnerState::Online(link) => link.playing.lock().await.as_ref()?.played().clone(),
        OwnerState::Detached(detached) => detached.played.clone(),
    };
    (played.player == player).then_some((current.token, played))
}

enum IdlePosition {
    Skip,
    Verify,
}

impl Presence {
    async fn wait_for_save(
        &self,
        account: &Weak<Account>,
        stopped: &CancellationToken,
        player: PlayerId,
        wake: Instant,
    ) -> Option<(SessionToken, Arc<Played>)> {
        tokio::select! {
            biased;
            () = self.0.jobs.shutdown.cancelled() => None,
            () = stopped.cancelled() => None,
            current = async {
                sleep_until(wake).await;
                current_player(account, player).await
            } => current,
        }
    }

    async fn periodic_saves(
        &self,
        account: Weak<Account>,
        player: PlayerId,
        stopped: CancellationToken,
        mut due: Instant,
    ) {
        let limits = self.0.limits;
        let mut retry = limits.retry_interval.min(limits.save_interval);
        let mut wake = due;
        loop {
            let current = self.wait_for_save(&account, &stopped, player, wake).await;
            let Some((token, played)) = current else { return };
            let started = Instant::now();
            match self.save_position(&played, token, AfterSave::KeepPlaying).await {
                Ok(_) => {
                    // A deadline crossed during SQL calls for one fresh snapshot as soon as the write finishes.
                    due = next_save(due, limits.save_interval, started);
                    wake = due;
                    retry = limits.retry_interval.min(limits.save_interval);
                }
                Err(error) => {
                    warn!(?player, %error, "cannot save position, retrying");
                    wake = Instant::now() + retry;
                    retry = retry.saturating_mul(2).min(limits.save_interval);
                }
            }
        }
    }

    pub(super) async fn save_position(
        &self,
        played: &Played,
        token: SessionToken,
        after: AfterSave,
    ) -> Result<bool, StorageError> {
        let outcome = self.save_checkpoint(played, token, after, IdlePosition::Skip).await?;
        Ok(matches!(outcome, Some(SaveResult::Saved(_))))
    }

    async fn capture_position<'a>(
        &self,
        played: &'a Played,
        periodic: bool,
    ) -> Option<(CharacterPosition, MutexGuard<'a, Checkpoint>)> {
        let progress = &played.progress;
        if periodic {
            // Recovery and the timer must sample positions in the same order as their writes.
            let checkpoint = progress.checkpoint.lock().await;
            if progress.stopped.is_cancelled() {
                return None;
            }
            return Some((self.snapshot(played, true).await?, checkpoint));
        }
        // Freeze at the exit deadline, even while a periodic commit is pending.
        progress.stopped.cancel();
        let position = self.snapshot(played, false).await?;
        Some((position, progress.checkpoint.lock().await))
    }

    async fn save_checkpoint(
        &self,
        played: &Played,
        token: SessionToken,
        after: AfterSave,
        idle: IdlePosition,
    ) -> Result<Option<SaveResult>, StorageError> {
        let periodic = after == AfterSave::KeepPlaying;
        let Some((position, mut checkpoint)) = self.capture_position(played, periodic).await else {
            return Ok(None);
        };
        // Queue outside the database deadline and release the slot before any retry delay.
        let _slot = if self.0.jobs.shutdown.is_cancelled() {
            Some(
                self.0
                    .shutdown_writes
                    .acquire()
                    .await
                    .map_err(|_| StorageError::Unavailable("shutdown position queue closed".into()))?,
            )
        } else {
            None
        };
        if periodic && played.progress.stopped.is_cancelled() {
            return Ok(None);
        }
        let pending = checkpoint.uncertain;
        if let Some(attempt) = pending {
            let result = self.recover(token, attempt, &mut checkpoint).await?;
            if !matches!(result, SaveResult::Saved(_)) {
                return Ok(Some(result));
            }
        }
        // The player may have finished leaving while recovery waited for the session lock.
        if periodic && played.progress.stopped.is_cancelled() {
            return Ok(None);
        }
        let save = PositionSave {
            character: played.character.id,
            expected: checkpoint.version,
            position,
        };
        if periodic && checkpoint.position == position {
            if pending.is_none() && matches!(idle, IdlePosition::Verify) {
                return self.verify_idle_position(token, save).await.map(Some);
            }
            return Ok(Some(SaveResult::Saved(checkpoint.version)));
        }
        self.write_position(token, save, after, &mut checkpoint).await.map(Some)
    }

    async fn snapshot(&self, played: &Played, periodic: bool) -> Option<CharacterPosition> {
        let position = self
            .0
            .simulation_lost
            .run_until_cancelled(async {
                if periodic {
                    self.0.world.position(played.player).await
                } else {
                    self.0.world.stop_for_exit(played.player).await
                }
            })
            .await
            .flatten();
        let position = position?;
        Some(CharacterPosition {
            map_number: position.map.0,
            x: position.cell.x,
            y: position.cell.y,
            facing_direction: direction_byte(position.facing),
        })
    }

    async fn write_position(
        &self,
        token: SessionToken,
        save: PositionSave,
        after: AfterSave,
        checkpoint: &mut Checkpoint,
    ) -> Result<SaveResult, StorageError> {
        // Keep the exact attempt across errors or cancellation, including COMMIT.
        checkpoint.uncertain = Some(save);
        let result = database_deadline(
            self.0.limits.database_timeout,
            "save_position",
            self.0.database.save_position(self.0.run, token, save, after),
        )
        .await?;
        checkpoint.uncertain = None;
        if let SaveResult::Saved(version) = result {
            checkpoint.version = version;
            checkpoint.position = save.position;
        } else {
            warn!(character = ?save.character, ?result, "position no longer belongs to this session or version");
        }
        Ok(result)
    }

    async fn read_position(&self, token: SessionToken, attempt: PositionSave) -> Result<SaveResult, StorageError> {
        database_deadline(
            self.0.limits.database_timeout,
            "recover_position",
            self.0.database.recover_position(self.0.run, token, attempt),
        )
        .await
    }

    async fn recover(
        &self,
        token: SessionToken,
        attempt: PositionSave,
        checkpoint: &mut Checkpoint,
    ) -> Result<SaveResult, StorageError> {
        let outcome = self.read_position(token, attempt).await?;
        let SaveResult::Saved(version) = outcome else {
            warn!(character = ?attempt.character, ?outcome, "cannot confirm ownership of pending position");
            return Ok(outcome);
        };
        if version != attempt.expected {
            checkpoint.position = attempt.position;
            checkpoint.version = version;
        }
        checkpoint.uncertain = None;
        Ok(outcome)
    }

    pub(super) async fn finish_position(&self, played: &Played, token: SessionToken, after: AfterSave) -> bool {
        let mut delay = self.0.limits.retry_interval;
        loop {
            match self.save_position(played, token, after).await {
                Ok(saved) => return saved,
                Err(error) => warn!(character = ?played.character.id, %error, "cannot save final position"),
            }
            if timeout(delay, self.0.simulation_lost.cancelled()).await.is_ok() {
                return false;
            }
            delay = delay.saturating_mul(2).min(self.0.limits.save_interval);
        }
    }
}

impl Presence {
    pub(super) async fn flush_accounts(&self, accounts: Vec<Arc<Account>>) {
        let mut pending = tokio::task::JoinSet::new();
        for account in accounts {
            let presence = self.clone();
            pending.spawn(async move { presence.flush_account(account).await });
        }
        while let Some(result) = pending.join_next().await {
            if let Err(error) = result {
                warn!(%error, "a final position task stopped");
                self.0.jobs.failed.cancel();
            }
        }
    }

    async fn flush_account(&self, account: Arc<Account>) {
        let Some(owner) = account.owner.lock().await.take() else {
            return;
        };
        let played = match owner.state {
            OwnerState::Online(link) => link.playing.lock().await.take().map(|playing| playing.played().clone()),
            OwnerState::Detached(detached) => Some(detached.played.clone()),
        };
        if let Some(played) = played {
            self.finish_position(&played, owner.token, AfterSave::CloseSession)
                .await;
            self.remove_player(Some(played.player));
        }
    }
}

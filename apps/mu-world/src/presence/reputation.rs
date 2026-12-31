use std::sync::{Arc, Weak};

use game::PlayerId;
use storage::{ReputationSave, SessionToken, StorageError, StoredReputation};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;

use super::Presence;
use super::jobs::database_deadline;
use super::owners::{Account, Played};
use super::saves::current_player;
use crate::reputation::{ReputationLedger, ReputationWrite};
use crate::world_thread::ToWorld;

pub(super) enum ReputationExit {
    Ready,
    Stale,
    NotSelected,
}

#[derive(Default)]
enum WriterWait {
    #[default]
    Change,
    Retry,
    Replacement(SessionToken),
}

impl WriterWait {
    async fn ready(&self, arrived: &tokio::sync::Notify, interval: std::time::Duration) {
        match self {
            Self::Change => arrived.notified().await,
            Self::Retry => tokio::time::sleep(interval).await,
            Self::Replacement(_) => {
                tokio::select! {
                    () = arrived.notified() => {}
                    () = tokio::time::sleep(interval) => {}
                }
            }
        }
    }

    fn after_write(&self, played: &Played, token: SessionToken, result: Result<ReputationExit, StorageError>) -> Self {
        match result {
            Ok(ReputationExit::Ready | ReputationExit::Stale) => Self::Change,
            Ok(ReputationExit::NotSelected) => Self::Replacement(token),
            Err(error) => {
                if !matches!(self, Self::Retry) {
                    tracing::warn!(character = %played.character.id, %error, "reputation write will retry");
                }
                Self::Retry
            }
        }
    }
}

impl Presence {
    pub(super) async fn reputation_writes(
        &self,
        account: Weak<Account>,
        player: PlayerId,
        stopped: CancellationToken,
        reputation: Arc<ReputationLedger>,
    ) {
        let mut wait = WriterWait::default();
        loop {
            tokio::select! {
                biased;
                () = self.0.jobs.shutdown.cancelled() => return,
                () = stopped.cancelled() => return,
                () = wait.ready(&reputation.arrived, self.0.limits.retry_interval) => {}
            }
            let Some((token, played)) = current_player(&account, player).await else {
                return;
            };
            wait = self.write_reputation_if_owned(&played, token, wait).await;
        }
    }

    async fn write_reputation_if_owned(&self, played: &Played, token: SessionToken, wait: WriterWait) -> WriterWait {
        if matches!(wait, WriterWait::Replacement(lost) if lost == token) {
            return wait;
        }
        wait.after_write(played, token, self.write_reputation(played, token, false).await)
    }

    pub(super) async fn settle_reputation(
        &self,
        played: &Played,
        token: SessionToken,
    ) -> Result<ReputationExit, StorageError> {
        self.write_reputation(played, token, true).await
    }

    async fn write_reputation(
        &self,
        played: &Played,
        token: SessionToken,
        exiting: bool,
    ) -> Result<ReputationExit, StorageError> {
        let Some(ledger) = played.reputation_ledger() else {
            return Ok(ReputationExit::Ready);
        };
        loop {
            let mut writer = ledger.writing.lock().await;
            #[cfg(all(test, feature = "obfuscation"))]
            if exiting {
                ledger.final_write.notify_one();
            }
            if writer.rejected == Some(token) {
                return Ok(ReputationExit::NotSelected);
            }
            let retry_at = writer
                .retry_at
                .filter(|retry_at| *retry_at > Instant::now() && !played.progress.stale.is_completed());
            let Some(retry_at) = retry_at else {
                return self
                    .drain_reputation(played, token, exiting, (ledger, &mut writer))
                    .await;
            };
            drop(writer);
            if !self.wait_for_reputation_retry(played, retry_at, exiting).await? {
                return Ok(ReputationExit::Ready);
            }
        }
    }

    async fn wait_for_reputation_retry(
        &self,
        played: &Played,
        retry_at: Instant,
        exiting: bool,
    ) -> Result<bool, StorageError> {
        tokio::select! {
            biased;
            () = self.0.simulation_lost.cancelled() => Err(StorageError::Unavailable("the simulation stopped".into())),
            () = self.0.jobs.shutdown.cancelled(), if !exiting => Ok(false),
            () = played.progress.stopped.cancelled(), if !exiting => Ok(false),
            () = sleep_until(retry_at) => Ok(true),
        }
    }

    async fn drain_reputation(
        &self,
        played: &Played,
        token: SessionToken,
        exiting: bool,
        (ledger, writer): (&ReputationLedger, &mut ReputationWrite),
    ) -> Result<ReputationExit, StorageError> {
        while let Some((before, next)) = ledger.next() {
            if played.progress.stale.is_completed() {
                return Ok(ReputationExit::Stale);
            }
            if !exiting && played.progress.stopped.is_cancelled() {
                break;
            }
            let after = stored(next)?;
            let previous = writer.uncertain.replace(after.clone());
            let saved = self
                .0
                .database
                .save_reputation(self.0.run, token, played.character.id, (&before, &after));
            let result = database_deadline(self.0.limits.database_timeout, "save reputation", saved).await;
            writer.retry_at =
                (ledger.shared_retry && result.is_err()).then(|| Instant::now() + self.0.limits.retry_interval);
            let result = result?;
            writer.uncertain = None;
            match result {
                ReputationSave::Confirmed => self.confirm_reputation(played, ledger, after, next),
                ReputationSave::NotSelected => {
                    writer.uncertain = previous;
                    writer.rejected = Some(token);
                    return Ok(ReputationExit::NotSelected);
                }
                ReputationSave::Conflict => {
                    tracing::warn!(
                        character = %played.character.id,
                        expected = ?before,
                        proposed = ?after,
                        "reputation checkpoint conflicted; retiring the pending transitions for this stay"
                    );
                    ledger.retire();
                    break;
                }
            }
        }
        Ok(ReputationExit::Ready)
    }

    fn confirm_reputation(
        &self,
        played: &Played,
        ledger: &ReputationLedger,
        after: StoredReputation,
        next: game::ReputationState,
    ) {
        let rank_changed = ledger.confirmed().rank != next.rank;
        ledger.confirm(after, next);
        if rank_changed {
            let _ = self.0.world.send(ToWorld::ReputationConfirmed {
                player: played.player,
                rank: next.rank,
            });
        }
    }

    pub(super) async fn retire_stale_reputation(
        &self,
        played: &Played,
        token: SessionToken,
    ) -> Result<(), StorageError> {
        let Some(ledger) = played.reputation_ledger() else {
            return Ok(());
        };
        #[cfg(all(test, feature = "obfuscation"))]
        ledger.retiring.notify_one();
        let mut writer = ledger.writing.lock().await;
        if writer.rejected == Some(token) {
            return Ok(());
        }
        if let Some(attempted) = writer.uncertain.as_ref() {
            let recovery = self
                .0
                .database
                .recover_reputation(self.0.run, token, played.character.id, attempted);
            let current_matches =
                database_deadline(self.0.limits.database_timeout, "recover reputation", recovery).await?;
            let Some(current_matches) = current_matches else {
                // A local takeover may already own the same selection under a new token.
                writer.rejected = Some(token);
                return Ok(());
            };
            tracing::warn!(
                character = %played.character.id,
                ?attempted, %current_matches,
                "resolved a pending reputation write before retiring the stale stay"
            );
            if current_matches && let Some((_, next)) = ledger.next() {
                self.confirm_reputation(played, ledger, attempted.clone(), next);
            }
            writer.uncertain = None;
            writer.retry_at = None;
        }
        ledger.retire();
        Ok(())
    }
}

impl Played {
    pub(super) fn reputation_ledger(&self) -> Option<&ReputationLedger> {
        self.death.as_ref()?.handle.reputation_ledger.as_deref()
    }
}

fn stored(state: game::ReputationState) -> Result<StoredReputation, StorageError> {
    Ok(StoredReputation {
        rank: state.rank.stored_name().into(),
        murders: state.murders,
        progress: i32::try_from(state.progress)
            .map_err(|_| StorageError::Failed("reputation progress exceeds the character column".into()))?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use super::{Arc, StorageError, WriterWait};
    use tokio::sync::Notify;

    #[derive(Default)]
    struct Store {
        available: AtomicBool,
        attempts: AtomicUsize,
    }

    impl Store {
        fn write(&self) -> Result<(), StorageError> {
            self.attempts.fetch_add(1, Ordering::Relaxed);
            self.available
                .load(Ordering::Relaxed)
                .then_some(())
                .ok_or_else(|| StorageError::Unavailable("test database offline".into()))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn recovery_notifications_cannot_advance_a_retry_after_an_error() {
        let arrived = Arc::new(Notify::new());
        let store = Arc::new(Store::default());
        assert!(store.write().is_err());
        let retry = spawn_retry(&arrived, &store);
        tokio::task::yield_now().await;
        for _ in 0..4 {
            arrived.notify_one();
            tokio::time::advance(Duration::from_millis(249)).await;
            assert_eq!(store.attempts.load(Ordering::Relaxed), 1);
        }
        store.available.store(true, Ordering::Relaxed);
        tokio::time::advance(Duration::from_millis(4)).await;
        assert!(retry.await.unwrap().is_ok());
        assert_eq!(store.attempts.load(Ordering::Relaxed), 2);
    }

    fn spawn_retry(arrived: &Arc<Notify>, store: &Arc<Store>) -> tokio::task::JoinHandle<Result<(), StorageError>> {
        let arrived = Arc::clone(arrived);
        let store = Arc::clone(store);
        tokio::spawn(async move {
            WriterWait::Retry.ready(&arrived, Duration::from_secs(1)).await;
            store.write()
        })
    }
}

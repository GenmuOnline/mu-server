use std::sync::{Arc, Weak};

use game::PlayerId;
use storage::{ReputationSave, SessionToken, StorageError, StoredReputation};
use tokio_util::sync::CancellationToken;

use super::Presence;
use super::jobs::database_deadline;
use super::owners::{Account, Played};
use super::saves::current_player;
use crate::reputation::ReputationLedger;
use crate::world_thread::ToWorld;

#[derive(Default)]
enum WriterWait {
    #[default]
    Change,
    Retry,
    Replacement(SessionToken),
}

impl WriterWait {
    fn after_write(&self, played: &Played, token: SessionToken, result: Result<bool, StorageError>) -> Self {
        match result {
            Ok(true) => Self::Change,
            Ok(false) => Self::Replacement(token),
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
                () = reputation.arrived.notified() => {}
                () = tokio::time::sleep(self.0.limits.retry_interval), if !matches!(wait, WriterWait::Change) => {}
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

    /// Returns false when the token or selection cannot continue to the remaining exit writes.
    pub(super) async fn settle_reputation(&self, played: &Played, token: SessionToken) -> Result<bool, StorageError> {
        self.write_reputation(played, token, true).await
    }

    async fn write_reputation(
        &self,
        played: &Played,
        token: SessionToken,
        exiting: bool,
    ) -> Result<bool, StorageError> {
        let Some(ledger) = played.reputation_ledger() else {
            return Ok(true);
        };
        let mut attempt = ledger.writing.lock().await;
        while let Some((before, next)) = ledger.next() {
            if played.progress.stale.is_completed() {
                return Ok(false);
            }
            if !exiting && played.progress.stopped.is_cancelled() {
                break;
            }
            let after = stored(next)?;
            *attempt = Some(after.clone());
            let saved = self
                .0
                .database
                .save_reputation(self.0.run, token, played.character.id, (&before, &after));
            let result = database_deadline(self.0.limits.database_timeout, "save reputation", saved).await?;
            *attempt = None;
            match result {
                ReputationSave::Confirmed => self.confirm_reputation(played, ledger, after, next),
                ReputationSave::NotSelected => return Ok(false),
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
        Ok(true)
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
        let mut attempt = ledger.writing.lock().await;
        if let Some(attempted) = attempt.as_ref() {
            let recovery = self
                .0
                .database
                .recover_reputation(self.0.run, token, played.character.id, attempted);
            let current_matches =
                database_deadline(self.0.limits.database_timeout, "recover reputation", recovery).await?;
            tracing::warn!(
                character = %played.character.id,
                ?attempted, ?current_matches,
                "resolved a pending reputation write before retiring the stale stay"
            );
            if current_matches == Some(true)
                && let Some((_, next)) = ledger.next()
            {
                self.confirm_reputation(played, ledger, attempted.clone(), next);
            }
            *attempt = None;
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

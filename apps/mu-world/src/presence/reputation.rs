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
        let mut writer = ledger.writing.lock().await;
        if writer.rejected == Some(token) {
            return Ok(ReputationExit::NotSelected);
        }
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
            let result = database_deadline(self.0.limits.database_timeout, "save reputation", saved).await?;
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

use std::sync::{Arc, Weak};

use game::PlayerId;
use storage::{SessionToken, StorageError, StoredReputation};
use tokio_util::sync::CancellationToken;

use super::Presence;
use super::jobs::database_deadline;
use super::owners::{Account, Played};
use super::saves::current_player;
use crate::reputation::ReputationLedger;
use crate::world_thread::ToWorld;

impl Presence {
    pub(super) async fn reputation_writes(
        &self,
        account: Weak<Account>,
        player: PlayerId,
        stopped: CancellationToken,
        reputation: Arc<ReputationLedger>,
    ) {
        let mut retry = false;
        loop {
            tokio::select! {
                biased;
                () = self.0.jobs.shutdown.cancelled() => return,
                () = stopped.cancelled() => return,
                () = reputation.arrived.notified() => {}
                () = tokio::time::sleep(self.0.limits.retry_interval), if retry => {}
            }
            let Some((token, played)) = current_player(&account, player).await else {
                return;
            };
            retry = self.settle_reputation(&played, token).await.is_err();
        }
    }

    pub(super) async fn settle_reputation(&self, played: &Played, token: SessionToken) -> Result<(), StorageError> {
        let Some(ledger) = played
            .death
            .as_ref()
            .and_then(|death| death.handle.reputation_ledger.as_ref())
        else {
            return Ok(());
        };
        let _writer = ledger.writing.lock().await;
        while let Some((before, next)) = ledger.next() {
            let after = StoredReputation {
                rank: next.rank.stored_name().into(),
                murders: next.murders,
                progress: i32::try_from(next.progress)
                    .map_err(|_| StorageError::Failed("reputation progress exceeds the character column".into()))?,
            };
            let saved = self
                .0
                .database
                .save_reputation(self.0.run, token, played.character.id, (&before, &after));
            if !database_deadline(self.0.limits.database_timeout, "save reputation", saved).await? {
                return Err(StorageError::Unavailable(
                    "reputation checkpoint no longer matches the selected character".into(),
                ));
            }
            let rank_changed = ledger.confirmed().rank != next.rank;
            ledger.confirm(after, next);
            if rank_changed {
                let _ = self.0.world.send(ToWorld::ReputationConfirmed {
                    player: played.player,
                    rank: next.rank,
                });
            }
        }
        Ok(())
    }
}

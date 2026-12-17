use storage::{AfterSave, CharacterPosition, PositionSave, SaveResult, SaveVersion, SessionToken, StorageError};
use tokio::sync::Mutex;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use super::{Played, Presence, database_deadline};
use crate::profile::direction_byte;

// Shared across reconnects and copy-on-write updates of the walk and settings caches.
pub(super) struct Progress {
    checkpoint: Mutex<Checkpoint>,
    pub(super) stopped: CancellationToken,
}

impl Progress {
    pub(super) fn new(version: SaveVersion) -> Self {
        Self {
            checkpoint: Mutex::new(Checkpoint {
                version,
                uncertain: None,
            }),
            stopped: CancellationToken::new(),
        }
    }
}

struct Checkpoint {
    version: SaveVersion,
    uncertain: Option<PositionSave>,
}

impl Presence {
    pub(super) async fn save_position(
        &self,
        played: &Played,
        token: SessionToken,
        after: AfterSave,
    ) -> Result<bool, StorageError> {
        played.progress.stopped.cancel();
        let Some(position) = self.snapshot(played).await else {
            return Ok(false);
        };
        let mut checkpoint = played.progress.checkpoint.lock().await;
        if let Some(attempt) = checkpoint.uncertain {
            let result = self.recover(token, attempt, &mut checkpoint).await?;
            if !matches!(result, SaveResult::Saved(_)) {
                return Ok(false);
            }
        }
        let save = PositionSave {
            character: played.character.id,
            expected: checkpoint.version,
            position,
        };
        let result = self.write_position(token, save, after, &mut checkpoint).await?;
        Ok(matches!(result, SaveResult::Saved(_)))
    }

    async fn snapshot(&self, played: &Played) -> Option<CharacterPosition> {
        let position = self
            .0
            .simulation_lost
            .run_until_cancelled(self.0.world.stop_for_exit(played.player))
            .await
            .flatten()?;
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
        checkpoint.version = version;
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

//! Spends free points and stores the milestone of each one as it happens.

use std::sync::Arc;

use game::{PlayerId, Stat};
use runtime::{CloseReason, Flow};
use storage::{CharacterSave, PositionSave, SaveResult, SessionToken, StatPoints, StorageError};
use tokio::time::timeout;
use tracing::warn;

use super::owners::{Link, Played, Playing};
use super::saves::Checkpoint;
use super::{Presence, PresenceSession, database_deadline};

impl PresenceSession {
    /// The simulation answers the client; this keeps what it says was spent.
    pub(crate) async fn add_stat_point(&self, stat: Stat, index: u16) -> Flow {
        let presence = self.presence.clone();
        let (link, token) = (self.link.clone(), self.token);
        // A dropped connection must not leave a spent point out of the checkpoint.
        let task = self
            .presence
            .0
            .jobs
            .spawn(async move { presence.spend_point(&link, token, (stat, index)).await });
        match task {
            Some(task) => task.await.unwrap_or(Flow::Close(CloseReason::Shutdown)),
            None => Flow::Ignore,
        }
    }
}

impl Presence {
    async fn spend_point(&self, link: &Link, token: SessionToken, (stat, index): (Stat, u16)) -> Flow {
        let limit = self.0.limits.database_timeout;
        let Ok(mut playing) = timeout(limit, link.playing.lock()).await else {
            return Flow::Ignore;
        };
        let Some(Playing::Active(played)) = playing.as_mut() else {
            return Flow::Close(CloseReason::Refused);
        };
        if played.progress.stopped.is_cancelled() || played.progress.stale.is_completed() {
            return Flow::Ignore;
        }
        // Held from before the point is spent, so that no save samples one without the other.
        let progress = played.progress.clone();
        let Ok(mut checkpoint) = timeout(limit, progress.checkpoint.lock()).await else {
            return Flow::Ignore;
        };
        let player: PlayerId = played.player;
        let Some(points) = self.0.world.add_stat_point(player, index, stat).await else {
            return Flow::Reply(Vec::new());
        };
        keep(played, points);
        checkpoint.unsaved_points = Some(points);
        // A failed write stays in the checkpoint, and the next save carries it.
        if let Err(error) = self.save_points(played, token, &mut checkpoint).await {
            warn!(character = ?played.character.id, %error, "cannot save a spent point yet");
        }
        Flow::Reply(Vec::new())
    }

    async fn save_points(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<(), StorageError> {
        if self.settle_position(played, token, checkpoint).await?.is_some() {
            return Ok(());
        }
        let Some(points) = checkpoint.unsaved_points else {
            return Ok(());
        };
        let position = PositionSave {
            character: played.character.id,
            expected: checkpoint.version,
            position: checkpoint.position(),
        };
        let save = CharacterSave {
            stat_points: Some(points),
            ..position.into()
        };
        checkpoint.uncertain = Some(save);
        let write = self.0.database.save_stat_point(self.0.run, token, position, points);
        let result = database_deadline(self.0.limits.database_timeout, "save_stat_point", write).await?;
        checkpoint.uncertain = None;
        match result {
            SaveResult::Saved(version) => checkpoint.confirm(version, save),
            SaveResult::Stale => drop(played.stale_position()),
            SaveResult::NotPlaying => {}
        }
        Ok(())
    }
}

/// What later equipment rules and the next entry read.
fn keep(played: &mut Arc<Played>, points: StatPoints) {
    let character = Arc::make_mut(&mut Arc::make_mut(played).character);
    character.strength = points.strength;
    character.agility = points.agility;
    character.vitality = points.vitality;
    character.energy = points.energy;
    character.unspent_stat_points = points.unspent_stat_points;
}

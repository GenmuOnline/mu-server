use std::sync::Arc;

use game::{Cell, MapNumber, PlayerId};
use storage::{
    AccountId, CharacterPosition, CharacterRole, PaidTravel, PositionSave, Recovery, SaveVersion, SessionToken,
    StoredCharacter, TravelRecovery, TravelResult,
};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::exit::Unshown;
use super::{Checkpoint, Played, PresenceSession, database_deadline};
use crate::presence::{Link, Playing, Presence, WorldPresence};
use crate::profile::direction_byte;
use crate::world_thread::{OnlineTarget, RelocationOutcome};

pub(crate) struct TravelDestination {
    pub(crate) target: OnlineTarget,
    pub(crate) map: MapNumber,
    pub(crate) cell: Cell,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum TravelError {
    #[error("Not enough Zen to travel")]
    Funds,
    #[error("The character can no longer travel")]
    NotPlaying,
    #[error("The character is unavailable for travel.")]
    TargetUnavailable,
    #[error("The trip could not be confirmed")]
    Unavailable,
    #[error("The player.move permission is required.")]
    Forbidden,
    #[error("The character's reputation prevents travel")]
    ReputationDenied,
}

struct TravelSession {
    presence: Presence,
    token: SessionToken,
    link: Arc<Link>,
}

impl PresenceSession {
    pub(crate) async fn move_character(&self, player: PlayerId) -> Option<(Arc<StoredCharacter>, u64)> {
        let playing = self.link.playing.lock().await;
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        if played.player != player || played.progress.stopped.is_cancelled() {
            return None;
        }
        let inventory = played.inventory.state.lock().ok()?;
        if inventory.economic_operation_is_pending() || inventory.pending.is_some() {
            return None;
        }
        let zen = inventory.zen;
        Some((Arc::new(played.character_now()), zen))
    }

    pub(crate) async fn pay_for_travel(
        &self,
        player: PlayerId,
        destination: TravelDestination,
        cost: u32,
    ) -> Result<(), TravelError> {
        if cost != 0 && !self.presence.economy_open() {
            return Err(TravelError::Unavailable);
        }
        let session = TravelSession {
            presence: self.presence.clone(),
            token: self.token,
            link: self.link.clone(),
        };
        let task = self
            .presence
            .0
            .jobs
            .spawn(async move { session.apply_travel(player, destination, cost).await })
            .ok_or(TravelError::Unavailable)?;
        task.await.map_err(|_| TravelError::Unavailable)?
    }

    pub(crate) async fn move_staff(
        &self,
        mut destination: TravelDestination,
        permits: impl FnOnce(Option<CharacterRole>) -> bool + Send + 'static,
        complete: impl FnOnce(&Result<(), TravelError>) + Send + 'static,
    ) -> Result<(), TravelError> {
        let presence = self.presence.clone();
        let account = self.account_id();
        let token = self.token;
        let cancelled = self.link.gone.child_token();
        let _request = cancelled.clone().drop_guard();
        destination.target.cancel_with(cancelled.clone());
        let task = self
            .presence
            .0
            .jobs
            .spawn(async move {
                let result = presence
                    .0
                    .apply_staff_travel((account, token), destination, cancelled, permits)
                    .await;
                complete(&result);
                result
            })
            .ok_or(TravelError::Unavailable)?;
        task.await.map_err(|_| TravelError::Unavailable)?
    }
}

impl TravelSession {
    async fn apply_travel(
        &self,
        player: PlayerId,
        destination: TravelDestination,
        cost: u32,
    ) -> Result<(), TravelError> {
        let limit = self.presence.0.limits.database_timeout;
        let mut playing = timeout(limit, self.link.playing.lock())
            .await
            .map_err(|_| TravelError::Unavailable)?;
        let Some(Playing::Active(played)) = playing.as_mut() else {
            return Err(TravelError::NotPlaying);
        };
        if played.player != player
            || self.link.gone.is_cancelled()
            || played.progress.stopped.is_cancelled()
            || played.inventory.trade.is_reserved()
            || played.is_dead()
        {
            return Err(TravelError::NotPlaying);
        }
        let Some(_wear) = self.presence.flush_wear(played, self.token).await else {
            return Err(TravelError::Unavailable);
        };
        let progress = played.progress.clone();
        let mut checkpoint = timeout(limit, progress.checkpoint.lock())
            .await
            .map_err(|_| TravelError::Unavailable)?;
        self.settle_position(played, &mut checkpoint).await?;
        if self.link.gone.is_cancelled() || played.progress.stopped.is_cancelled() {
            return Err(TravelError::NotPlaying);
        }
        // The balance read for the payment stays the stored one until the new one is installed.
        let hold = played.inventory.try_hold().ok_or(TravelError::Unavailable)?;
        let unshown = self.commit_travel(played, &mut checkpoint, destination, cost).await?;
        let Some(unshown) = unshown else {
            return Ok(());
        };
        self.presence.hand_to_exit(played, &mut checkpoint, unshown).await;
        // Released once the stay is stopped, so a charge waiting for this inventory leaves it to the exit.
        drop(hold);
        self.link.outbox.close();
        Err(TravelError::NotPlaying)
    }

    async fn settle_position(&self, played: &Played, checkpoint: &mut Checkpoint) -> Result<(), TravelError> {
        if played.progress.stale.is_completed() {
            return Err(TravelError::NotPlaying);
        }
        self.presence
            .reconcile_death_checkpoint(checkpoint)
            .await
            .map_err(|problem| {
                tracing::warn!(%problem, "cannot resolve a death receipt before travel");
                TravelError::Unavailable
            })?;
        let Some(attempt) = checkpoint.uncertain else {
            return Ok(());
        };
        match self.presence.read_position(self.token, attempt).await {
            Ok(Recovery::NotCommitted) => checkpoint.uncertain = None,
            Ok(Recovery::Committed(version)) => checkpoint.confirm(version, attempt),
            Ok(Recovery::Stale | Recovery::NotPlaying) => {
                self.invalidate_travel(played);
                return Err(TravelError::NotPlaying);
            }
            Err(problem) => {
                tracing::warn!(%problem, "cannot resolve a previous position write before travel");
                return Err(TravelError::Unavailable);
            }
        }
        Ok(())
    }

    async fn commit_travel(
        &self,
        played: &mut Arc<Played>,
        checkpoint: &mut Checkpoint,
        destination: TravelDestination,
        cost: u32,
    ) -> Result<Option<Unshown>, TravelError> {
        let previous_zen = {
            let inventory = played.inventory.state.lock().map_err(|_| TravelError::Unavailable)?;
            // An unsettled operation may already have changed the stored balance, which even a free trip compares.
            if inventory.pending.is_some() || (cost != 0 && inventory.economic_operation_is_pending()) {
                return Err(TravelError::Unavailable);
            }
            inventory.zen
        };
        let remaining = previous_zen.checked_sub(u64::from(cost)).ok_or(TravelError::Funds)?;
        let displayed_zen = u32::try_from(remaining).unwrap_or(u32::MAX);
        let position = CharacterPosition {
            map_number: destination.map.0,
            x: destination.cell.x,
            y: destination.cell.y,
            facing_direction: direction_byte(destination.target.facing),
        };
        let travel = PaidTravel {
            save: PositionSave {
                character: played.character.id,
                expected: checkpoint.version,
                position,
            },
            previous_zen,
            cost,
        };
        let Some(version) = self.commit_payment(played, travel, remaining).await? else {
            return Ok(Some(Unshown::Unknown(travel)));
        };
        checkpoint.moved(version, position);
        let played = Arc::make_mut(played);
        {
            let Ok(mut inventory) = played.inventory.state.lock() else {
                self.invalidate_travel(played);
                return Err(TravelError::Unavailable);
            };
            inventory.zen = remaining;
        }
        let character = Arc::make_mut(&mut played.character);
        character.zen = remaining;
        let shown = (cost != 0).then_some(displayed_zen);
        let published = self.presence.0.publish_travel(destination, shown).await == RelocationOutcome::Moved;
        Ok((!published).then_some(Unshown::Paid(position)))
    }

    async fn commit_payment(
        &self,
        played: &Played,
        travel: PaidTravel,
        expected_zen: u64,
    ) -> Result<Option<SaveVersion>, TravelError> {
        let inner = &self.presence.0;
        let ranks = &inner.travel_denied_ranks;
        let ledger = played.reputation_ledger().filter(|_| !ranks.is_empty());
        let _writer = match ledger {
            Some(ledger) => {
                let writer = timeout(inner.limits.database_timeout, ledger.writing.lock())
                    .await
                    .map_err(|_| TravelError::Unavailable)?;
                if writer.uncertain.is_some() {
                    return Err(TravelError::Unavailable);
                }
                Some(writer)
            }
            None => None,
        };
        let may_debit = || self.presence.economy_open();
        let may_travel = |stored: &str| {
            ranks.is_empty()
                || !ranks.contains(&ledger.map_or_else(
                    || crate::death::reputation_of(stored),
                    |ledger| ledger.effective_rank(stored),
                ))
        };
        let result = database_deadline(
            inner.limits.database_timeout,
            "pay for travel",
            inner
                .database
                .pay_for_travel_if(inner.run, self.token, travel, (may_debit, may_travel)),
        )
        .await;
        self.resolve_payment(played, travel, expected_zen, result).await
    }

    async fn resolve_payment(
        &self,
        played: &Played,
        travel: PaidTravel,
        expected_zen: u64,
        result: Result<TravelResult, storage::StorageError>,
    ) -> Result<Option<SaveVersion>, TravelError> {
        match result {
            Ok(TravelResult::Paid { version, zen }) if zen == expected_zen => Ok(Some(version)),
            Ok(TravelResult::InsufficientFunds) => Err(TravelError::Funds),
            Ok(TravelResult::ReputationDenied) => Err(TravelError::ReputationDenied),
            Ok(TravelResult::AdmissionClosed) => Err(TravelError::Unavailable),
            Ok(TravelResult::Paid { .. } | TravelResult::Stale | TravelResult::NotPlaying) => {
                self.invalidate_travel(played);
                Err(TravelError::NotPlaying)
            }
            Err(problem) => {
                tracing::warn!(%problem, "cannot confirm the travel payment");
                self.recover_payment(played, travel, expected_zen).await
            }
        }
    }

    /// `None` while what happened to the payment cannot be asked.
    async fn recover_payment(
        &self,
        played: &Played,
        travel: PaidTravel,
        expected_zen: u64,
    ) -> Result<Option<SaveVersion>, TravelError> {
        let inner = &self.presence.0;
        match database_deadline(
            inner.limits.database_timeout,
            "recover travel payment",
            inner.database.recover_paid_travel(inner.run, self.token, travel),
        )
        .await
        {
            Ok(TravelRecovery::Committed { version, zen }) if zen == expected_zen => Ok(Some(version)),
            Ok(TravelRecovery::NotCommitted) => Err(TravelError::Unavailable),
            Err(problem) => {
                tracing::warn!(%problem, "cannot recover the travel payment; the exit asks again");
                Ok(None)
            }
            Ok(_) => {
                self.invalidate_travel(played);
                Err(TravelError::NotPlaying)
            }
        }
    }

    fn invalidate_travel(&self, played: &Played) {
        played.stale_position();
        played.progress.stopped.cancel();
        self.link.outbox.close();
    }
}

impl WorldPresence {
    async fn apply_staff_travel(
        &self,
        (account, token): (AccountId, SessionToken),
        destination: TravelDestination,
        cancelled: CancellationToken,
        permits: impl FnOnce(Option<CharacterRole>) -> bool,
    ) -> Result<(), TravelError> {
        let lookup = database_deadline(
            self.limits.database_timeout,
            "lock movement permissions",
            self.database
                .lock_active_session_role(account, self.world_id, self.run, token),
        );
        let locked_role = cancelled
            .run_until_cancelled(lookup)
            .await
            .ok_or(TravelError::NotPlaying)?
            .map_err(|problem| {
                tracing::warn!(%problem, "cannot lock movement permissions");
                TravelError::Unavailable
            })?
            .ok_or(TravelError::NotPlaying)?;
        if !permits(locked_role.role()) {
            return Err(TravelError::Forbidden);
        }
        let moved = self.publish_travel(destination, None).await;
        drop(locked_role);
        match moved {
            RelocationOutcome::Moved => Ok(()),
            RelocationOutcome::TargetUnavailable => Err(TravelError::TargetUnavailable),
            RelocationOutcome::Unavailable => Err(TravelError::NotPlaying),
        }
    }

    async fn publish_travel(&self, mut destination: TravelDestination, zen: Option<u32>) -> RelocationOutcome {
        let deadline = tokio::time::Instant::now() + self.limits.database_timeout;
        destination.target.finish_before(deadline.into_std());
        let relocation = self
            .world
            .relocate_with_status(destination.target, destination.map, destination.cell, zen);
        match tokio::time::timeout_at(deadline, self.simulation_lost.run_until_cancelled(relocation)).await {
            Ok(Some(Ok(outcome))) => outcome,
            _ => RelocationOutcome::Unavailable,
        }
    }
}

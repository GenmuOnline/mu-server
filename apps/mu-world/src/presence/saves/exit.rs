//! What a final save settles before it may write the character and release it.

use std::time::Duration;

use storage::{CharacterPosition, PaidTravel, SessionToken, StorageError, TravelRecovery};
use tokio::time::{Instant, timeout};
use tracing::warn;

use super::{Checkpoint, Sample};
use crate::presence::death::{Settlement, Untrusted};
use crate::presence::reputation::ReputationExit;
use crate::presence::{Played, Presence, database_deadline};

/// What every retry of one exit shares.
#[derive(Default)]
pub(super) struct ExitState {
    /// The first final state; until a write closes the stay, only its experience still grows.
    frozen: Option<Sample>,
    /// A trip payment whose outcome is unknown.
    trip: Option<PaidTravel>,
    /// Whether the character had fallen when the trip was handed to the exit.
    fallen: bool,
    debt: Debt,
}

/// How long the exit has been waiting for a death charge.
#[derive(Default, Clone, Copy)]
enum Debt {
    #[default]
    None,
    Since(Instant),
    /// Nothing of this stay will be written any more.
    GivenUp,
}

impl Sample {
    /// Adopts the experience granted since this state was taken, with the level and points it brought.
    fn gain(&mut self, later: Sample) {
        let (Some(kept), Some(condition)) = (self.condition.as_mut(), later.condition) else {
            return;
        };
        if condition.experience >= kept.experience {
            kept.experience = condition.experience;
            self.growth = later.growth;
        }
    }
}

/// A trip that could not be shown to the traveler.
pub(super) enum Unshown {
    Paid(CharacterPosition),
    Unknown(PaidTravel),
}

impl ExitState {
    pub(super) fn freeze(&mut self, taken: Option<Sample>) -> Option<Sample> {
        match (&mut self.frozen, taken) {
            (Some(frozen), Some(later)) => frozen.gain(later),
            (None, taken) => self.frozen = taken,
            (Some(_), None) => {}
        }
        self.frozen
    }

    /// A character never leaves fallen: it is saved where it stands up, not at the destination.
    fn arrive(&mut self, destination: CharacterPosition) {
        if let (false, Some(sample)) = (self.fallen, self.frozen.as_mut()) {
            sample.position = destination;
        }
    }

    /// Starts the clock the first time it is asked.
    fn overdue(&mut self, patience: Duration) -> bool {
        let since = match self.debt {
            Debt::Since(since) => since,
            Debt::None | Debt::GivenUp => Instant::now(),
        };
        self.debt = Debt::Since(since);
        since.elapsed() >= patience
    }
}

impl Presence {
    /// Stops a traveler and leaves its payment, its deaths and its last write to the exit.
    pub(super) async fn hand_to_exit(&self, played: &Played, checkpoint: &mut Checkpoint, unshown: Unshown) {
        let fallen = played.is_dead();
        played.progress.stopped.cancel();
        let Some(sample) = self.snapshot(played, false).await else {
            played.stale_position();
            return;
        };
        checkpoint.exit.freeze(Some(sample));
        checkpoint.exit.fallen = fallen;
        match unshown {
            Unshown::Paid(destination) => checkpoint.exit.arrive(destination),
            Unshown::Unknown(travel) => checkpoint.exit.trip = Some(travel),
        }
    }

    /// The state to write, or `None` when this token may write nothing of this stay.
    pub(super) async fn settle_exit(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Option<Sample>, StorageError> {
        if matches!(checkpoint.exit.debt, Debt::GivenUp) {
            return Ok(None);
        }
        if !self.settle_before_exit_deaths(played, token, checkpoint).await? {
            return Ok(None);
        }
        if !played.progress.stale.is_completed()
            && !played.progress.inventory_expired.is_completed()
            && let Err(wear) = self.save_exit_wear(played, token, checkpoint).await
        {
            return self
                .wait_for_blocked_wear(played, token, &mut checkpoint.exit, wear)
                .await;
        }
        // The death may change fields used to recover the last checkpoint.
        if played.owes_zen() && self.settle_position(played, token, checkpoint).await?.is_some() {
            return Ok(None);
        }
        let writes = match self.settle_deaths(played, token, checkpoint).await {
            Settlement::Done => true,
            Settlement::Unpaid => false,
            Settlement::Owing => self.stop_waiting(played, token, checkpoint).await?,
        };
        if !writes {
            checkpoint.exit.debt = Debt::GivenUp;
            return Ok(None);
        }
        Ok(checkpoint.exit.frozen)
    }

    async fn settle_before_exit_deaths(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<bool, StorageError> {
        // The balance a death is charged over is unknown until the payment is.
        match self.settle_reputation(played, token).await? {
            ReputationExit::Ready => {}
            ReputationExit::Stale => {
                self.forfeit_deaths(played, token, Untrusted::StaleSession).await;
                return Ok(false);
            }
            ReputationExit::NotSelected => return Ok(false),
        }
        if !self.settle_trip(played, token, checkpoint).await? {
            return Ok(false);
        }
        self.wait_for_trade_exit(played).await;
        Ok(true)
    }

    /// Keeps the write in order while the inventory is in doubt, but starts the death's wait.
    async fn wait_for_blocked_wear(
        &self,
        played: &Played,
        token: SessionToken,
        exit: &mut ExitState,
        wear: StorageError,
    ) -> Result<Option<Sample>, StorageError> {
        if !played.owes_zen() || !exit.overdue(self.0.limits.receipt_resend) {
            return Err(wear);
        }
        if !self.holds_session(played, token).await? {
            return Ok(None);
        }
        if self.try_forfeit_deaths(played, token, Untrusted::GaveUp).await != Some(true) {
            return Err(wear);
        }
        exit.debt = Debt::GivenUp;
        Ok(None)
    }

    async fn save_exit_wear(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<(), StorageError> {
        let poisoned = |_| StorageError::Failed("save exit wear: inventory lock poisoned".into());
        if !played.inventory.state.lock().map_err(poisoned)?.wear.has_banked() {
            self.flush_wear_locked(played, token, checkpoint).await?;
            return Ok(());
        }
        let busy = || StorageError::Unavailable("save exit wear: inventory write in progress".into());
        // Writers can need the checkpoint, so a busy inventory is retried without this checkpoint lock.
        let _hold = played.inventory.try_hold().ok_or_else(busy)?;
        if self.settle_position(played, token, checkpoint).await?.is_some()
            || self.settle_gear(played, token, checkpoint).await?.refusal().is_some()
        {
            return Ok(());
        }
        self.reconcile_inventory(played).await.ok_or_else(busy)?;
        {
            let mut state = played.inventory.state.lock().map_err(poisoned)?;
            if state.wear_is_frozen() {
                return Err(busy());
            }
            state.settle_banked_wear();
        }
        self.flush_wear_locked(played, token, checkpoint).await?;
        Ok(())
    }

    async fn wait_for_trade_exit(&self, played: &Played) {
        let trade = &played.inventory.trade;
        let wait = self.0.limits.database_timeout;
        while trade.is_reserved() && !played.progress.stale.is_completed() {
            let release = timeout(wait, trade.wait_for_release());
            let Some(Err(_)) = self.0.jobs.shutdown.run_until_cancelled(release).await else {
                return;
            };
            if trade.is_reserved() && !played.progress.stale.is_completed() {
                warn!(character = %played.character.name, "still waiting for trade settlement before saving the exit");
            }
        }
    }

    /// `false` leaves the trip, and the deaths behind it, to the token that replaced this one.
    async fn settle_trip(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<bool, StorageError> {
        let Some(travel) = checkpoint.exit.trip else {
            return Ok(true);
        };
        let query = self.0.database.recover_paid_travel(self.0.run, token, travel);
        let recovery = database_deadline(self.0.limits.database_timeout, "recover travel payment", query).await?;
        match recovery {
            TravelRecovery::Committed { version, zen } => {
                checkpoint.moved(version, travel.save.position);
                if let Ok(mut inventory) = played.inventory.state.lock() {
                    inventory.zen = zen;
                }
                checkpoint.exit.arrive(travel.save.position);
            }
            TravelRecovery::NotCommitted => {}
            TravelRecovery::NotPlaying if !self.holds_session(played, token).await? => return Ok(false),
            TravelRecovery::Stale | TravelRecovery::NotPlaying => {
                played.stale_position();
            }
        }
        checkpoint.exit.trip = None;
        Ok(true)
    }

    pub(super) async fn holds_session(&self, played: &Played, token: SessionToken) -> Result<bool, StorageError> {
        let query = self.0.database.owns_session(played.account, self.0.run, token);
        database_deadline(self.0.limits.database_timeout, "owns_session", query).await
    }

    /// `true` to go on with the write; an error asks the exit to retry later.
    async fn stop_waiting(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<bool, StorageError> {
        if !self.holds_session(played, token).await? {
            // The write will be refused; the debt stays for whichever token now plays this stay.
            return Ok(true);
        }
        if !checkpoint.exit.overdue(self.0.limits.receipt_resend) {
            return Err(StorageError::Unavailable("a death charge is not confirmed".into()));
        }
        // Writing now would keep the lost experience while the Zen is still owed.
        Ok(!self.forfeit_deaths(played, token, Untrusted::GaveUp).await)
    }
}

#[cfg(all(test, feature = "obfuscation"))]
impl Presence {
    /// Stops the traveler on a payment that never reached the database and could not be asked about.
    pub(in crate::presence) async fn doubt_a_trip_for_test(&self, played: &Played, previous_zen: u64) {
        let mut checkpoint = played.progress.checkpoint.lock().await;
        let save = storage::PositionSave {
            character: played.character.id,
            expected: checkpoint.version,
            position: checkpoint.position,
        };
        let travel = PaidTravel {
            save,
            previous_zen,
            cost: 1_000,
        };
        self.hand_to_exit(played, &mut checkpoint, Unshown::Unknown(travel))
            .await;
    }
}

#[cfg(all(test, feature = "obfuscation"))]
impl Presence {
    /// Runs one final settlement, optionally after the configured wait for an existing debt.
    pub(crate) async fn settle_wear_exit_for_test(&self, expire_wait: bool) -> Result<bool, StorageError> {
        let accounts = self.0.accounts.live();
        let missing = || StorageError::Failed("exit wear test needs an active owner".into());
        let account = accounts.first().ok_or_else(missing)?;
        let token = account.owner.lock().await.as_ref().ok_or_else(missing)?.token;
        let played = self.active_played_for_test().await;
        let mut checkpoint = played.progress.checkpoint.lock().await;
        if expire_wait && let Debt::Since(since) = &mut checkpoint.exit.debt {
            *since -= self.0.limits.receipt_resend;
        }
        self.settle_exit(&played, token, &mut checkpoint).await?;
        Ok(matches!(checkpoint.exit.debt, Debt::GivenUp))
    }

    pub(crate) async fn wait_for_trade_exit_for_test(&self, name: &str) {
        for account in self.0.accounts.live() {
            let owner = account.owner.lock().await;
            let Some(crate::presence::OwnerState::Online(link)) = owner.as_ref().map(|owner| &owner.state) else {
                continue;
            };
            let playing = link.playing.lock().await;
            let Some(crate::presence::Playing::Active(played)) = playing.as_ref() else {
                continue;
            };
            if played.character.name == name {
                let played = played.clone();
                drop(playing);
                drop(owner);
                self.wait_for_trade_exit(&played).await;
                return;
            }
        }
        panic!("expected an active character to wait for its trade");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use storage::CharacterCondition;

    fn at(map_number: u8) -> CharacterPosition {
        CharacterPosition {
            map_number,
            x: 1,
            y: 1,
            facing_direction: 0,
        }
    }

    fn sample(map_number: u8) -> Option<Sample> {
        Some(Sample {
            fallen: false,
            position: at(map_number),
            condition: None,
            growth: None,
        })
    }

    fn map(state: &ExitState) -> Option<u8> {
        state.frozen.map(|sample| sample.position.map_number)
    }

    #[test]
    fn every_retry_of_an_exit_writes_the_first_final_state() {
        let mut state = ExitState::default();
        state.freeze(sample(1));
        state.freeze(sample(2));
        state.freeze(None);
        assert_eq!(map(&state), Some(1));
    }

    fn grown(experience: u64, health: f32) -> Option<Sample> {
        Some(Sample {
            fallen: false,
            position: at(0),
            condition: Some(CharacterCondition {
                experience: Some(experience),
                health,
                mana: 1.0,
            }),
            growth: None,
        })
    }

    #[test]
    fn a_retry_of_an_exit_keeps_the_experience_granted_meanwhile() {
        let mut state = ExitState::default();
        state.freeze(grown(100, 50.0));
        state.freeze(grown(124, 60.0));
        state.freeze(grown(90, 70.0));
        let condition = state.frozen.and_then(|sample| sample.condition).expect("frozen");
        assert_eq!((condition.experience, condition.health), (Some(124), 50.0));
    }

    #[test]
    fn a_paid_trip_moves_only_a_traveler_that_is_standing() {
        let mut state = ExitState::default();
        state.freeze(sample(0));
        state.fallen = true;
        state.arrive(at(3));
        assert_eq!(map(&state), Some(0));
        state.fallen = false;
        state.arrive(at(3));
        assert_eq!(map(&state), Some(3));
    }

    #[test]
    fn the_wait_for_a_charge_is_counted_from_the_first_failure() {
        let mut state = ExitState::default();
        assert!(!state.overdue(Duration::from_secs(3600)));
        assert!(state.overdue(Duration::ZERO));
    }
}

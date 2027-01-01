use super::{CharacterPosition, PositionSave, lock_selection};
use crate::error::classify;
use crate::{AccountId, CharacterId, Database, RunId, SaveVersion, SessionToken, StorageError};
use sqlx::PgConnection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaidTravel {
    pub save: PositionSave,
    /// The Zen balance observed before the attempt.
    pub previous_zen: u64,
    pub cost: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TravelResult {
    Paid { version: SaveVersion, zen: u64 },
    InsufficientFunds,
    AdmissionClosed,
    ReputationDenied,
    Stale,
    NotPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TravelRecovery {
    /// The expected save version and balance are both current, so the caller can retry.
    NotCommitted,
    /// The next save version has the expected destination and debited balance.
    Committed {
        version: SaveVersion,
        zen: u64,
    },
    Stale,
    NotPlaying,
}

struct TravelState {
    reputation: String,
    save_version: i64,
    zen: i64,
    map_number: i16,
    position_x: i16,
    position_y: i16,
    facing_direction: i16,
}

impl Database {
    /// Stores the destination and debits Zen in one transaction while the character is selected and debits are open.
    pub async fn pay_for_travel(
        &self,
        run: RunId,
        token: SessionToken,
        travel: PaidTravel,
        may_debit: impl FnOnce() -> bool,
    ) -> Result<TravelResult, StorageError> {
        self.pay_for_travel_if(run, token, travel, (may_debit, |_| true)).await
    }

    /// Checks the current stored rank while the selected row is locked for payment.
    pub async fn pay_for_travel_if(
        &self,
        run: RunId,
        token: SessionToken,
        travel: PaidTravel,
        (may_debit, may_travel): (impl FnOnce() -> bool, impl FnOnce(&str) -> bool),
    ) -> Result<TravelResult, StorageError> {
        let operation = "pay_for_travel";
        let mut transaction = self.lock_transaction(operation).await?;
        let save = travel.save;
        let Some(owner) = lock_selection(&mut transaction, run, token, save.character, operation).await? else {
            return Ok(TravelResult::NotPlaying);
        };
        let Some(stored) = lock_travel_state(&mut transaction, owner, save.character, operation).await? else {
            return Ok(TravelResult::NotPlaying);
        };
        if !stored.matches_before(travel) {
            return Ok(TravelResult::Stale);
        }
        if !may_travel(&stored.reputation) {
            return Ok(TravelResult::ReputationDenied);
        }
        let Some(zen) = travel.previous_zen.checked_sub(u64::from(travel.cost)) else {
            return Ok(TravelResult::InsufficientFunds);
        };
        if travel.cost != 0 && !may_debit() {
            return Ok(TravelResult::AdmissionClosed);
        }
        let Some(version) = write_travel(&mut transaction, owner, travel, stored.zen).await? else {
            return Ok(TravelResult::Stale);
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify(operation, &error))?;
        Ok(TravelResult::Paid { version, zen })
    }

    /// Checks an uncertain commit while the session still owns the selected character.
    pub async fn recover_paid_travel(
        &self,
        run: RunId,
        token: SessionToken,
        travel: PaidTravel,
    ) -> Result<TravelRecovery, StorageError> {
        let operation = "recover_paid_travel";
        let mut transaction = self.lock_transaction(operation).await?;
        let character = travel.save.character;
        let Some(owner) = lock_selection(&mut transaction, run, token, character, operation).await? else {
            return Ok(TravelRecovery::NotPlaying);
        };
        let Some(stored) = lock_travel_state(&mut transaction, owner, character, operation).await? else {
            return Ok(TravelRecovery::NotPlaying);
        };
        transaction
            .commit()
            .await
            .map_err(|error| classify(operation, &error))?;
        Ok(stored.recover(travel))
    }
}

impl TravelState {
    fn matches_before(&self, travel: PaidTravel) -> bool {
        SaveVersion(self.save_version) == travel.save.expected && u64::try_from(self.zen) == Ok(travel.previous_zen)
    }

    fn matches_destination(&self, position: CharacterPosition) -> bool {
        self.map_number == i16::from(position.map_number)
            && self.position_x == i16::from(position.x)
            && self.position_y == i16::from(position.y)
            && self.facing_direction == i16::from(position.facing_direction)
    }

    fn recover(&self, travel: PaidTravel) -> TravelRecovery {
        if self.matches_before(travel) {
            return TravelRecovery::NotCommitted;
        }
        let Some(zen) = travel.previous_zen.checked_sub(u64::from(travel.cost)) else {
            return TravelRecovery::Stale;
        };
        let version = SaveVersion(self.save_version);
        if version.immediately_follows(travel.save.expected)
            && u64::try_from(self.zen) == Ok(zen)
            && self.matches_destination(travel.save.position)
        {
            TravelRecovery::Committed { version, zen }
        } else {
            TravelRecovery::Stale
        }
    }
}

async fn lock_travel_state(
    connection: &mut PgConnection,
    owner: AccountId,
    character: CharacterId,
    operation: &str,
) -> Result<Option<TravelState>, StorageError> {
    sqlx::query_as!(
        TravelState,
        "SELECT save_version, zen, map_number, position_x, position_y, facing_direction, reputation
         FROM characters
         WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL
         FOR UPDATE",
        character.0,
        owner.0,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify(operation, &error))
}

async fn write_travel(
    connection: &mut PgConnection,
    owner: AccountId,
    travel: PaidTravel,
    previous_zen: i64,
) -> Result<Option<SaveVersion>, StorageError> {
    let position = travel.save.position;
    let cell = [i16::from(position.x), i16::from(position.y)];
    sqlx::query_scalar!(
        "UPDATE characters
         SET map_number = $4, position_x = ($5::smallint[])[1], position_y = ($5::smallint[])[2], facing_direction = $6,
             zen = zen - $8, save_version = save_version + 1
         WHERE id = $1 AND account_id = $2 AND save_version = $3 AND deleted_at IS NULL
           AND zen = $7 AND zen >= $8
         RETURNING save_version",
        travel.save.character.0,
        owner.0,
        travel.save.expected.0,
        i16::from(position.map_number),
        &cell,
        i16::from(position.facing_direction),
        previous_zen,
        i64::from(travel.cost),
    )
    .fetch_optional(connection)
    .await
    .map(|version| version.map(SaveVersion))
    .map_err(|error| classify("pay_for_travel", &error))
}

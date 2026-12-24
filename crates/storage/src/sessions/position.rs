mod travel;

pub use travel::{PaidTravel, TravelRecovery, TravelResult};

use sqlx::PgConnection;

use crate::error::classify;
use crate::{AccountId, CharacterId, Database, RunId, SaveVersion, SessionToken, StorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterPosition {
    pub map_number: u8,
    pub x: u8,
    pub y: u8,
    pub facing_direction: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionSave {
    pub character: CharacterId,
    pub expected: SaveVersion,
    pub position: CharacterPosition,
}

/// The values of a playing character that are stored with its position.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterCondition {
    /// Absent keeps the stored experience.
    pub experience: Option<u64>,
    pub health: f32,
    pub mana: f32,
    /// Absent keeps the stored level and free points.
    pub level_up: Option<LevelReached>,
}

/// The level a character reached while playing, stored with the experience that earned it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelReached {
    pub level: u16,
    pub unspent_stat_points: u16,
}

/// One revision of a character: where it is and, when known, how it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterSave {
    pub position: PositionSave,
    /// Absent writes only the position.
    pub condition: Option<CharacterCondition>,
}

impl From<PositionSave> for CharacterSave {
    fn from(position: PositionSave) -> Self {
        Self {
            position,
            condition: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AfterSave {
    KeepPlaying,
    ReturnToSelection,
    CloseSession,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveResult {
    Saved(SaveVersion),
    /// The stored revision conflicts with this request.
    Stale,
    /// The world, the session or the selected character changed.
    NotPlaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// The expected revision is still current, so the caller can retry.
    NotCommitted,
    /// The next revision contains everything attempted.
    Committed(SaveVersion),
    /// The revision or the stored values conflict with this attempt.
    Stale,
    /// Losing the selection alone cannot confirm a requested exit.
    NotPlaying,
}

impl Database {
    /// Commits the position and the requested session change together.
    pub async fn save_position(
        &self,
        run: RunId,
        token: SessionToken,
        save: PositionSave,
        after: AfterSave,
    ) -> Result<SaveResult, StorageError> {
        self.save_character(run, token, save.into(), after).await
    }

    /// Commits the position, the condition and the requested session change together.
    pub async fn save_character(
        &self,
        run: RunId,
        token: SessionToken,
        save: CharacterSave,
        after: AfterSave,
    ) -> Result<SaveResult, StorageError> {
        let character = save.position.character;
        let mut transaction = self.lock_transaction("save_position").await?;
        let Some(owner) = lock_selection(&mut transaction, run, token, character, "save_position").await? else {
            return Ok(SaveResult::NotPlaying);
        };
        let Some(version) = write_position(&mut transaction, owner, save).await? else {
            return Ok(SaveResult::Stale);
        };
        finish_session(&mut transaction, token, after).await?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("save_position", &error))?;
        Ok(SaveResult::Saved(version))
    }

    /// Resolves an uncertain save without writing or releasing the session.
    pub async fn recover_position(
        &self,
        run: RunId,
        token: SessionToken,
        attempted: PositionSave,
    ) -> Result<Recovery, StorageError> {
        self.recover_character(run, token, attempted.into()).await
    }

    /// Like `recover_position`, also requiring the attempted condition.
    pub async fn recover_character(
        &self,
        run: RunId,
        token: SessionToken,
        save: CharacterSave,
    ) -> Result<Recovery, StorageError> {
        let attempted = save.position;
        let mut transaction = self.lock_transaction("recover_position").await?;
        let Some(owner) = lock_selection(&mut transaction, run, token, attempted.character, "recover_position").await?
        else {
            return Ok(Recovery::NotPlaying);
        };
        // A separate statement sees the commit that released the selection lock.
        let stored = sqlx::query!(
            "SELECT save_version, map_number, position_x, position_y, facing_direction,
                    level, unspent_stat_points, experience, current_health, current_mana
             FROM characters
             WHERE id = $1 AND account_id = $2 AND deleted_at IS NULL",
            attempted.character.0,
            owner.0,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("recover_position", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("recover_position", &error))?;
        let Some(stored) = stored else {
            return Ok(Recovery::NotPlaying);
        };
        let actual = SaveVersion(stored.save_version);
        if actual == attempted.expected {
            return Ok(Recovery::NotCommitted);
        }
        let position = attempted.position;
        let matches = stored.map_number == i16::from(position.map_number)
            && stored.position_x == i16::from(position.x)
            && stored.position_y == i16::from(position.y)
            && stored.facing_direction == i16::from(position.facing_direction)
            && save.condition.is_none_or(|condition| {
                condition.is_stored(stored.experience, stored.current_health, stored.current_mana)
                    && condition.is_level_stored(stored.level, stored.unspent_stat_points)
            });
        if actual.immediately_follows(attempted.expected) && matches {
            Ok(Recovery::Committed(actual))
        } else {
            Ok(Recovery::Stale)
        }
    }
}

impl CharacterCondition {
    fn is_level_stored(self, level: i32, points: i32) -> bool {
        self.level_up
            .is_none_or(|reached| i32::from(reached.level) == level && i32::from(reached.unspent_stat_points) == points)
    }

    fn is_stored(self, experience: i64, health: f32, mana: f32) -> bool {
        let same_experience = self
            .experience
            .is_none_or(|expected| u64::try_from(experience) == Ok(expected));
        // Both sides are the same `real`, so only an identical value is ours.
        same_experience && health.to_bits() == self.health.to_bits() && mana.to_bits() == self.mana.to_bits()
    }
}

pub(crate) async fn lock_selection(
    connection: &mut PgConnection,
    run: RunId,
    token: SessionToken,
    character: CharacterId,
    operation: &str,
) -> Result<Option<AccountId>, StorageError> {
    // Lock the world before the selection, in the same order as a takeover.
    sqlx::query_scalar!(
        "WITH running AS (
             SELECT id FROM worlds
             WHERE id = (SELECT world_id FROM account_sessions WHERE token = $1)
               AND run_id = $2 AND last_seen_at IS NOT NULL
             FOR SHARE
         )
         SELECT account_id FROM account_sessions
         WHERE token = $1 AND character_id = $3 AND world_id = (SELECT id FROM running)
         FOR UPDATE",
        token.0,
        run.0,
        character.0,
    )
    .fetch_optional(connection)
    .await
    .map(|owner| owner.map(AccountId))
    .map_err(|error| classify(operation, &error))
}

/// The columns a condition writes; an absent one keeps what is stored.
#[derive(Default)]
struct ConditionColumns {
    experience: Option<i64>,
    health: Option<f32>,
    mana: Option<f32>,
    /// The level and the free points, or nothing, which SQL reads as two nulls.
    reached: Vec<i32>,
}

fn columns(condition: Option<CharacterCondition>) -> Result<ConditionColumns, StorageError> {
    let Some(condition) = condition else {
        return Ok(ConditionColumns::default());
    };
    let experience = condition
        .experience
        .map(i64::try_from)
        .transpose()
        .map_err(|_| StorageError::Failed("save_position: experience out of range".to_owned()))?;
    let reached = condition.level_up.map_or_else(Vec::new, |level_up| {
        vec![i32::from(level_up.level), i32::from(level_up.unspent_stat_points)]
    });
    Ok(ConditionColumns {
        experience,
        health: Some(condition.health),
        mana: Some(condition.mana),
        reached,
    })
}

async fn write_position(
    connection: &mut PgConnection,
    owner: AccountId,
    save: CharacterSave,
) -> Result<Option<SaveVersion>, StorageError> {
    let CharacterSave {
        position: save,
        condition,
    } = save;
    let position = save.position;
    let ConditionColumns {
        experience,
        health,
        mana,
        reached,
    } = columns(condition)?;
    let location = [position.map_number, position.x, position.y, position.facing_direction].map(i16::from);
    sqlx::query_scalar!(
        "UPDATE characters
         SET map_number = ($4::smallint[])[1], position_x = ($4::smallint[])[2],
             position_y = ($4::smallint[])[3], facing_direction = ($4::smallint[])[4],
             experience = COALESCE($5, experience), current_health = COALESCE($6, current_health),
             current_mana = COALESCE($7, current_mana), level = COALESCE(($8::integer[])[1], level),
             unspent_stat_points = COALESCE(($8::integer[])[2], unspent_stat_points), save_version = save_version + 1
         WHERE id = $1 AND account_id = $2 AND save_version = $3 AND deleted_at IS NULL
         RETURNING save_version",
        save.character.0,
        owner.0,
        save.expected.0,
        &location,
        experience,
        health,
        mana,
        &reached,
    )
    .fetch_optional(connection)
    .await
    .map(|version| version.map(SaveVersion))
    .map_err(|error| classify("save_position", &error))
}

async fn finish_session(
    connection: &mut PgConnection,
    token: SessionToken,
    after: AfterSave,
) -> Result<(), StorageError> {
    let changed = match after {
        AfterSave::KeepPlaying => return Ok(()),
        AfterSave::ReturnToSelection => {
            sqlx::query!(
                "UPDATE account_sessions SET character_id = NULL WHERE token = $1",
                token.0
            )
            .execute(connection)
            .await
        }
        AfterSave::CloseSession => {
            sqlx::query!("DELETE FROM account_sessions WHERE token = $1", token.0)
                .execute(connection)
                .await
        }
    }
    .map_err(|error| classify("save_position", &error))?;
    if changed.rows_affected() != 1 {
        return Err(StorageError::Failed(
            "save_position: the selected session could not be released".to_owned(),
        ));
    }
    Ok(())
}

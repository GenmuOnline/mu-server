mod death;
mod equipment;
mod reputation;
pub(crate) mod skills;

use sqlx::PgConnection;

use crate::accounts::{AccountId, lock_account};
use crate::database::Database;
use crate::error::{StorageError, classify};
use crate::items::NewItem;
use crate::operations::{OperationId, lock_operation};
use crate::sessions::{SessionToken, lock_session_account, lock_session_account_for_run};
use crate::worlds::RunId;

const MAX_CLIENT_SETTINGS_BYTES: usize = 64;

pub use death::{DeathPenalty, DeathSave, DeathVaultLosses, DeathVaults, DeathWrite, ZenLoss};
pub use reputation::{ReputationSave, StoredReputation};
pub use skills::StoredSkill;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterId(pub(crate) i64);

/// The number an operator finds in the character's row.
impl std::fmt::Display for CharacterId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(formatter)
    }
}

/// The revision of the last committed position for this character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SaveVersion(pub(crate) i64);

impl SaveVersion {
    /// The revision a committed `AdvanceVersion` leaves behind.
    pub fn next(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }

    /// Checks whether exactly one save committed since the previous version.
    pub(crate) fn immediately_follows(self, previous: Self) -> bool {
        previous.0.checked_add(1) == Some(self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CharacterSummary {
    pub id: CharacterId,
    pub slot: u8,
    pub name: String,
    pub class: String,
    pub level: u16,
    pub is_blocked: bool,
}

#[derive(Debug)]
pub struct NewCharacter {
    pub name: String,
    pub class: String,
    pub strength: u16,
    pub agility: u16,
    pub vitality: u16,
    pub energy: u16,
    pub command: u16,
    pub current_health: f32,
    pub current_mana: f32,
    pub map_number: u8,
    pub position_x: u8,
    pub position_y: u8,
}

/// Identifies a single request to create a character and grant starting items.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CharacterCreationReceipt(OperationId);

#[derive(Debug)]
pub struct NewCharacterWithItems<'a> {
    pub receipt: CharacterCreationReceipt,
    pub character: &'a NewCharacter,
    pub slots: u8,
    pub items: &'a [NewItem],
    /// Keys of the skills the character is born with, in list order.
    pub skills: &'a [&'a str],
}

#[derive(Debug, Clone)]
pub struct StoredCharacter {
    pub id: CharacterId,
    pub save_version: SaveVersion,
    pub name: String,
    pub class: String,
    pub level: u16,
    pub experience: u64,
    pub unspent_stat_points: u16,
    pub strength: u16,
    pub agility: u16,
    pub vitality: u16,
    pub energy: u16,
    pub command: u16,
    pub current_health: f32,
    pub current_mana: f32,
    pub zen: u64,
    pub map_number: u8,
    pub position_x: u8,
    pub position_y: u8,
    pub facing_direction: u8,
    pub reputation: String,
    pub murder_count: i32,
    pub reputation_progress: i32,
    pub is_blocked: bool,
    pub has_items_locked: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Creation {
    Created(CharacterSummary),
    NameTaken,
    NoFreeSlot,
    SessionGone,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CharacterCreationRecovery {
    Created(CharacterSummary),
    NotCommitted,
    /// A receipt exists and its character summary is unavailable to this account.
    Unknown,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Deletion {
    Deleted,
    NotFound,
    InUse,
    SessionGone,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Restoration {
    Restored(CharacterSummary),
    NotFound,
    NoFreeSlot,
}

impl Database {
    /// Returns whether the settings were saved by the current session for its selected character.
    pub async fn save_client_settings(
        &self,
        token: SessionToken,
        character: CharacterId,
        settings: &[u8],
    ) -> Result<bool, StorageError> {
        if settings.len() > MAX_CLIENT_SETTINGS_BYTES {
            return Err(StorageError::Failed(format!(
                "save_client_settings: {} bytes exceeds the limit of {MAX_CLIENT_SETTINGS_BYTES}",
                settings.len(),
            )));
        }
        // Keep the selection valid until the write commits, even during a takeover or deselection.
        let saved = sqlx::query!(
            "WITH selected AS (
                 SELECT account_id FROM account_sessions
                 WHERE token = $1 AND character_id = $2 FOR UPDATE
             )
             UPDATE characters SET client_settings = $3
             FROM selected
             WHERE characters.id = $2 AND characters.account_id = selected.account_id AND deleted_at IS NULL",
            token.0,
            character.0,
            settings,
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("save_client_settings", &error))?;
        Ok(saved.rows_affected() == 1)
    }

    /// Reads the saved settings of an existing, active character.
    pub async fn client_settings(&self, character: CharacterId) -> Result<Option<Vec<u8>>, StorageError> {
        let settings = sqlx::query_scalar!(
            "SELECT client_settings FROM characters WHERE id = $1 AND deleted_at IS NULL",
            character.0,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("client_settings", &error))?;
        Ok(settings.flatten())
    }

    pub async fn list_characters(&self, account: AccountId) -> Result<Vec<CharacterSummary>, StorageError> {
        sqlx::query_as!(
            SummaryRow,
            r#"SELECT id, slot AS "slot!", name, class, level, is_blocked
               FROM characters
               WHERE account_id = $1 AND deleted_at IS NULL
               ORDER BY slot"#,
            account.0,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("list_characters", &error))?
        .into_iter()
        .map(SummaryRow::read)
        .collect()
    }

    pub async fn create_character(
        &self,
        account: AccountId,
        character: &NewCharacter,
        slots: u8,
    ) -> Result<Creation, StorageError> {
        self.create_character_with_authority((account, CreationAuthority::Account), character, slots, Grants::NONE)
            .await
    }

    /// Creates a character while the token owns the account.
    pub async fn create_character_in_session(
        &self,
        token: SessionToken,
        account: AccountId,
        character: &NewCharacter,
        slots: u8,
    ) -> Result<Creation, StorageError> {
        self.create_character_with_authority(
            (account, CreationAuthority::Session(token)),
            character,
            slots,
            Grants::NONE,
        )
        .await
    }

    /// Allocates a receipt before starting the transaction that creates the character.
    pub async fn new_character_creation_receipt(&self) -> Result<CharacterCreationReceipt, StorageError> {
        self.new_operation_id().await.map(CharacterCreationReceipt)
    }

    /// Resolves a receipt after the creation attempt returns or is cancelled.
    pub async fn recover_character_creation(
        &self,
        receipt: CharacterCreationReceipt,
        account: AccountId,
    ) -> Result<CharacterCreationRecovery, StorageError> {
        let mut transaction = self.lock_transaction("recover_character_creation").await?;
        lock_operation(&mut transaction, receipt.0).await?;
        equipment::recover_creation(&mut transaction, receipt.0, account).await
    }

    /// Creates a character and grants its starting items in the current world run.
    pub async fn create_character_with_items_in_session(
        &self,
        run: RunId,
        token: SessionToken,
        account: AccountId,
        draft: NewCharacterWithItems<'_>,
    ) -> Result<Creation, StorageError> {
        let authority = CreationAuthority::World {
            run,
            token,
            operation: draft.receipt.0,
        };
        let grants = Grants {
            items: draft.items,
            skills: draft.skills,
        };
        self.create_character_with_authority((account, authority), draft.character, draft.slots, grants)
            .await
    }

    async fn create_character_with_authority(
        &self,
        (account, authority): (AccountId, CreationAuthority),
        character: &NewCharacter,
        slots: u8,
        grants: Grants<'_>,
    ) -> Result<Creation, StorageError> {
        let operation = authority.operation();
        let mut transaction = self.lock_transaction("create_character").await?;
        if !authority.lock(&mut transaction, account).await? {
            return Ok(Creation::SessionGone);
        }
        let Some(slot) = free_slot(&mut transaction, account, slots).await? else {
            return Ok(Creation::NoFreeSlot);
        };
        let Some(created) = insert_character(&mut transaction, account, slot, character).await? else {
            return Ok(Creation::NameTaken);
        };
        let created = created.read()?;
        if let Some(operation) = operation {
            equipment::grant_starter_items(&mut transaction, operation, created.id, grants.items).await?;
        }
        skills::grant_starting_skills(&mut transaction, created.id, grants.skills).await?;
        let commit = transaction
            .commit()
            .await
            .map_err(|error| classify("create_character", &error));
        self.complete_character_creation(operation, account, created, commit)
            .await
    }

    async fn complete_character_creation(
        &self,
        operation: Option<OperationId>,
        account: AccountId,
        created: CharacterSummary,
        commit: Result<(), StorageError>,
    ) -> Result<Creation, StorageError> {
        let Err(error) = commit else {
            return Ok(Creation::Created(created));
        };
        if let (Some(operation), StorageError::Unavailable(_)) = (operation, &error)
            && let CharacterCreationRecovery::Created(recovered) = self
                .recover_character_creation(CharacterCreationReceipt(operation), account)
                .await?
            && recovered.id == created.id
        {
            return Ok(Creation::Created(created));
        }
        Err(error)
    }

    pub async fn load_character(
        &self,
        account: AccountId,
        name: &str,
    ) -> Result<Option<StoredCharacter>, StorageError> {
        sqlx::query_as!(
            CharacterRow,
            r#"SELECT characters.id, save_version, name, class, level, experience, unspent_stat_points,
                      strength, agility, vitality, energy, command, current_health, current_mana, zen,
                      map_number, position_x, position_y, facing_direction, reputation, murder_count, reputation_progress, is_blocked,
                      characters.has_items_locked OR accounts.has_items_locked AS "has_items_locked!"
               FROM characters
               JOIN accounts ON accounts.id = characters.account_id
               WHERE account_id = $1 AND lower(name) = lower($2) AND deleted_at IS NULL"#,
            account.0,
            name,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("load_character", &error))?
        .map(CharacterRow::read)
        .transpose()
    }

    pub async fn delete_character(&self, account: AccountId, name: &str) -> Result<Deletion, StorageError> {
        self.delete_character_with_session(None, account, name).await
    }

    /// Deletes a character while the token owns the account.
    pub async fn delete_character_in_session(
        &self,
        token: SessionToken,
        account: AccountId,
        name: &str,
    ) -> Result<Deletion, StorageError> {
        self.delete_character_with_session(Some(token), account, name).await
    }

    async fn delete_character_with_session(
        &self,
        token: Option<SessionToken>,
        account: AccountId,
        name: &str,
    ) -> Result<Deletion, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("delete_character", &error))?;
        if !lock_character_account(&mut transaction, token, account, "delete_character").await? {
            return Ok(Deletion::SessionGone);
        }
        let target = sqlx::query!(
            r#"SELECT id, EXISTS (
                   SELECT 1 FROM account_sessions WHERE character_id = characters.id
               ) AS "in_use!"
               FROM characters
               WHERE account_id = $1 AND lower(name) = lower($2) AND deleted_at IS NULL"#,
            account.0,
            name,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("delete_character", &error))?;
        let Some(target) = target else {
            return Ok(Deletion::NotFound);
        };
        if target.in_use {
            return Ok(Deletion::InUse);
        }
        sqlx::query!(
            "UPDATE characters SET slot = NULL, deleted_at = statement_timestamp() WHERE id = $1",
            target.id,
        )
        .execute(&mut *transaction)
        .await
        .map_err(|error| classify("delete_character", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("delete_character", &error))?;
        Ok(Deletion::Deleted)
    }

    pub async fn restore_character(&self, name: &str, slots: u8) -> Result<Restoration, StorageError> {
        let mut transaction = self
            .pool
            .begin()
            .await
            .map_err(|error| classify("restore_character", &error))?;
        let target = sqlx::query!(
            "SELECT characters.id, characters.account_id
             FROM characters
             JOIN accounts ON accounts.id = characters.account_id
             WHERE lower(characters.name) = lower($1) AND characters.deleted_at IS NOT NULL
             FOR NO KEY UPDATE OF accounts",
            name,
        )
        .fetch_optional(&mut *transaction)
        .await
        .map_err(|error| classify("restore_character", &error))?;
        let Some(target) = target else {
            return Ok(Restoration::NotFound);
        };
        if !lock_deleted_character(&mut transaction, target.id).await? {
            return Ok(Restoration::NotFound);
        }
        let Some(slot) = free_slot(&mut transaction, AccountId(target.account_id), slots).await? else {
            return Ok(Restoration::NoFreeSlot);
        };
        let restored = sqlx::query_as!(
            SummaryRow,
            r#"UPDATE characters SET slot = $2, deleted_at = NULL
               WHERE id = $1
               RETURNING id, slot AS "slot!", name, class, level, is_blocked"#,
            target.id,
            slot,
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| classify("restore_character", &error))?
        .read()?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("restore_character", &error))?;
        Ok(Restoration::Restored(restored))
    }

    pub async fn purge_deleted_characters(&self, older_than_days: u32) -> Result<u64, StorageError> {
        let mut transaction = self.lock_transaction("purge_deleted_characters").await?;
        let candidates = lock_purge_candidates(&mut transaction, older_than_days).await?;
        if candidates.is_empty() {
            return Ok(0);
        }
        equipment::purge_items(&mut transaction, &candidates).await?;
        let purged = sqlx::query!("DELETE FROM characters WHERE id = ANY($1)", &candidates)
            .execute(&mut *transaction)
            .await
            .map_err(|error| classify("purge_deleted_characters", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("purge_deleted_characters", &error))?;
        Ok(purged.rows_affected())
    }
}

async fn lock_purge_candidates(connection: &mut PgConnection, older_than_days: u32) -> Result<Vec<i64>, StorageError> {
    // Clamp at PostgreSQL's earliest finite timestamp without shortening the retention period.
    sqlx::query_scalar!(
        "WITH clock AS (SELECT now() AT TIME ZONE 'UTC' AS utc_now)
         SELECT id FROM characters, clock
         WHERE deleted_at < CASE
             WHEN $1::bigint > utc_now::date - DATE '4714-11-24 BC'
             THEN TIMESTAMPTZ '4714-11-24 00:00:00+00 BC'
             ELSE (utc_now - make_interval(
                 days => LEAST($1::bigint, utc_now::date - DATE '4714-11-24 BC')::integer
             )) AT TIME ZONE 'UTC'
         END ORDER BY id FOR UPDATE OF characters",
        i64::from(older_than_days),
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("lock_purge_candidates", &error))
}

/// What a character receives in the same transaction that creates it.
struct Grants<'a> {
    items: &'a [NewItem],
    skills: &'a [&'a str],
}

impl Grants<'_> {
    const NONE: Grants<'static> = Grants {
        items: &[],
        skills: &[],
    };
}

enum CreationAuthority {
    Account,
    Session(SessionToken),
    World {
        run: RunId,
        token: SessionToken,
        operation: OperationId,
    },
}

impl CreationAuthority {
    fn operation(&self) -> Option<OperationId> {
        match self {
            Self::World { operation, .. } => Some(*operation),
            Self::Account | Self::Session(_) => None,
        }
    }

    async fn lock(self, connection: &mut PgConnection, account: AccountId) -> Result<bool, StorageError> {
        let operation = "create_character";
        match self {
            Self::Account => lock_character_account(connection, None, account, operation).await,
            Self::Session(token) => lock_character_account(connection, Some(token), account, operation).await,
            Self::World {
                run,
                token,
                operation: id,
            } => {
                lock_operation(connection, id).await?;
                Ok(lock_session_account_for_run(connection, run, token, operation).await? == Some(account))
            }
        }
    }
}

async fn lock_character_account(
    connection: &mut PgConnection,
    token: Option<SessionToken>,
    account: AccountId,
    operation: &str,
) -> Result<bool, StorageError> {
    let Some(token) = token else {
        lock_account(connection, account).await?;
        return Ok(true);
    };
    Ok(lock_session_account(connection, token, operation).await? == Some(account))
}

#[expect(
    clippy::cognitive_complexity,
    reason = "sqlx 0.9.1 generates one type-checking branch per bind in this 14-column insert"
)]
async fn insert_character(
    connection: &mut PgConnection,
    account: AccountId,
    slot: i16,
    character: &NewCharacter,
) -> Result<Option<SummaryRow>, StorageError> {
    sqlx::query_as!(
        SummaryRow,
        r#"INSERT INTO characters (account_id, slot, name, class, strength, agility, vitality, energy,
                                    command, current_health, current_mana, map_number, position_x, position_y)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
           ON CONFLICT (lower(name)) DO NOTHING
           RETURNING id, slot AS "slot!", name, class, level, is_blocked"#,
        account.0,
        slot,
        character.name,
        character.class,
        i32::from(character.strength),
        i32::from(character.agility),
        i32::from(character.vitality),
        i32::from(character.energy),
        i32::from(character.command),
        character.current_health,
        character.current_mana,
        i16::from(character.map_number),
        i16::from(character.position_x),
        i16::from(character.position_y),
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("create_character", &error))
}

async fn lock_deleted_character(connection: &mut PgConnection, id: i64) -> Result<bool, StorageError> {
    let locked = sqlx::query_scalar!(
        "SELECT id FROM characters WHERE id = $1 AND deleted_at IS NOT NULL FOR NO KEY UPDATE",
        id,
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("restore_character", &error))?;
    Ok(locked.is_some())
}

async fn free_slot(connection: &mut PgConnection, account: AccountId, slots: u8) -> Result<Option<i16>, StorageError> {
    sqlx::query_scalar!(
        r#"SELECT candidate::smallint AS "slot!"
           FROM generate_series(0, $2::integer - 1) AS candidate
           WHERE NOT EXISTS (
               SELECT 1 FROM characters WHERE account_id = $1 AND slot = candidate
           )
           ORDER BY candidate
           LIMIT 1"#,
        account.0,
        i32::from(slots),
    )
    .fetch_optional(connection)
    .await
    .map_err(|error| classify("free_character_slot", &error))
}

struct SummaryRow {
    id: i64,
    slot: i16,
    name: String,
    class: String,
    level: i32,
    is_blocked: bool,
}

impl SummaryRow {
    fn read(self) -> Result<CharacterSummary, StorageError> {
        Ok(CharacterSummary {
            id: CharacterId(self.id),
            slot: read_integer("characters.slot", self.slot)?,
            name: self.name,
            class: self.class,
            level: read_integer("characters.level", self.level)?,
            is_blocked: self.is_blocked,
        })
    }
}

struct CharacterRow {
    id: i64,
    save_version: i64,
    name: String,
    class: String,
    level: i32,
    experience: i64,
    unspent_stat_points: i32,
    strength: i32,
    agility: i32,
    vitality: i32,
    energy: i32,
    command: i32,
    current_health: f32,
    current_mana: f32,
    zen: i64,
    map_number: i16,
    position_x: i16,
    position_y: i16,
    facing_direction: i16,
    reputation: String,
    murder_count: i32,
    reputation_progress: i32,
    is_blocked: bool,
    has_items_locked: bool,
}

impl CharacterRow {
    fn read(self) -> Result<StoredCharacter, StorageError> {
        Ok(StoredCharacter {
            id: CharacterId(self.id),
            save_version: SaveVersion(self.save_version),
            name: self.name,
            class: self.class,
            level: read_integer("characters.level", self.level)?,
            experience: read_integer("characters.experience", self.experience)?,
            unspent_stat_points: read_integer("characters.unspent_stat_points", self.unspent_stat_points)?,
            strength: read_integer("characters.strength", self.strength)?,
            agility: read_integer("characters.agility", self.agility)?,
            vitality: read_integer("characters.vitality", self.vitality)?,
            energy: read_integer("characters.energy", self.energy)?,
            command: read_integer("characters.command", self.command)?,
            current_health: self.current_health,
            current_mana: self.current_mana,
            zen: read_integer("characters.zen", self.zen)?,
            map_number: read_integer("characters.map_number", self.map_number)?,
            position_x: read_integer("characters.position_x", self.position_x)?,
            position_y: read_integer("characters.position_y", self.position_y)?,
            facing_direction: read_integer("characters.facing_direction", self.facing_direction)?,
            reputation: self.reputation,
            murder_count: self.murder_count,
            reputation_progress: self.reputation_progress,
            is_blocked: self.is_blocked,
            has_items_locked: self.has_items_locked,
        })
    }
}

fn read_integer<T: TryFrom<N>, N: Copy + std::fmt::Display>(column: &str, value: N) -> Result<T, StorageError> {
    T::try_from(value).map_err(|_| StorageError::Failed(format!("{column} holds {value}, which is out of range")))
}

#[cfg(test)]
pub(crate) mod tests;

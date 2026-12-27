use std::num::NonZeroU32;
use std::time::Duration;

use sqlx::PgConnection;

use crate::accounts::lock_account;
use crate::error::classify;
use crate::{AccountId, Database, StorageError, WorldId};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VipSchedule {
    Consecutive,
    Concurrent,
}

#[derive(Debug, Clone, Copy)]
pub struct VipTerms<'a> {
    pub package: &'a str,
    pub world: Option<WorldId>,
    pub days: NonZeroU32,
    pub schedule: VipSchedule,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VipGrant {
    pub package: String,
    pub world: Option<WorldId>,
    pub starts_at: String,
    pub expires_at: String,
    pub active: bool,
    pub overlap: bool,
}

/// When one grant counts, measured from the moment it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VipWindow {
    pub package: String,
    pub overlap: bool,
    /// Zero for a grant already running.
    pub starts_in: Duration,
    pub ends_in: Duration,
}

impl Database {
    /// The global and world grants that have not ended, with the time left on the database clock.
    pub async fn vip_windows(&self, account: AccountId, world: WorldId) -> Result<Vec<VipWindow>, StorageError> {
        let windows = sqlx::query!(
            r#"WITH vip_time AS MATERIALIZED (SELECT clock_timestamp() AS at)
            SELECT package, is_overlap AS overlap,
                ceil(greatest(extract(epoch FROM starts_at - vip_time.at) * 1000, 0))::bigint AS "starts_in!",
                floor(greatest(extract(epoch FROM expires_at - vip_time.at) * 1000, 0))::bigint AS "ends_in!"
            FROM account_vip_grants, vip_time
            WHERE account_id = $1 AND (world_id IS NULL OR world_id = $2)
              AND expires_at > vip_time.at
            ORDER BY starts_at, id"#,
            account.0,
            world.number(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("vip_windows", &error))?;
        let millis = |value: i64| Duration::from_millis(u64::try_from(value).unwrap_or(0));
        Ok(windows
            .into_iter()
            .map(|window| VipWindow {
                package: window.package,
                overlap: window.overlap,
                starts_in: millis(window.starts_in),
                ends_in: millis(window.ends_in),
            })
            .collect())
    }

    /// Grants a finite package in one world or globally.
    pub async fn grant_vip(&self, account: AccountId, terms: VipTerms<'_>) -> Result<VipGrant, StorageError> {
        let mut transaction = self.lock_transaction("grant_vip").await?;
        lock_account(&mut transaction, account).await?;
        let world = terms.world.map(WorldId::number);
        let seconds = i64::from(terms.days.get()) * 86_400;
        let consecutive = terms.schedule == VipSchedule::Consecutive;
        let grant = sqlx::query!(
            r#"WITH start AS (
                SELECT greatest(statement_timestamp(), CASE WHEN $5 THEN
                    (SELECT max(expires_at) FROM account_vip_grants
                     WHERE account_id = $1 AND package = $2 AND world_id IS NOT DISTINCT FROM $3)
                END) AS at
            ), inserted AS (
                INSERT INTO account_vip_grants (account_id, package, world_id, starts_at, expires_at, is_overlap)
                SELECT $1, $2, $3, at, at + $4::bigint * interval '1 second', NOT $5 FROM start
                RETURNING package, world_id, starts_at, expires_at, is_overlap
            )
            SELECT package, world_id, is_overlap AS overlap,
                to_char(starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS.US "UTC"') AS "starts_at!",
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS.US "UTC"') AS "expires_at!",
                (starts_at <= statement_timestamp() AND expires_at > statement_timestamp()) AS "active!"
            FROM inserted"#,
            account.0,
            terms.package,
            world,
            seconds,
            consecutive,
        )
        .fetch_one(&mut *transaction)
        .await
        .map_err(|error| classify("grant_vip", &error))?;
        transaction
            .commit()
            .await
            .map_err(|error| classify("grant_vip", &error))?;
        Ok(VipGrant {
            package: grant.package,
            world: grant.world_id.map(WorldId::new),
            starts_at: grant.starts_at,
            expires_at: grant.expires_at,
            active: grant.active,
            overlap: grant.overlap,
        })
    }

    /// Lists active and upcoming global and world grants, excluding expired grants.
    pub async fn vip_grants(&self, account: AccountId, world: WorldId) -> Result<Vec<VipGrant>, StorageError> {
        let grants = sqlx::query!(
            r#"WITH vip_time AS MATERIALIZED (SELECT clock_timestamp() AS at)
            SELECT package, world_id, is_overlap AS overlap,
                to_char(starts_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS.US "UTC"') AS "starts_at!",
                to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS.US "UTC"') AS "expires_at!",
                (starts_at <= vip_time.at) AS "active!"
            FROM account_vip_grants, vip_time
            WHERE account_id = $1 AND (world_id IS NULL OR world_id = $2)
              AND expires_at > vip_time.at
            ORDER BY starts_at, id"#,
            account.0,
            world.number(),
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("vip_grants", &error))?;
        Ok(grants
            .into_iter()
            .map(|grant| VipGrant {
                package: grant.package,
                world: grant.world_id.map(WorldId::new),
                starts_at: grant.starts_at,
                expires_at: grant.expires_at,
                active: grant.active,
                overlap: grant.overlap,
            })
            .collect())
    }

    /// Checks for an active package or administrator role in this world or globally.
    pub async fn vip_can_enter(
        &self,
        account: AccountId,
        world: WorldId,
        required: &str,
    ) -> Result<bool, StorageError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("vip_can_enter", &error))?;
        can_enter(&mut connection, account, world, required).await
    }
}

pub(crate) async fn can_enter(
    connection: &mut PgConnection,
    account: AccountId,
    world: WorldId,
    required: &str,
) -> Result<bool, StorageError> {
    sqlx::query_scalar!(
        r#"WITH vip_time AS MATERIALIZED (SELECT clock_timestamp() AS at)
        SELECT (EXISTS (SELECT 1 FROM account_vip_grants, vip_time
            WHERE account_id = $1 AND package = $3 AND (world_id IS NULL OR world_id = $2)
              AND starts_at <= vip_time.at AND expires_at > vip_time.at)
            OR EXISTS (SELECT 1 FROM account_roles WHERE account_id = $1 AND role = 'administrator'
                       AND (world_id IS NULL OR world_id = $2))) AS "allowed!""#,
        account.0,
        world.number(),
        required,
    )
    .fetch_one(connection)
    .await
    .map_err(|error| classify("vip_can_enter", &error))
}

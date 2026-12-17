use uuid::Uuid;

use crate::database::Database;
use crate::error::{StorageError, classify};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorldId(i16);

impl WorldId {
    pub const fn new(number: i16) -> WorldId {
        WorldId(number)
    }

    pub const fn number(self) -> i16 {
        self.0
    }
}

/// One start of a world: a world that starts again gets another, and the old one stops counting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RunId(Uuid);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldAnnouncement {
    pub id: WorldId,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub max_players: u32,
    pub is_listed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedWorld {
    pub id: WorldId,
    pub name: String,
    pub address: String,
    pub port: u16,
    pub player_count: u32,
    pub max_players: u32,
    pub is_listed: bool,
    pub is_accepting_players: bool,
    /// `None` when it never renewed or left on purpose.
    pub seconds_since_seen: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renewal {
    Renewed,
    /// Another run announced this world: the caller must stop.
    Replaced,
}

impl Database {
    /// Starts a new run, not accepting players yet.
    pub async fn announce_world(&self, world: &WorldAnnouncement) -> Result<RunId, StorageError> {
        let run = sqlx::query_scalar!(
            r#"INSERT INTO worlds (id, name, address, port, max_players, is_listed, run_id, last_seen_at)
               VALUES ($1, $2, $3, $4, $5, $6, gen_random_uuid(), now())
               ON CONFLICT (id) DO UPDATE
               SET name = excluded.name, address = excluded.address, port = excluded.port,
                   max_players = excluded.max_players, is_listed = excluded.is_listed,
                   player_count = 0, is_accepting_players = false,
                   run_id = excluded.run_id, last_seen_at = excluded.last_seen_at
               RETURNING run_id AS "run_id!""#,
            world.id.0,
            world.name,
            world.address,
            i32::from(world.port),
            to_count("max_players", world.max_players)?,
            world.is_listed,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|error| classify("announce_world", &error))?;
        Ok(RunId(run))
    }

    pub async fn renew_world(
        &self,
        id: WorldId,
        run: RunId,
        player_count: u32,
        is_accepting_players: bool,
    ) -> Result<Renewal, StorageError> {
        let renewed = sqlx::query!(
            "UPDATE worlds
             SET player_count = $3, is_accepting_players = $4, last_seen_at = now()
             WHERE id = $1 AND run_id = $2",
            id.0,
            run.0,
            to_count("player_count", player_count)?,
            is_accepting_players,
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("renew_world", &error))?;
        Ok(if renewed.rows_affected() == 1 {
            Renewal::Renewed
        } else {
            Renewal::Replaced
        })
    }

    /// A world that leaves on purpose shows as closed at once, without waiting for its time to run out.
    pub async fn retire_world(&self, id: WorldId, run: RunId) -> Result<(), StorageError> {
        sqlx::query!(
            "UPDATE worlds
             SET player_count = 0, is_accepting_players = false, last_seen_at = NULL
             WHERE id = $1 AND run_id = $2",
            id.0,
            run.0,
        )
        .execute(&self.pool)
        .await
        .map_err(|error| classify("retire_world", &error))?;
        Ok(())
    }

    pub async fn list_worlds(&self) -> Result<Vec<ListedWorld>, StorageError> {
        let rows = sqlx::query!(
            r#"SELECT id, name, address, port, player_count, max_players, is_listed, is_accepting_players,
                      floor(extract(epoch FROM now() - last_seen_at))::bigint AS seconds_since_seen
               FROM worlds
               ORDER BY id"#
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|error| classify("list_worlds", &error))?;
        rows.into_iter()
            .map(|row| {
                Ok(ListedWorld {
                    id: WorldId(row.id),
                    name: row.name,
                    address: row.address,
                    port: from_database("port", row.port)?,
                    player_count: from_database("player_count", row.player_count)?,
                    max_players: from_database("max_players", row.max_players)?,
                    is_listed: row.is_listed,
                    is_accepting_players: row.is_accepting_players,
                    seconds_since_seen: row.seconds_since_seen.map(seconds),
                })
            })
            .collect()
    }
}

fn to_count(column: &str, value: u32) -> Result<i32, StorageError> {
    i32::try_from(value).map_err(|_| StorageError::Failed(format!("{column}: {value} does not fit the database")))
}

fn from_database<T: TryFrom<i32>>(column: &str, value: i32) -> Result<T, StorageError> {
    T::try_from(value).map_err(|_| StorageError::Failed(format!("{column}: the database holds {value}")))
}

/// Never negative, because a clock that went back must not make a world look newer than now.
fn seconds(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;

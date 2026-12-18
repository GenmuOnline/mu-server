use std::time::Duration;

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
pub struct RunId(pub(crate) Uuid);

impl std::fmt::Display for RunId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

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
    pub run: Option<RunId>,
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

/// What `list_worlds` found: the rows it could read, and the ones it left out so that the others still show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WorldList {
    pub worlds: Vec<ListedWorld>,
    pub unreadable: Vec<UnreadableWorld>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadableWorld {
    pub id: WorldId,
    pub problem: RowProblem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RowProblem {
    #[error("last_seen_at is not a finite time")]
    SeenAtNotFinite,
    #[error("{column} holds {value}")]
    OutOfRange { column: &'static str, value: i32 },
}

/// What the world tells the login server about itself on each renewal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Presence {
    pub player_count: u32,
    pub is_accepting_players: bool,
}

impl Presence {
    pub const fn new(player_count: u32, is_accepting_players: bool) -> Self {
        Self {
            player_count,
            is_accepting_players,
        }
    }

    pub const CLOSED: Presence = Presence {
        player_count: 0,
        is_accepting_players: false,
    };
}

/// What happened to a request to start a world.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Announcement {
    /// The caller owns the world now.
    Started(RunId),
    /// Another run renewed this world too recently: the caller may ask again after `retry_after`.
    Occupied { retry_after: Duration },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renewal {
    Renewed,
    /// Another run announced this world: the caller must stop.
    Replaced,
}

impl Database {
    /// Starts a new run, not accepting players yet, unless the world renewed within `takeover_after` (a retired one is free).
    pub async fn announce_world(
        &self,
        world: &WorldAnnouncement,
        takeover_after: Duration,
    ) -> Result<Announcement, StorageError> {
        let mut connection = self.world_writer().await?;
        if let Some(run) = Self::start_world_if_free(&mut connection, world, takeover_after).await? {
            notify_login(&mut connection).await;
            return Ok(Announcement::Started(run));
        }
        drop(connection);
        Ok(Announcement::Occupied {
            retry_after: self.time_until_free(world.id, takeover_after).await?,
        })
    }

    async fn start_world_if_free(
        connection: &mut sqlx::PgConnection,
        world: &WorldAnnouncement,
        takeover_after: Duration,
    ) -> Result<Option<RunId>, StorageError> {
        let started = sqlx::query_scalar!(
            r#"INSERT INTO worlds (id, name, address, port, max_players, is_listed, run_id, last_seen_at)
               VALUES ($1, $2, $3, $4, $5, $6, gen_random_uuid(), now())
               ON CONFLICT (id) DO UPDATE
               SET name = excluded.name, address = excluded.address, port = excluded.port,
                   max_players = excluded.max_players, is_listed = excluded.is_listed,
                   player_count = 0, is_accepting_players = false,
                   run_id = excluded.run_id, last_seen_at = excluded.last_seen_at
               WHERE worlds.last_seen_at IS NULL
                  OR NOT isfinite(worlds.last_seen_at)
                  OR worlds.last_seen_at <= now() - make_interval(secs => $7)
               RETURNING run_id AS "run_id!""#,
            world.id.0,
            world.name,
            world.address,
            i32::from(world.port),
            to_count("max_players", world.max_players)?,
            world.is_listed,
            takeover_after.as_secs_f64(),
        )
        .fetch_optional(connection)
        .await
        .map_err(|error| classify("announce_world", &error))?;
        Ok(started.map(RunId))
    }

    /// Zero when the world is free by now, as it can be if the other run retired since the refusal.
    async fn time_until_free(&self, id: WorldId, takeover_after: Duration) -> Result<Duration, StorageError> {
        let seconds = sqlx::query_scalar!(
            r#"SELECT CASE WHEN isfinite(last_seen_at)
                           THEN GREATEST(0, extract(epoch FROM last_seen_at + make_interval(secs => $2) - now()))::float8
                      END AS "seconds"
               FROM worlds
               WHERE id = $1"#,
            id.0,
            takeover_after.as_secs_f64(),
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(|error| classify("time_until_free", &error))?
        .flatten()
        .unwrap_or(0.0);
        // A wait it cannot read is never zero, which would make the caller ask again at once, forever.
        Ok(Duration::try_from_secs_f64(seconds).unwrap_or(takeover_after))
    }

    pub async fn renew_world(
        &self,
        id: WorldId,
        run: RunId,
        presence: Presence,
        takeover_after: Duration,
    ) -> Result<Renewal, StorageError> {
        let mut connection = self.world_writer().await?;
        let changed = sqlx::query_scalar!(
            r#"UPDATE worlds
               SET player_count = $3, is_accepting_players = $4, last_seen_at = now()
               WHERE id = $1 AND run_id = $2
               RETURNING (old.last_seen_at IS NULL OR NOT isfinite(old.last_seen_at)
                                OR old.last_seen_at <= now() - make_interval(secs => $5)
                                OR old.is_accepting_players <> new.is_accepting_players
                                OR (old.player_count >= old.max_players) <> (new.player_count >= new.max_players)
                         ) AS "changed!""#,
            id.0,
            run.0,
            to_count("player_count", presence.player_count)?,
            presence.is_accepting_players,
            takeover_after.as_secs_f64(),
        )
        .fetch_optional(&mut *connection)
        .await
        .map_err(|error| classify("renew_world", &error))?;
        let Some(changed) = changed else {
            return Ok(Renewal::Replaced);
        };
        if changed {
            notify_login(&mut connection).await;
        }
        Ok(Renewal::Renewed)
    }

    /// A world that leaves on purpose shows as closed at once, without waiting for its time to run out.
    pub async fn retire_world(&self, id: WorldId, run: RunId) -> Result<(), StorageError> {
        let mut connection = self.world_writer().await?;
        let retired = sqlx::query!(
            r#"UPDATE worlds
               SET player_count = 0, is_accepting_players = false, last_seen_at = NULL
               WHERE id = $1 AND run_id = $2"#,
            id.0,
            run.0,
        )
        .execute(&mut *connection)
        .await
        .map_err(|error| classify("retire_world", &error))?;
        if retired.rows_affected() == 1 {
            notify_login(&mut connection).await;
        }
        Ok(())
    }

    async fn world_writer(&self) -> Result<sqlx::pool::PoolConnection<sqlx::Postgres>, StorageError> {
        self.pool
            .acquire()
            .await
            .map_err(|error| classify("write world", &error))
    }

    /// A row that makes no sense is left out and named, so one bad row cannot empty the list.
    pub async fn list_worlds(&self) -> Result<WorldList, StorageError> {
        self.list_worlds_timed(|| ()).await.map(|(_, list)| list)
    }

    /// Timestamp the query once connected, since PostgreSQL already includes the pool wait in each heartbeat age.
    pub async fn list_worlds_timed<T>(&self, now: impl FnOnce() -> T) -> Result<(T, WorldList), StorageError> {
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("list_worlds", &error))?;
        let started = now();
        let rows = sqlx::query_as!(
            WorldRow,
            r#"SELECT id, run_id, name, address, port, player_count, max_players, is_listed, is_accepting_players,
                      isfinite(last_seen_at) AS "seen_at_is_finite?",
                      CASE WHEN isfinite(last_seen_at)
                           THEN floor(extract(epoch FROM now() - last_seen_at))::bigint
                      END AS "seconds_since_seen?"
               FROM worlds
               ORDER BY id"#
        )
        .fetch_all(&mut *connection)
        .await
        .map_err(|error| classify("list_worlds", &error))?;
        drop(connection);
        let mut list = WorldList::default();
        for row in rows {
            let id = WorldId(row.id);
            match row.read() {
                Ok(world) => list.worlds.push(world),
                Err(problem) => list.unreadable.push(UnreadableWorld { id, problem }),
            }
        }
        Ok((started, list))
    }
}

// A full notification queue must not roll back a heartbeat. Polling covers a missed notice.
async fn notify_login(connection: &mut sqlx::PgConnection) {
    let _ = sqlx::query!("NOTIFY mu_worlds").execute(connection).await;
}

struct WorldRow {
    run_id: Option<Uuid>,
    id: i16,
    name: String,
    address: String,
    port: i32,
    player_count: i32,
    max_players: i32,
    is_listed: bool,
    is_accepting_players: bool,
    /// `None` when it was never seen or left on purpose.
    seen_at_is_finite: Option<bool>,
    seconds_since_seen: Option<i64>,
}

impl WorldRow {
    fn read(self) -> Result<ListedWorld, RowProblem> {
        if self.seen_at_is_finite == Some(false) {
            return Err(RowProblem::SeenAtNotFinite);
        }
        Ok(ListedWorld {
            run: self.run_id.map(RunId),
            id: WorldId(self.id),
            name: self.name,
            address: self.address,
            port: from_database("port", self.port)?,
            player_count: from_database("player_count", self.player_count)?,
            max_players: from_database("max_players", self.max_players)?,
            is_listed: self.is_listed,
            is_accepting_players: self.is_accepting_players,
            seconds_since_seen: self.seconds_since_seen.map(seconds),
        })
    }
}

fn to_count(column: &str, value: u32) -> Result<i32, StorageError> {
    i32::try_from(value).map_err(|_| StorageError::Failed(format!("{column}: {value} does not fit the database")))
}

fn from_database<T: TryFrom<i32>>(column: &'static str, value: i32) -> Result<T, RowProblem> {
    T::try_from(value).map_err(|_| RowProblem::OutOfRange { column, value })
}

/// Never negative, because a clock that went back must not make a world look newer than now.
pub(crate) fn seconds(value: i64) -> u32 {
    u32::try_from(value.max(0)).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;

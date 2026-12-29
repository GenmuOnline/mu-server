use std::net::{SocketAddr, TcpListener};
use std::time::Duration;

use sqlx::PgPool;
use storage::{
    Announcement, Database, ListedWorld, NewAccount, Opening, PoolLimits, RunId, WorldAnnouncement, WorldId,
};

pub(super) const WORLD: WorldId = WorldId::new(0);
pub(super) const WAIT: Duration = Duration::from_secs(10);

pub(super) fn free_address() -> SocketAddr {
    TcpListener::bind("127.0.0.1:0")
        .expect("find an available port")
        .local_addr()
        .expect("read the local address")
}

/// For settings files a test writes itself, which replace the shared one.
pub(super) const DELAYED_RESOURCES: &str = include_str!("../shared/delayed-resources.toml");

/// An automatic resource update must not reach a test that waits for something else.
pub(super) fn delay_resources(config: String) -> String {
    if config.contains("content_settings") {
        return config;
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/shared/delayed-resources.toml");
    config.replacen("[world]", &format!("[world]\ncontent_settings = '{path}'"), 1)
}

pub(super) fn config_text(address: SocketAddr) -> String {
    let generation = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
    format!(
        r#"[world]
id = 0
name = "Main"
host = "192.0.2.10"
max_players = 100
listed = true
pvp = false
generation = "{generation}"
staff_role_check_seconds = 10
game_profile = "repack-1.02i"

[client]
listen = "{address}"
obfuscation = false
version = "10209"
serial = "MULORDSVERSAO102"
text_encoding = "windows-1252"
"#
    )
}

pub(super) async fn wait_for_listed(database: &Database, matches: impl Fn(&ListedWorld) -> bool) -> ListedWorld {
    try_wait_for_listed(database, matches)
        .await
        .map_err(|(elapsed, _)| elapsed)
        .expect("the world never reached the expected state in the list")
}

pub(super) async fn try_wait_for_listed(
    database: &Database,
    matches: impl Fn(&ListedWorld) -> bool,
) -> Result<ListedWorld, (tokio::time::error::Elapsed, Option<ListedWorld>)> {
    let mut last_world = None;
    tokio::time::timeout(WAIT, async {
        loop {
            match world_0(database).await {
                Some(world) if world.seconds_since_seen.is_some() && matches(&world) => return world,
                Some(world) => last_world = Some(world),
                None => {}
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .map_err(|elapsed| (elapsed, last_world))
}

pub(super) async fn open_session(database: &Database) {
    let NewAccount::Created(account) = database
        .create_account("Player", "$argon2id$test", "$argon2id$test")
        .await
        .expect("create account")
    else {
        panic!("an unused account name");
    };
    assert!(matches!(
        database.open_session(account, WORLD).await.expect("open session"),
        Opening::Opened(_)
    ));
}

pub(super) async fn session_count(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM account_sessions WHERE world_id = $1")
        .bind(WORLD.number())
        .fetch_one(pool)
        .await
        .expect("count sessions")
}

/// The address of the database `pool` was made in, which is the one a program of the test must use.
pub(super) fn url_of(pool: &PgPool) -> String {
    let base = std::env::var("DATABASE_URL").expect("DATABASE_URL names the server of the tests");
    let (server, _) = base.rsplit_once('/').expect("an address with a database");
    let name = pool
        .connect_options()
        .get_database()
        .expect("a database name")
        .to_owned();
    format!("{server}/{name}")
}

pub(super) async fn database_of(pool: &PgPool) -> Database {
    let limits = PoolLimits {
        connections: 3,
        acquire: Duration::from_secs(5),
    };
    let database = Database::connect(&url_of(pool), limits).await.expect("connect");
    database.migrate().await.expect("migrate");
    database
}

pub(super) fn announcement(name: &str) -> WorldAnnouncement {
    WorldAnnouncement {
        id: WORLD,
        name: name.to_owned(),
        address: "192.0.2.10".to_owned(),
        port: 55901,
        max_players: 100,
        is_listed: true,
    }
}

/// A world that is already running, as another `mu-world` would have left it.
pub(super) async fn live_world(database: &Database, name: &str, takeover_after: Duration) -> RunId {
    match database
        .announce_world(&announcement(name), takeover_after)
        .await
        .expect("announce")
    {
        Announcement::Started(run) => run,
        Announcement::Occupied { .. } => panic!("world 0 is taken"),
    }
}

pub(super) async fn world_0(database: &Database) -> Option<ListedWorld> {
    database
        .list_worlds()
        .await
        .expect("list")
        .worlds
        .into_iter()
        .find(|world| world.id == WORLD)
}

mod client;
pub(super) use client::Client;

#[path = "../shared/credentials.rs"]
mod credentials;
pub(super) use credentials::PASSWORD;
use credentials::{PASSWORD_HASH, PERSONAL_CODE_HASH};

pub(super) async fn account(pool: &PgPool, name: &str) -> storage::AccountId {
    let NewAccount::Created(account) = database_of(pool)
        .await
        .create_account(name, PASSWORD_HASH, PERSONAL_CODE_HASH)
        .await
        .expect("create test account")
    else {
        panic!("test account {name} already exists");
    };
    account
}

pub(super) struct DatabaseOutage {
    administrator: sqlx::PgConnection,
    quoted_database: String,
}

pub(super) async fn cut_database_connections(pool: &PgPool) -> DatabaseOutage {
    use sqlx::Connection;

    let (name, quoted_database): (String, String) =
        sqlx::query_as("SELECT current_database(), quote_ident(current_database())")
            .fetch_one(pool)
            .await
            .expect("identify the isolated test database");
    let mut administrator =
        sqlx::PgConnection::connect_with(&pool.connect_options().as_ref().clone().database("postgres"))
            .await
            .expect("connect to the maintenance database");
    // PostgreSQL quoted the identifier returned by current_database().
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "ALTER DATABASE {quoted_database} ALLOW_CONNECTIONS false"
    )))
    .execute(&mut administrator)
    .await
    .expect("refuse new connections only to this test database");
    sqlx::query("SELECT pg_terminate_backend(pid, 1000) FROM pg_stat_activity WHERE datname = $1")
        .bind(name)
        .execute(&mut administrator)
        .await
        .expect("disconnect existing world connections");
    DatabaseOutage {
        administrator,
        quoted_database,
    }
}

impl DatabaseOutage {
    pub(super) async fn reopen(&mut self) {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "ALTER DATABASE {} ALLOW_CONNECTIONS true",
            self.quoted_database
        )))
        .execute(&mut self.administrator)
        .await
        .expect("restore connections to the test database");
    }
}

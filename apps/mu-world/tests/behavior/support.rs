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

pub(super) fn config_text(address: SocketAddr) -> String {
    let generation = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
    format!(
        r#"[world]
id = 0
name = "Main"
host = "192.0.2.10"
max_players = 100
listed = true
generation = "{generation}"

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
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(world) = world_0(database).await
                && world.seconds_since_seen.is_some()
                && matches(&world)
            {
                return world;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the world never reached the expected state in the list")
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

use std::time::Duration;

use sqlx::PgPool;
use storage::{Announcement, Database, ListedWorld, PoolLimits, RunId, WorldAnnouncement, WorldId};

pub(super) const WORLD: WorldId = WorldId::new(0);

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

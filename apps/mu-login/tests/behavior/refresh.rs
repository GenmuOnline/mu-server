use std::sync::Arc;
use std::time::Duration;

use mu_login::directory::{Directory, FullWorlds, Selection};
use mu_login::listing::ListingRules;
use mu_login::refresh::keep_current;
use mu_login::store::Store;
use protocol::WorldCode;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::{advance, pause, resume, timeout};
use tokio_util::sync::CancellationToken;

use super::program::{announce_world_0, block_the_worlds_table, url_of};

const WAIT: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(60);
const WORLD: WorldCode = WorldCode::new(0);

async fn wait_for_reader(lock: &mut sqlx::Transaction<'_, sqlx::Postgres>) {
    wait_for_waiters(lock, 1).await;
}

async fn wait_for_waiters(lock: &mut sqlx::Transaction<'_, sqlx::Postgres>, expected: i64) {
    timeout(WAIT, async {
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid))",
            )
            .fetch_one(&mut **lock)
            .await
            .unwrap();
            if waiting >= expected {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the table should have the expected waiters");
}

async fn next_list(receiver: &mut watch::Receiver<Arc<Directory>>, load: u8) -> Arc<Directory> {
    timeout(
        WAIT,
        receiver.wait_for(|directory| directory.entries().first().is_some_and(|entry| entry.load == load)),
    )
    .await
    .expect("the world should have the expected load")
    .unwrap()
    .clone()
}

async fn block_world_list_execution(pool: &PgPool) -> sqlx::Transaction<'static, sqlx::Postgres> {
    // A volatile gate in the fixture view waits during execution, including on a new backend.
    sqlx::raw_sql(
        "ALTER TABLE worlds RENAME TO world_heartbeats;
         CREATE VIEW worlds AS SELECT * FROM world_heartbeats
         WHERE (SELECT pg_advisory_xact_lock(1) IS NOT NULL);",
    )
    .execute(pool)
    .await
    .unwrap();

    let mut gate = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *gate)
        .await
        .unwrap();
    gate
}

async fn blocked_backend(gate: &mut sqlx::Transaction<'_, sqlx::Postgres>, blocker: i32, kind: &str) -> i32 {
    timeout(WAIT, async {
        loop {
            let pid = sqlx::query_scalar(
                "SELECT pid FROM pg_locks
                 WHERE NOT granted AND locktype = $1 AND $2 = ANY(pg_blocking_pids(pid))
                 AND (locktype = 'advisory' OR (relation = 'worlds'::regclass AND mode = 'AccessExclusiveLock'))",
            )
            .bind(kind)
            .bind(blocker)
            .fetch_optional(&mut **gate)
            .await
            .unwrap();
            if let Some(pid) = pid {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("backend {blocker} should block a {kind} lock"))
}

#[sqlx::test]
async fn a_delayed_reply_cannot_offer_a_full_world_after_its_heartbeat_expires(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 100).await;
    let limits = storage::PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(5),
    };
    let reads = storage::Database::connect_lazy(&url_of(&pool), limits).unwrap();
    let store = Arc::new(Store::new(reads));
    store.ready().await.unwrap();
    let mut gate = block_world_list_execution(&pool).await;
    let gate_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *gate)
        .await
        .unwrap();
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: Duration::from_secs(30),
        highest_code: WORLD,
        full_worlds: FullWorlds::Selectable,
    };
    let reader = tokio::spawn(keep_current(store, EVERY, rules, Arc::new(sender), stop.clone()));

    let reader_pid = blocked_backend(&mut gate, gate_pid, "advisory").await;
    let second_pool = pool.clone();
    let second = tokio::spawn(async move { block_the_worlds_table(&second_pool).await });
    blocked_backend(&mut gate, reader_pid, "relation").await;
    pause();
    advance(Duration::from_secs(31)).await;
    resume();
    gate.commit().await.unwrap();
    let mut second = timeout(WAIT, second).await.unwrap().unwrap();

    timeout(WAIT, receiver.changed()).await.unwrap().unwrap();
    let stale = receiver.borrow_and_update().clone();
    assert_eq!(stale.entries()[0].load, 128);
    assert_eq!(stale.select(WORLD), Selection::Unavailable);

    // Expired in SQL before the lock goes, so no later read can offer the world until it renews.
    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '2 minutes' WHERE id = 0")
        .execute(&mut *second)
        .await
        .unwrap();
    second.commit().await.unwrap();

    // The clock moves before the renewal, so it cannot time out the read that the renewal asks for.
    pause();
    advance(EVERY).await;
    resume();
    database
        .renew_world(
            storage::WorldId::new(0),
            run,
            storage::Presence::new(100, true),
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    let current = next_list(&mut receiver, 99).await;
    assert!(matches!(current.select(WORLD), Selection::Address { .. }));
    stop.cancel();
    reader.await.unwrap();
}

#[sqlx::test]
async fn waiting_for_a_free_connection_does_not_age_a_fresh_heartbeat_twice(pool: PgPool) {
    announce_world_0(&pool, 100).await;
    let limits = storage::PoolLimits {
        connections: 1,
        acquire: Duration::from_secs(120),
    };
    let database = storage::Database::connect_lazy(&url_of(&pool), limits).unwrap();
    let store = Arc::new(Store::new(database.clone()));
    store.ready().await.unwrap();
    let mut lock = block_the_worlds_table(&pool).await;
    let busy = tokio::spawn(async move { database.list_worlds().await });
    wait_for_reader(&mut lock).await;
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: Duration::from_secs(30),
        highest_code: WORLD,
        full_worlds: FullWorlds::Selectable,
    };
    pause();
    let reader = tokio::spawn(keep_current(store, EVERY, rules, Arc::new(sender), stop.clone()));
    // Let the reader queue behind the only connection, then advance just the local clock.
    tokio::time::sleep(Duration::from_millis(1)).await;
    advance(Duration::from_secs(31)).await;
    resume();
    lock.commit().await.unwrap();
    busy.await.unwrap().unwrap();
    timeout(WAIT, receiver.changed()).await.unwrap().unwrap();
    let current = receiver.borrow_and_update().clone();
    assert_eq!(current.entries()[0].load, 99);
    assert!(matches!(current.select(WORLD), Selection::Address { .. }));
    stop.cancel();
    reader.await.unwrap();
}

#[sqlx::test]
async fn changes_to_admission_reach_the_list_before_the_next_poll(pool: PgPool) {
    let (writer, run) = announce_world_0(&pool, 1).await;
    let limits = storage::PoolLimits {
        connections: 1,
        acquire: WAIT,
    };
    let store = Arc::new(Store::new(
        storage::Database::connect_lazy(&url_of(&pool), limits).unwrap(),
    ));
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: EVERY,
        highest_code: WORLD,
        full_worlds: FullWorlds::Unavailable,
    };
    let reader = tokio::spawn(keep_current(store, EVERY, rules, Arc::new(sender), stop.clone()));
    next_list(&mut receiver, 1).await;
    let id = storage::WorldId::new(0);
    for (count, accepting, expected) in [(1, false, 128), (2, true, 2), (100, true, 100), (99, true, 99)] {
        writer
            .renew_world(
                id,
                run,
                storage::Presence::new(count, accepting),
                Duration::from_secs(30),
            )
            .await
            .unwrap();
        next_list(&mut receiver, expected).await;
    }
    writer.retire_world(id, run).await.unwrap();
    next_list(&mut receiver, 128).await;
    stop.cancel();
    timeout(WAIT, reader).await.unwrap().unwrap();
}

async fn listener_pid(pool: &PgPool) -> i32 {
    timeout(WAIT, async {
        loop {
            let listener = sqlx::query_scalar(
                "SELECT pid FROM pg_stat_activity WHERE datname = current_database() AND query LIKE 'LISTEN %mu_worlds%' AND state = 'idle'"
            ).fetch_optional(pool).await.unwrap();
            if let Some(pid) = listener {
                break pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("a dedicated listener")
}

#[sqlx::test]
async fn subscribing_again_reads_changes_missed_by_the_listener(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: EVERY,
        highest_code: WORLD,
        full_worlds: FullWorlds::Unavailable,
    };
    let reader = tokio::spawn(keep_current(
        Arc::new(Store::new(database.clone())),
        EVERY,
        rules,
        Arc::new(sender),
        stop.clone(),
    ));
    next_list(&mut receiver, 1).await;
    database
        .renew_world(
            storage::WorldId::new(0),
            run,
            storage::Presence::new(100, true),
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    next_list(&mut receiver, 100).await;
    let pid = listener_pid(&pool).await;
    sqlx::query("UPDATE worlds SET player_count = 37 WHERE id = 0")
        .execute(&pool)
        .await
        .unwrap();
    let stopped: bool = sqlx::query_scalar("SELECT pg_terminate_backend($1, 1000)")
        .bind(pid)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(stopped);
    next_list(&mut receiver, 37).await;
    assert_ne!(listener_pid(&pool).await, pid);
    super::program::renew_world_0(&database, run, false).await;
    next_list(&mut receiver, 128).await;
    stop.cancel();
    reader.await.unwrap();
}

#[sqlx::test]
async fn a_notice_starts_a_fresh_poll_interval_for_a_busy_reader(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: EVERY * 2,
        highest_code: WORLD,
        full_worlds: FullWorlds::Unavailable,
    };
    let store = Arc::new(Store::new(database.clone()));
    let reader = tokio::spawn(keep_current(store, EVERY, rules, Arc::new(sender), stop.clone()));
    next_list(&mut receiver, 1).await;
    database
        .renew_world(
            storage::WorldId::new(0),
            run,
            storage::Presence::new(100, true),
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    next_list(&mut receiver, 100).await;
    pause();
    advance(Duration::from_secs(50)).await;
    resume();
    let mut lock = block_the_worlds_table(&pool).await;
    sqlx::query("NOTIFY mu_worlds").execute(&pool).await.unwrap();
    wait_for_reader(&mut lock).await;
    receiver.borrow_and_update();
    pause();
    advance(Duration::from_secs(12)).await;
    resume();
    assert!(timeout(Duration::from_millis(100), receiver.changed()).await.is_err());
    stop.cancel();
    reader.await.unwrap();
}

#[sqlx::test]
async fn renewing_an_expired_heartbeat_reopens_the_list_before_the_next_poll(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 1).await;
    let (sender, mut receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let stop = CancellationToken::new();
    let rules = ListingRules {
        seen_within: Duration::from_secs(30),
        highest_code: WORLD,
        full_worlds: FullWorlds::Unavailable,
    };
    let reader = tokio::spawn(keep_current(
        Arc::new(Store::new(database.clone())),
        EVERY,
        rules,
        Arc::new(sender),
        stop.clone(),
    ));
    next_list(&mut receiver, 1).await;
    super::program::renew_world_0(&database, run, false).await;
    next_list(&mut receiver, 128).await;
    super::program::renew_world_0(&database, run, true).await;
    next_list(&mut receiver, 1).await;
    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '31 seconds' WHERE id = 0")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("NOTIFY mu_worlds").execute(&pool).await.unwrap();
    next_list(&mut receiver, 128).await;
    super::program::renew_world_0(&database, run, true).await;
    let current = next_list(&mut receiver, 1).await;
    assert!(matches!(current.select(WORLD), Selection::Address { .. }));
    stop.cancel();
    reader.await.unwrap();
}

#[sqlx::test]
async fn population_changes_without_a_capacity_crossing_wait_for_the_poll(pool: PgPool) {
    let (database, run) = announce_world_0(&pool, 2).await;
    let mut listener = database.listen_for_world_changes().await.unwrap();
    super::program::renew_world_0(&database, run, true).await;
    assert!(
        timeout(Duration::from_millis(100), listener.next_change())
            .await
            .is_err()
    );
    super::program::renew_world_0(&database, run, false).await;
    assert!(timeout(WAIT, listener.next_change()).await.unwrap().unwrap().is_some());
}

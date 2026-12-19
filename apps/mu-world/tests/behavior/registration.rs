use std::time::Duration;

use mu_world::registry::{Outcome, Presence, Registration, Registry, RegistrySettings};
use sqlx::PgPool;
use storage::{Database, NewAccount, Opening, StorageError, WorldAnnouncement, WorldId};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use crate::support::{WORLD, announcement, database_of, live_world, world_0};

const SETTINGS: RegistrySettings = RegistrySettings {
    renew_every: Duration::from_millis(100),
    takeover_after: Duration::from_secs(1),
};
const LIMIT: Duration = Duration::from_secs(10);

struct Running {
    task: JoinHandle<Outcome>,
    shutdown: CancellationToken,
    registration: watch::Receiver<Registration>,
}

fn start(database: &Database, presence: Presence) -> Running {
    start_with_settings(database, presence, SETTINGS).0
}

fn start_with_settings(
    database: &Database,
    presence: Presence,
    settings: RegistrySettings,
) -> (Running, watch::Sender<Presence>) {
    let shutdown = CancellationToken::new();
    let (registration, seen) = watch::channel(Registration::Waiting);
    let (reported, presence) = watch::channel(presence);
    let registry = Registry {
        database: database.clone(),
        world: announcement("Mine"),
        settings,
        presence,
        registration,
    };
    let running = Running {
        task: tokio::spawn(registry.run(shutdown.clone())),
        shutdown,
        registration: seen,
    };
    (running, reported)
}

async fn wait_for(running: &mut Running, wanted: Registration) {
    tokio::time::timeout(LIMIT, running.registration.wait_for(|now| *now == wanted))
        .await
        .unwrap_or_else(|_| panic!("the registration never became {wanted:?}"))
        .expect("the registry is alive");
}

async fn open_session(database: &Database, name: &str, world: WorldId) {
    let NewAccount::Created(account) = database
        .create_account(name, "$argon2id$test", "$argon2id$test")
        .await
        .expect("create account")
    else {
        panic!("an unused account name");
    };
    assert!(matches!(
        database.open_session(account, world).await.expect("open session"),
        Opening::Opened(_)
    ));
}

async fn session_count(pool: &PgPool, world: WorldId) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM account_sessions WHERE world_id = $1")
        .bind(world.number())
        .fetch_one(pool)
        .await
        .expect("count sessions")
}

#[sqlx::test]
async fn registration_waits_for_stale_sessions_to_be_cleared(pool: PgPool) {
    let database = database_of(&pool).await;
    let old = live_world(&database, "Old", SETTINGS.takeover_after).await;
    let other = WorldAnnouncement {
        id: WorldId::new(1),
        ..announcement("Other")
    };
    database
        .announce_world(&other, SETTINGS.takeover_after)
        .await
        .expect("announce the other world");
    open_session(&database, "OldPlayer", WORLD).await;
    open_session(&database, "Other", other.id).await;
    database.retire_world(WORLD, old).await.expect("old world stops");

    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;

    assert_eq!(session_count(&pool, WORLD).await, 0);
    assert_eq!(session_count(&pool, other.id).await, 1);
}

#[sqlx::test]
async fn registration_waits_for_ground_cleanup(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut lock = pool.begin().await.expect("start lock");
    sqlx::query("LOCK TABLE items IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .expect("block ground cleanup");
    let mut running = start(&database, Presence::CLOSED);
    wait_for_presence(&database, 0, false).await;
    assert!(
        tokio::time::timeout(
            Duration::from_millis(300),
            running
                .registration
                .wait_for(|state| { *state == Registration::Registered })
        )
        .await
        .is_err()
    );
    lock.commit().await.expect("unblock ground cleanup");
    wait_for(&mut running, Registration::Registered).await;
    running.shutdown.cancel();
    assert_eq!(running.task.await.unwrap(), Outcome::Stopped);
}

#[sqlx::test]
async fn restart_clears_only_previous_ground_on_the_restarting_world(pool: PgPool) {
    let database = database_of(&pool).await;
    let old = live_world(&database, "Old", SETTINGS.takeover_after).await;
    let other = WorldAnnouncement {
        id: WorldId::new(1),
        ..announcement("Other")
    };
    database.announce_world(&other, SETTINGS.takeover_after).await.unwrap();
    crate::world::seed(&pool, "Player", "Knight", crate::world::OPEN_CELL).await;
    sqlx::query("INSERT INTO items (location, ground_world_id, ground_run_id, ground_map, ground_x, ground_y, definition, level, durability) SELECT 'ground', id, run_id, 0, 10, 10, 'kris', 0, 20 FROM worlds").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name='Knight'").execute(&pool).await.unwrap();
    database.retire_world(WORLD, old).await.unwrap();
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;
    let remaining: Vec<(String, Option<i16>)> =
        sqlx::query_as("SELECT location, ground_world_id FROM items ORDER BY location")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(remaining, [("ground".into(), Some(1)), ("inventory".into(), None)]);
    let cleanup: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM item_history_entries WHERE kind='destroyed' AND from_ground_world_id=0",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(cleanup, 1);
    running.shutdown.cancel();
    assert_eq!(running.task.await.unwrap(), Outcome::Stopped);
}

#[sqlx::test]
async fn the_world_stays_closed_when_ground_cleanup_fails(pool: PgPool) {
    let database = database_of(&pool).await;
    sqlx::query("ALTER TABLE items RENAME TO unavailable_items")
        .execute(&pool)
        .await
        .expect("ground cleanup fails");
    let running = start(&database, Presence::new(0, true));
    let outcome = tokio::time::timeout(LIMIT, running.task)
        .await
        .expect("the registry stops")
        .expect("the registry ends");
    assert!(matches!(outcome, Outcome::Refused(StorageError::Failed(error)) if error.contains("clear_ground_of")));
    assert_eq!(*running.registration.borrow(), Registration::Refused);
    let listed = world_0(&database).await.expect("world row");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

#[sqlx::test]
async fn the_world_stays_closed_when_startup_session_cleanup_fails(pool: PgPool) {
    let database = database_of(&pool).await;
    sqlx::query("ALTER TABLE account_sessions RENAME TO unavailable_sessions")
        .execute(&pool)
        .await
        .expect("session cleanup fails");

    let running = start(
        &database,
        Presence {
            player_count: 0,
            is_accepting_players: true,
        },
    );
    let outcome = tokio::time::timeout(LIMIT, running.task)
        .await
        .expect("the registry stops after a cleanup failure")
        .expect("the registry ends");

    assert!(matches!(outcome, Outcome::Refused(StorageError::Failed(error)) if error.contains("clear_sessions_of")));
    assert_eq!(*running.registration.borrow(), Registration::Refused);
    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

#[sqlx::test]
async fn a_stopping_world_clears_its_open_sessions(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;
    open_session(&database, "Player", WORLD).await;

    running.shutdown.cancel();
    assert_eq!(running.task.await.expect("the registry ends"), Outcome::Stopped);

    assert_eq!(session_count(&pool, WORLD).await, 0);
}

#[sqlx::test]
async fn a_stopping_world_retires_even_when_session_cleanup_fails(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;
    open_session(&database, "Player", WORLD).await;
    sqlx::query("ALTER TABLE account_sessions RENAME TO unavailable_sessions")
        .execute(&pool)
        .await
        .expect("session cleanup fails");

    running.shutdown.cancel();
    let outcome = running.task.await.expect("the registry ends");

    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
    assert_eq!(*running.registration.borrow(), Registration::Retired);
    assert!(
        matches!(outcome, Outcome::CleanupFailed(StorageError::Failed(error)) if error.contains("clear_sessions_of"))
    );
}

#[sqlx::test]
async fn a_stopping_world_clears_sessions_even_when_retirement_fails(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;
    open_session(&database, "Player", WORLD).await;
    sqlx::query("ALTER TABLE worlds ADD CONSTRAINT refuse_retirement CHECK (last_seen_at IS NOT NULL) NOT VALID")
        .execute(&pool)
        .await
        .expect("retirement fails");

    running.shutdown.cancel();
    let outcome = running.task.await.expect("the registry ends");

    assert_eq!(session_count(&pool, WORLD).await, 0);
    assert_eq!(*running.registration.borrow(), Registration::Refused);
    assert!(matches!(outcome, Outcome::CleanupFailed(StorageError::Failed(error)) if error.contains("retire_world")));
}

#[sqlx::test]
async fn a_stopping_world_closes_the_listing_before_blocked_session_cleanup(pool: PgPool) {
    let database = database_of(&pool).await;
    let settings = RegistrySettings {
        renew_every: LIMIT * 3,
        takeover_after: LIMIT * 4,
    };
    let (mut running, presence) = start_with_settings(&database, Presence::CLOSED, settings);
    wait_for(&mut running, Registration::Registered).await;
    presence.send_replace(Presence {
        player_count: 1,
        is_accepting_players: true,
    });
    wait_for_presence(&database, 1, true).await;
    let mut lock = pool.begin().await.expect("start the lock transaction");
    sqlx::query("LOCK TABLE account_sessions IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .expect("block session cleanup");

    running.shutdown.cancel();
    wait_for_presence(&database, 0, false).await;

    assert!(!running.task.is_finished());
    assert!(world_0(&database).await.unwrap().seconds_since_seen.is_some());
    lock.commit().await.expect("unblock session cleanup");
    assert_eq!(running.task.await.expect("the registry ends"), Outcome::Stopped);
}

#[sqlx::test]
async fn a_world_cancelled_during_preparation_can_still_retire(pool: PgPool) {
    let database = database_of(&pool).await;
    sqlx::query(
        "ALTER TABLE worlds ALTER COLUMN player_count SET DEFAULT 1,
         ADD CONSTRAINT refuse_renewals CHECK (player_count <> 0 OR last_seen_at IS NULL)",
    )
    .execute(&pool)
    .await
    .expect("the database refuses renewal while still allowing announcements and retirement");
    let mut lock = pool.begin().await.expect("start the lock transaction");
    sqlx::query("LOCK TABLE account_sessions IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .expect("block startup session cleanup");
    let running = start(&database, Presence::CLOSED);
    wait_for_presence(&database, 1, false).await;

    running.shutdown.cancel();
    lock.commit().await.expect("unblock session cleanup");
    let outcome = running.task.await.expect("the registry ends");

    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(*running.registration.borrow(), Registration::Retired);
}

#[sqlx::test]
async fn a_stale_world_shutting_down_keeps_its_replacements_sessions(pool: PgPool) {
    let database = database_of(&pool).await;
    let settings = RegistrySettings {
        renew_every: LIMIT * 2,
        takeover_after: LIMIT * 3,
    };
    let (mut running, _presence) = start_with_settings(&database, Presence::CLOSED, settings);
    wait_for(&mut running, Registration::Registered).await;

    sqlx::query("UPDATE worlds SET last_seen_at = now() - interval '1 hour'")
        .execute(&pool)
        .await
        .expect("the first run's lease expires");
    let replacement = live_world(&database, "Other", settings.takeover_after).await;
    open_session(&database, "Player", WORLD).await;

    running.shutdown.cancel();
    assert_eq!(running.task.await.expect("the registry ends"), Outcome::Replaced);
    assert_eq!(*running.registration.borrow(), Registration::Replaced);

    assert_eq!(session_count(&pool, WORLD).await, 1);
    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!(listed.name, "Other");
    assert!(listed.seconds_since_seen.is_some());
    assert_eq!(
        database
            .renew_world(WORLD, replacement, Presence::new(1, true), SETTINGS.takeover_after)
            .await
            .expect("renew"),
        storage::Renewal::Renewed
    );
}

#[sqlx::test]
async fn presence_changes_reach_the_list_before_the_next_scheduled_renewal(pool: PgPool) {
    let database = database_of(&pool).await;
    let settings = RegistrySettings {
        renew_every: LIMIT * 3,
        takeover_after: LIMIT * 4,
    };
    let (mut running, presence) = start_with_settings(&database, Presence::CLOSED, settings);
    wait_for(&mut running, Registration::Registered).await;

    presence.send_replace(Presence {
        player_count: 7,
        is_accepting_players: true,
    });
    wait_for_presence(&database, 7, true).await;

    presence.send_replace(Presence {
        player_count: 7,
        is_accepting_players: false,
    });
    wait_for_presence(&database, 7, false).await;
}

async fn wait_for_presence(database: &Database, players: u32, accepting: bool) {
    tokio::time::timeout(LIMIT, async {
        loop {
            let listed = world_0(database).await;
            if listed.is_some_and(|world| (world.player_count, world.is_accepting_players) == (players, accepting)) {
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("presence reaches the list before the next scheduled renewal");
}

#[sqlx::test]
async fn a_world_that_starts_is_listed_empty_and_closed_until_it_takes_players(pool: PgPool) {
    let database = database_of(&pool).await;

    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;
    sleep(SETTINGS.renew_every * 3).await;

    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!(
        (listed.name.as_str(), listed.player_count, listed.is_accepting_players),
        ("Mine", 0, false)
    );
    assert!(listed.seconds_since_seen.is_some_and(|seconds| seconds <= 1));
}

#[sqlx::test]
async fn the_renewals_carry_the_players_the_world_reports(pool: PgPool) {
    let database = database_of(&pool).await;

    let mut running = start(
        &database,
        Presence {
            player_count: 7,
            is_accepting_players: true,
        },
    );
    wait_for(&mut running, Registration::Registered).await;
    sleep(SETTINGS.renew_every * 3).await;

    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!((listed.player_count, listed.is_accepting_players), (7, true));
}

#[sqlx::test]
async fn a_world_that_stops_leaves_the_table_closed_at_once(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;

    running.shutdown.cancel();
    let outcome = running.task.await.expect("the registry ends");

    let listed = world_0(&database).await.expect("the row stays");
    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!((listed.seconds_since_seen, listed.is_accepting_players), (None, false));
}

#[sqlx::test]
async fn a_second_world_waits_for_the_live_one_and_does_not_stop_it(pool: PgPool) {
    let database = database_of(&pool).await;
    let first = live_world(&database, "First", SETTINGS.takeover_after).await;
    let mut second = start(&database, Presence::CLOSED);
    wait_for(&mut second, Registration::Waiting).await;
    // The first renews like a live world, for longer than the second would wait.
    let started = Instant::now();
    while started.elapsed() < SETTINGS.takeover_after * 2 {
        database
            .renew_world(WORLD, first, Presence::new(3, true), SETTINGS.takeover_after)
            .await
            .expect("renew");
        sleep(SETTINGS.renew_every).await;
    }

    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!(*second.registration.borrow(), Registration::Waiting);
    assert_eq!((listed.name.as_str(), listed.player_count), ("First", 3));
}

#[sqlx::test]
async fn a_second_world_takes_the_number_when_the_first_goes_quiet(pool: PgPool) {
    let database = database_of(&pool).await;
    let first = live_world(&database, "First", SETTINGS.takeover_after).await;

    let mut second = start(&database, Presence::CLOSED);
    wait_for(&mut second, Registration::Registered).await;

    let listed = world_0(&database).await.expect("the world is in the table");
    assert_eq!(listed.name, "Mine");
    let old = database
        .renew_world(WORLD, first, Presence::new(1, true), SETTINGS.takeover_after)
        .await
        .expect("renew");
    assert_eq!(old, storage::Renewal::Replaced);
}

#[sqlx::test]
async fn a_second_world_takes_the_number_at_once_when_the_first_retired(pool: PgPool) {
    let database = database_of(&pool).await;
    let first = live_world(&database, "First", SETTINGS.takeover_after).await;
    database.retire_world(WORLD, first).await.expect("retire");

    let started = Instant::now();
    let mut second = start(&database, Presence::CLOSED);
    wait_for(&mut second, Registration::Registered).await;

    assert!(started.elapsed() < SETTINGS.takeover_after, "{:?}", started.elapsed());
}

#[sqlx::test]
async fn a_world_that_another_one_took_stops(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;

    sqlx::query("UPDATE worlds SET run_id = gen_random_uuid()")
        .execute(&pool)
        .await
        .expect("another run takes the world");
    let outcome = tokio::time::timeout(LIMIT, running.task)
        .await
        .expect("it stops")
        .expect("the registry ends");

    assert_eq!(outcome, Outcome::Replaced);
    assert_eq!(*running.registration.borrow(), Registration::Replaced);
}

#[sqlx::test]
async fn stopping_while_it_waits_does_not_touch_the_live_world(pool: PgPool) {
    let database = database_of(&pool).await;
    let first = live_world(&database, "First", Duration::from_secs(60)).await;
    let mut second = start(&database, Presence::CLOSED);
    wait_for(&mut second, Registration::Waiting).await;

    second.shutdown.cancel();
    let outcome = second.task.await.expect("the registry ends");

    assert_eq!(outcome, Outcome::Stopped);
    assert_eq!(
        database
            .renew_world(WORLD, first, Presence::new(0, false), SETTINGS.takeover_after)
            .await
            .expect("renew"),
        storage::Renewal::Renewed
    );
}

/// A constraint that only new rows must meet, so every renewal from now on breaks it.
async fn refuse_renewals(pool: &PgPool) {
    sqlx::query("ALTER TABLE worlds ADD CONSTRAINT refuse_renewals CHECK (last_seen_at IS NULL) NOT VALID")
        .execute(pool)
        .await
        .expect("the database refuses renewals");
}

async fn accept_renewals(pool: &PgPool) {
    sqlx::query("ALTER TABLE worlds DROP CONSTRAINT refuse_renewals")
        .execute(pool)
        .await
        .expect("the database accepts renewals again");
}

#[sqlx::test]
async fn a_world_whose_name_another_number_uses_stops_with_the_refusal(pool: PgPool) {
    let database = database_of(&pool).await;
    let other = WorldAnnouncement {
        id: WorldId::new(1),
        ..announcement("Mine")
    };
    database
        .announce_world(&other, SETTINGS.takeover_after)
        .await
        .expect("world 1 takes the name");
    let running = start(&database, Presence::CLOSED);

    let outcome = tokio::time::timeout(LIMIT, running.task)
        .await
        .expect("it stops")
        .expect("the registry ends");

    assert!(
        matches!(outcome, Outcome::Refused(StorageError::Failed(_))),
        "{outcome:?}"
    );
    assert_eq!(*running.registration.borrow(), Registration::Refused);
}

#[sqlx::test]
async fn a_refused_renewal_shows_refused_and_the_world_keeps_trying(pool: PgPool) {
    let database = database_of(&pool).await;
    let mut running = start(&database, Presence::CLOSED);
    wait_for(&mut running, Registration::Registered).await;

    refuse_renewals(&pool).await;
    wait_for(&mut running, Registration::Refused).await;
    accept_renewals(&pool).await;
    wait_for(&mut running, Registration::Registered).await;

    assert!(!running.task.is_finished());
}

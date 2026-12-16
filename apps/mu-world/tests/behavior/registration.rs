use std::time::Duration;

use mu_world::registry::{Outcome, Presence, Registration, Registry, RegistrySettings};
use sqlx::PgPool;
use storage::{Database, StorageError, WorldAnnouncement, WorldId};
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
    let shutdown = CancellationToken::new();
    let (registration, seen) = watch::channel(Registration::Waiting);
    let (_, presence) = watch::channel(presence);
    let registry = Registry {
        database: database.clone(),
        world: announcement("Mine"),
        settings: SETTINGS,
        presence,
        registration,
    };
    Running {
        task: tokio::spawn(registry.run(shutdown.clone())),
        shutdown,
        registration: seen,
    }
}

async fn wait_for(running: &mut Running, wanted: Registration) {
    tokio::time::timeout(LIMIT, running.registration.wait_for(|now| *now == wanted))
        .await
        .unwrap_or_else(|_| panic!("the registration never became {wanted:?}"))
        .expect("the registry is alive");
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
        database.renew_world(WORLD, first, 3, true).await.expect("renew");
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
    let old = database.renew_world(WORLD, first, 1, true).await.expect("renew");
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
        database.renew_world(WORLD, first, 0, false).await.expect("renew"),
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

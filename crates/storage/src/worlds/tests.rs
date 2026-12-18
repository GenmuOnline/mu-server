use sqlx::PgPool;

use super::*;

const TAKEOVER_AFTER: Duration = Duration::from_secs(30);

async fn start(database: &Database, world: &WorldAnnouncement) -> RunId {
    match database.announce_world(world, TAKEOVER_AFTER).await.unwrap() {
        Announcement::Started(run) => run,
        Announcement::Occupied { retry_after } => panic!("the world is taken for {retry_after:?} more"),
    }
}

fn announcement(number: i16, max_players: u32) -> WorldAnnouncement {
    WorldAnnouncement {
        id: WorldId::new(number),
        name: format!("World {number}"),
        address: "192.0.2.10".to_owned(),
        port: 55901,
        max_players,
        is_listed: true,
    }
}

#[sqlx::test]
async fn a_world_that_renews_is_listed_with_its_players(pool: PgPool) {
    let database = Database { pool };
    let run = start(&database, &announcement(0, 200)).await;

    let renewal = database
        .renew_world(WorldId::new(0), run, Presence::new(50, true), TAKEOVER_AFTER)
        .await
        .unwrap();
    let listed = database.list_worlds().await.unwrap().worlds;

    assert_eq!(renewal, Renewal::Renewed);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (
            listed[0].player_count,
            listed[0].max_players,
            listed[0].is_accepting_players
        ),
        (50, 200, true)
    );
    assert_eq!(listed[0].seconds_since_seen, Some(0));
}

#[sqlx::test]
async fn a_world_that_has_just_announced_does_not_accept_players_yet(pool: PgPool) {
    let database = Database { pool };
    start(&database, &announcement(0, 200)).await;

    let listed = database.list_worlds().await.unwrap().worlds;

    assert!(!listed[0].is_accepting_players);
}

#[sqlx::test]
async fn a_second_run_does_not_take_a_world_that_just_renewed(pool: PgPool) {
    let database = Database { pool };
    let first = start(&database, &announcement(0, 200)).await;
    database
        .renew_world(WorldId::new(0), first, Presence::new(7, true), TAKEOVER_AFTER)
        .await
        .unwrap();

    let second = database
        .announce_world(&announcement(0, 300), TAKEOVER_AFTER)
        .await
        .unwrap();

    let Announcement::Occupied { retry_after } = second else {
        panic!("the world was taken: {second:?}")
    };
    assert!(
        retry_after > Duration::from_secs(28) && retry_after <= TAKEOVER_AFTER,
        "{retry_after:?}"
    );
    assert_eq!(
        database
            .renew_world(WorldId::new(0), first, Presence::new(8, true), TAKEOVER_AFTER)
            .await
            .unwrap(),
        Renewal::Renewed
    );
    let listed = database.list_worlds().await.unwrap().worlds;
    assert_eq!((listed[0].player_count, listed[0].max_players), (8, 200));
}

#[sqlx::test]
async fn a_second_run_takes_a_world_that_stopped_renewing(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    let first = start(&database, &announcement(0, 200)).await;
    sqlx::query!("UPDATE worlds SET last_seen_at = now() - interval '31 seconds'")
        .execute(&pool)
        .await
        .unwrap();

    let second = start(&database, &announcement(0, 300)).await;

    let old = database
        .renew_world(WorldId::new(0), first, Presence::new(1, true), TAKEOVER_AFTER)
        .await
        .unwrap();
    let current = database
        .renew_world(WorldId::new(0), second, Presence::new(2, true), TAKEOVER_AFTER)
        .await
        .unwrap();
    assert_eq!((old, current), (Renewal::Replaced, Renewal::Renewed));
    let listed = database.list_worlds().await.unwrap().worlds;
    assert_eq!((listed[0].player_count, listed[0].max_players), (2, 300));
}

#[sqlx::test]
async fn a_second_run_takes_at_once_a_world_that_retired(pool: PgPool) {
    let database = Database { pool };
    let first = start(&database, &announcement(0, 200)).await;
    database.retire_world(WorldId::new(0), first).await.unwrap();

    let second = start(&database, &announcement(0, 300)).await;

    assert_eq!(
        database
            .renew_world(WorldId::new(0), second, Presence::new(0, false), TAKEOVER_AFTER)
            .await
            .unwrap(),
        Renewal::Renewed
    );
}

#[sqlx::test]
async fn a_world_with_another_number_is_never_in_the_way(pool: PgPool) {
    let database = Database { pool };
    start(&database, &announcement(0, 200)).await;

    start(&database, &announcement(1, 200)).await;
}

#[sqlx::test]
async fn the_wait_is_zero_when_the_other_run_retired_after_the_refusal(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    let first = start(&database, &announcement(0, 200)).await;
    let refused = database
        .announce_world(&announcement(0, 200), TAKEOVER_AFTER)
        .await
        .unwrap();
    database.retire_world(WorldId::new(0), first).await.unwrap();

    assert!(matches!(refused, Announcement::Occupied { .. }));
    assert_eq!(
        database.time_until_free(WorldId::new(0), TAKEOVER_AFTER).await.unwrap(),
        Duration::ZERO
    );
}

#[sqlx::test]
async fn a_world_that_does_not_renew_shows_how_long_ago(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    start(&database, &announcement(0, 200)).await;
    sqlx::query!("UPDATE worlds SET last_seen_at = now() - interval '31 seconds'")
        .execute(&pool)
        .await
        .unwrap();

    let listed = database.list_worlds().await.unwrap().worlds;

    assert_eq!(listed[0].seconds_since_seen, Some(31));
}

#[sqlx::test]
async fn a_world_that_leaves_is_not_seen_and_accepts_nobody(pool: PgPool) {
    let database = Database { pool };
    let run = start(&database, &announcement(0, 200)).await;
    database
        .renew_world(WorldId::new(0), run, Presence::new(10, true), TAKEOVER_AFTER)
        .await
        .unwrap();

    database.retire_world(WorldId::new(0), run).await.unwrap();

    let listed = database.list_worlds().await.unwrap().worlds;
    assert_eq!(
        (
            listed[0].seconds_since_seen,
            listed[0].is_accepting_players,
            listed[0].player_count
        ),
        (None, false, 0)
    );
}

#[sqlx::test]
async fn an_old_run_cannot_retire_the_world_of_the_new_one(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    let first = start(&database, &announcement(0, 200)).await;
    sqlx::query!("UPDATE worlds SET last_seen_at = now() - interval '31 seconds'")
        .execute(&pool)
        .await
        .unwrap();
    let second = start(&database, &announcement(0, 200)).await;
    database
        .renew_world(WorldId::new(0), second, Presence::new(5, true), TAKEOVER_AFTER)
        .await
        .unwrap();

    database.retire_world(WorldId::new(0), first).await.unwrap();

    assert!(database.list_worlds().await.unwrap().worlds[0].is_accepting_players);
}

#[sqlx::test]
async fn the_worlds_come_in_order(pool: PgPool) {
    let database = Database { pool };
    start(&database, &announcement(2, 10)).await;
    start(&database, &announcement(0, 10)).await;

    let numbers: Vec<i16> = database
        .list_worlds()
        .await
        .unwrap()
        .worlds
        .iter()
        .map(|world| world.id.number())
        .collect();

    assert_eq!(numbers, [0, 2]);
}

#[sqlx::test]
async fn the_database_refuses_an_address_the_client_cannot_read(pool: PgPool) {
    let database = Database { pool };
    let world = WorldAnnouncement {
        address: "192.0.2.100.200.30".to_owned(),
        ..announcement(0, 10)
    };

    let refused = database.announce_world(&world, TAKEOVER_AFTER).await;

    assert!(matches!(refused, Err(StorageError::Failed(_))), "{refused:?}");
}

/// Only SQL written by hand leaves such a time: the programs always write `now()` or NULL.
async fn set_last_seen_at(pool: &PgPool, number: i16, time: &str) {
    sqlx::query!(
        "UPDATE worlds SET last_seen_at = $2::text::timestamptz WHERE id = $1",
        number,
        time
    )
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test]
async fn a_world_seen_at_an_infinite_time_is_left_out_and_named(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    for number in 0..3 {
        start(&database, &announcement(number, 10)).await;
    }
    set_last_seen_at(&pool, 1, "infinity").await;
    set_last_seen_at(&pool, 2, "-infinity").await;

    let list = database.list_worlds().await.unwrap();

    let listed: Vec<i16> = list.worlds.iter().map(|world| world.id.number()).collect();
    assert_eq!(listed, [0]);
    assert_eq!(
        list.unreadable,
        [1, 2].map(|number| UnreadableWorld {
            id: WorldId::new(number),
            problem: RowProblem::SeenAtNotFinite,
        })
    );
}

#[sqlx::test]
async fn a_second_run_takes_a_world_seen_at_an_infinite_time(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    start(&database, &announcement(0, 10)).await;
    set_last_seen_at(&pool, 0, "infinity").await;

    let second = database.announce_world(&announcement(0, 10), TAKEOVER_AFTER).await;

    assert!(matches!(second, Ok(Announcement::Started(_))), "{second:?}");
}

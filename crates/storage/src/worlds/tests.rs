use sqlx::PgPool;

use super::*;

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
    let run = database.announce_world(&announcement(0, 200)).await.unwrap();

    let renewal = database.renew_world(WorldId::new(0), run, 50, true).await.unwrap();
    let listed = database.list_worlds().await.unwrap();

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
    database.announce_world(&announcement(0, 200)).await.unwrap();

    let listed = database.list_worlds().await.unwrap();

    assert!(!listed[0].is_accepting_players);
}

#[sqlx::test]
async fn a_second_run_of_a_world_replaces_the_first(pool: PgPool) {
    let database = Database { pool };
    let first = database.announce_world(&announcement(0, 200)).await.unwrap();
    let second = database.announce_world(&announcement(0, 300)).await.unwrap();

    let old = database.renew_world(WorldId::new(0), first, 1, true).await.unwrap();
    let current = database.renew_world(WorldId::new(0), second, 2, true).await.unwrap();

    assert_eq!((old, current), (Renewal::Replaced, Renewal::Renewed));
    let listed = database.list_worlds().await.unwrap();
    assert_eq!((listed[0].player_count, listed[0].max_players), (2, 300));
}

#[sqlx::test]
async fn a_world_that_does_not_renew_shows_how_long_ago(pool: PgPool) {
    let database = Database { pool: pool.clone() };
    database.announce_world(&announcement(0, 200)).await.unwrap();
    sqlx::query!("UPDATE worlds SET last_seen_at = now() - interval '31 seconds'")
        .execute(&pool)
        .await
        .unwrap();

    let listed = database.list_worlds().await.unwrap();

    assert_eq!(listed[0].seconds_since_seen, Some(31));
}

#[sqlx::test]
async fn a_world_that_leaves_is_not_seen_and_accepts_nobody(pool: PgPool) {
    let database = Database { pool };
    let run = database.announce_world(&announcement(0, 200)).await.unwrap();
    database.renew_world(WorldId::new(0), run, 10, true).await.unwrap();

    database.retire_world(WorldId::new(0), run).await.unwrap();

    let listed = database.list_worlds().await.unwrap();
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
    let database = Database { pool };
    let first = database.announce_world(&announcement(0, 200)).await.unwrap();
    let second = database.announce_world(&announcement(0, 200)).await.unwrap();
    database.renew_world(WorldId::new(0), second, 5, true).await.unwrap();

    database.retire_world(WorldId::new(0), first).await.unwrap();

    assert!(database.list_worlds().await.unwrap()[0].is_accepting_players);
}

#[sqlx::test]
async fn the_worlds_come_in_order(pool: PgPool) {
    let database = Database { pool };
    database.announce_world(&announcement(2, 10)).await.unwrap();
    database.announce_world(&announcement(0, 10)).await.unwrap();

    let numbers: Vec<i16> = database
        .list_worlds()
        .await
        .unwrap()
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

    let refused = database.announce_world(&world).await;

    assert!(matches!(refused, Err(StorageError::Failed(_))), "{refused:?}");
}

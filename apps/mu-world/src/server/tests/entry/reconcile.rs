use std::time::Duration;

use protocol::Packet;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use tokio::time::timeout;

use super::reentry::{enter, reservation, select_knight, walk_east};
use super::wire::Wire;
use super::{
    Presence, Server, Simulation, WAIT, example, login, receive, send, start, start_with_admission, start_with_config,
};
use crate::config::Config;

async fn checkpoint(pool: &PgPool) -> Result<(i16, i64), sqlx::Error> {
    sqlx::query_as("SELECT position_x, save_version FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

async fn session_count(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT COUNT(*) FROM account_sessions")
        .fetch_one(pool)
        .await
}

async fn lock_session(pool: &PgPool, name: &str) -> Result<(Transaction<'static, Postgres>, i32), sqlx::Error> {
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar(
        "SELECT pg_backend_pid() FROM account_sessions JOIN characters ON characters.id = character_id
         WHERE name = $1 FOR UPDATE OF account_sessions",
    )
    .bind(name)
    .fetch_one(&mut *lock)
    .await?;
    Ok((lock, blocker))
}

pub(super) async fn wait_for_session_lock(pool: &PgPool, blocker: i32) {
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted AND $1 = ANY(pg_blocking_pids(pid)))",
        )
        .bind(blocker)
        .fetch_one(pool)
        .await
        .unwrap_or_else(|error| panic!("cannot inspect the session lock: {error}"))
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the position check never waited for the selected session"));
}

async fn enter_pair(
    pool: &PgPool,
    mut config: Config,
) -> Result<(Server, Simulation, Wire, Wire), Box<dyn std::error::Error>> {
    config.world.max_players = 2.try_into()?;
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry).await?;
    let (first, _) = enter(address).await?;
    let second = enter_second(address).await?;
    Ok((server, simulation, first, second))
}

async fn enter_second(address: std::net::SocketAddr) -> Result<Wire, protocol::PacketError> {
    let mut second = login(address, "Other", 1).await;
    send(&mut second, Packet::short(0xf3, b"\x01Second\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    send(&mut second, Packet::short(0xf3, b"\x03Second\0\0\0\0")?).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut second).await.as_bytes()[3..5], &[0xf3, 0x10]);
    Ok(second)
}

#[sqlx::test]
async fn queued_final_saves_get_their_own_database_deadline(pool: PgPool) {
    let mut config = example().unwrap();
    config.database.connections = 1.try_into().unwrap();
    config.database.acquire_seconds = 30.try_into().unwrap();
    let (server, simulation, _first, _second) = enter_pair(&pool, config).await.unwrap();
    let mut first = lock_session(&pool, "Knight").await.unwrap();
    let mut second = lock_session(&pool, "Second").await.unwrap();
    let stopped = server.stop(Duration::from_secs(60));
    let (result, ()) = tokio::join!(timeout(Duration::from_secs(41), stopped), async {
        tokio::select! {
            () = wait_for_session_lock(&pool, first.1) => {},
            () = wait_for_session_lock(&pool, second.1) => std::mem::swap(&mut first, &mut second),
        }
        // Each query needs less than 30 seconds, but together they take longer.
        super::periodic::jump(18).await;
        first.0.commit().await.unwrap();
        wait_for_session_lock(&pool, second.1).await;
        super::periodic::jump(18).await;
        second.0.commit().await.unwrap();
    });
    result.expect("waiting behind another save must not cause a retry");
    let versions: Vec<i64> = sqlx::query_scalar("SELECT save_version FROM characters")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(versions, [1, 1]);
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn an_exit_that_started_after_its_check_keeps_admission_closed(pool: PgPool) {
    let mut config = example().unwrap();
    config.presence.reconnect_seconds = 1.try_into().unwrap();
    config.presence.safe_zone_seconds = 1.try_into().unwrap();
    config.database.acquire_seconds = 30.try_into().unwrap();
    let (server, simulation, first, second) = enter_pair(&pool, config).await.unwrap();
    let (first_lock, first_blocker) = lock_session(&pool, "Knight").await.unwrap();
    let (second_lock, second_blocker) = lock_session(&pool, "Second").await.unwrap();
    let mut exiting = (first, "Knight", first_lock, first_blocker);
    let mut remaining = (second, "Second", second_lock, second_blocker);

    let (ready, (exit, other)) = tokio::join!(server.presence.reconcile_positions(), async {
        // The accounts have no fixed iteration order.
        tokio::select! {
            () = wait_for_session_lock(&pool, exiting.3) => {},
            () = wait_for_session_lock(&pool, remaining.3) => std::mem::swap(&mut exiting, &mut remaining),
        }
        exiting.2.commit().await.unwrap();
        wait_for_session_lock(&pool, remaining.3).await;
        let (exit, blocker) = lock_session(&pool, exiting.1).await.unwrap();
        drop(exiting.0);
        wait_for_session_lock(&pool, blocker).await;
        remaining.2.commit().await.unwrap();
        (exit, remaining.0)
    });
    assert!(!ready);
    exit.commit().await.unwrap();
    drop(other);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_player_can_walk_while_recovery_waits_for_the_session(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    let (lock, blocker) = lock_session(&pool, "Knight").await.unwrap();
    let (ready, ()) = tokio::join!(server.presence.reconcile_positions(), async {
        wait_for_session_lock(&pool, blocker).await;
        walk_east(&mut client).await.unwrap();
        lock.commit().await.unwrap();
    });
    assert!(ready);
    assert!(server.presence.reconcile_positions().await);
    assert_eq!(checkpoint(&pool).await.unwrap(), (134, 1));
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_pending_exit_prevents_reopening_and_commits_only_its_final_position(pool: PgPool) {
    let mut config = example().unwrap();
    config.presence.leave_seconds = 1.try_into().unwrap();
    config.database.acquire_seconds = 30.try_into().unwrap();
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    walk_east(&mut client).await.unwrap();
    let (lock, blocker) = lock_session(&pool, "Knight").await.unwrap();
    send(&mut client, Packet::encrypted_short(0xf1, &[2, 1]).unwrap()).await;
    assert_eq!(receive(&mut client).await.code(), 0x0d);
    wait_for_session_lock(&pool, blocker).await;

    let ready = timeout(Duration::from_secs(2), server.presence.reconcile_positions())
        .await
        .expect("recovery waited behind an exit that already owns the save");
    assert!(!ready);
    lock.commit().await.unwrap();
    assert_eq!(receive(&mut client).await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    assert!(server.presence.reconcile_positions().await);
    assert_eq!(checkpoint(&pool).await.unwrap(), (134, 1));
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_replaced_account_at_character_selection_releases_its_place(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    assert!(server.presence.reconcile_positions().await);
    drop(login(address, "Other", 4).await);
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(&pool)
        .await
        .unwrap();

    assert!(server.presence.reconcile_positions().await);
    drop(login(address, "Other", 1).await);
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn recovery_never_recreates_a_session_that_was_closed_at_character_selection(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    sqlx::query("DELETE FROM account_sessions")
        .execute(&pool)
        .await
        .unwrap();

    assert!(server.presence.reconcile_positions().await);
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(session_count(&pool).await.unwrap(), 0);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn recovery_removes_even_a_stationary_player_whose_token_was_replaced(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(&pool)
        .await
        .unwrap();

    assert!(server.presence.reconcile_positions().await);
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    let replacement: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT FROM account_sessions JOIN characters ON character_id = characters.id
                        WHERE characters.name = 'Knight')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(replacement);
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 0));
    drop(login(address, "Other", 1).await);
    assert!(simulation.handle.players().is_empty());
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn recovery_discards_the_stale_copy_and_reads_the_stored_position_on_reentry(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    // Even if the stored position matches ours, the revision did not come from this world.
    sqlx::query("UPDATE characters SET save_version = save_version + 1 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();

    assert!(server.presence.reconcile_positions().await);
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 1));
    assert_eq!(session_count(&pool).await.unwrap(), 0);
    let mut next = login(address, "Player", 1).await;
    assert!(simulation.handle.players().is_empty());
    let packets = select_knight(&mut next).await.unwrap();
    assert_eq!(&packets[0].as_bytes()[4..8], &[133, 127, 0, 0]);
    drop(next);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn periodic_save_discards_a_stale_player_without_waiting_for_an_outage(pool: PgPool) {
    let mut config = example().unwrap();
    config.presence.save_interval_seconds = 1.try_into().unwrap();
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    sqlx::query("UPDATE characters SET position_x = 135, save_version = save_version + 1 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    walk_east(&mut client).await.unwrap();

    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(checkpoint(&pool).await.unwrap(), (135, 1));
    assert_eq!(session_count(&pool).await.unwrap(), 0);
    let mut next = login(address, "Player", 1).await;
    assert!(simulation.handle.players().is_empty());
    let packets = select_knight(&mut next).await.unwrap();
    assert_eq!(&packets[0].as_bytes()[4..8], &[135, 127, 0, 0]);
    drop(next);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn periodic_save_releases_a_replaced_player_without_deleting_the_new_token(pool: PgPool) {
    let mut config = example().unwrap();
    config.presence.save_interval_seconds = 1.try_into().unwrap();
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    let next: String =
        sqlx::query_scalar("UPDATE account_sessions SET token = gen_random_uuid() RETURNING token::text")
            .fetch_one(&pool)
            .await
            .unwrap();
    walk_east(&mut client).await.unwrap();

    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 0));
    let current: String = sqlx::query_scalar("SELECT token::text FROM account_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(current, next);
    drop(login(address, "Other", 1).await);
    assert!(simulation.handle.players().is_empty());
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn losing_only_the_selection_closes_the_same_session(pool: PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await
        .unwrap();
    assert!(server.presence.reconcile_positions().await);
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    assert_eq!(session_count(&pool).await.unwrap(), 0);
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 0));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_reserved_conflict_retries_cleanup_before_reopening(pool: PgPool) {
    let mut config = example().unwrap();
    config.registry.renew_seconds = 1.try_into().unwrap();
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    walk_east(&mut client).await.unwrap();
    drop(client);
    reservation(&server, account).await;
    sqlx::query("UPDATE characters SET save_version = save_version + 1 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_close() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN RAISE EXCEPTION 'cannot close'; END $$;
         CREATE TRIGGER refuse_close BEFORE DELETE ON account_sessions FOR EACH ROW EXECUTE FUNCTION refuse_close()",
    )
    .execute(&pool)
    .await
    .unwrap();

    assert!(!server.presence.reconcile_positions().await);
    assert!(server.presence.reservation(account).await.is_none());
    assert_eq!(session_count(&pool).await.unwrap(), 1);
    assert!(!server.presence.reconcile_positions().await);
    sqlx::query("DROP TRIGGER refuse_close ON account_sessions")
        .execute(&pool)
        .await
        .unwrap();
    timeout(WAIT, async {
        while !server.presence.reconcile_positions().await {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(session_count(&pool).await.unwrap(), 0);
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 1));
    drop(login(address, "Player", 1).await);
    assert!(simulation.handle.players().is_empty());
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn recovery_retries_a_reserved_position_without_releasing_the_place_or_writing_twice(pool: PgPool) {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await.unwrap();
    let (mut client, _) = enter(address).await.unwrap();
    walk_east(&mut client).await.unwrap();
    drop(client);
    let before = reservation(&server, account).await;
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_saves CHECK (save_version = 0)")
        .execute(&pool)
        .await
        .unwrap();

    assert!(!server.presence.reconcile_positions().await);
    assert_eq!(checkpoint(&pool).await.unwrap(), (133, 0));
    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_saves")
        .execute(&pool)
        .await
        .unwrap();
    assert!(server.presence.reconcile_positions().await);
    assert!(server.presence.reconcile_positions().await);
    assert_eq!(checkpoint(&pool).await.unwrap(), (134, 1));
    assert_eq!(reservation(&server, account).await, before);
    drop(login(address, "Other", 4).await);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

use std::net::SocketAddr;
use std::time::Duration;

use protocol::Packet;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::time::{advance, pause, resume, sleep, timeout};

use super::reentry::{enter, expect_lumen, reservation, select_knight, walk_east};
use super::wire::Wire;
use super::{Server, Simulation, WAIT, example, login, receive, send, start_with_config};

mod crash;

pub(super) async fn jump(seconds: u64) {
    pause();
    advance(Duration::from_secs(seconds)).await;
    resume();
}

async fn start(
    pool: &PgPool,
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    let mut config = example()?;
    super::delay_resource_updates(&mut config);
    config.database.acquire_seconds = 300.try_into()?;
    config.limits.idle_seconds = 600;
    start_with_config(pool.clone(), 65_536, config).await
}

async fn block_first_save(pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    let mut lock = pool.begin().await?;
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    // Locate the random first deadline to within ten seconds without replacing the production clock.
    jump(20).await;
    for _ in 0..8 {
        jump(10).await;
        if save_is_blocked(pool, blocker).await? {
            return Ok(lock);
        }
    }
    panic!("the first periodic write never reached PostgreSQL");
}

async fn save_is_blocked(pool: &PgPool, blocker: i32) -> Result<bool, sqlx::Error> {
    for _ in 0..10 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted AND $1 = ANY(pg_blocking_pids(pid)))",
        )
        .bind(blocker)
        .fetch_one(pool)
        .await?;
        if waiting {
            return Ok(true);
        }
        sleep(Duration::from_millis(15)).await;
    }
    Ok(false)
}

async fn turn(client: &mut Wire, facing: u8) -> Result<(), protocol::PacketError> {
    send(client, Packet::short(0xa3, &[134, 127, facing << 4])?).await;
    let reply = receive(client).await;
    assert_eq!(reply.code(), 0xd3);
    assert_eq!(reply.as_bytes()[5..8], [134, 127, facing << 4]);
    Ok(())
}

async fn wait_for_facing(pool: &PgPool, facing: i16, version: i64) -> Result<(), sqlx::Error> {
    let saved = timeout(WAIT, async {
        loop {
            let row: (i16, i64) =
                sqlx::query_as("SELECT facing_direction, save_version FROM characters WHERE name = 'Knight'")
                    .fetch_one(pool)
                    .await?;
            if row.0 == facing {
                return Ok::<_, sqlx::Error>(row);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the latest position must be saved without waiting another minute"))?;
    assert_eq!(saved, (facing, version));
    Ok(())
}

#[sqlx::test]
async fn two_deadlines_during_one_write_save_only_the_latest_turn_as_soon_as_it_finishes(pool: PgPool) {
    let (server, simulation, address, _) = start(&pool).await.unwrap();
    let (mut player, _) = enter(address).await.unwrap();
    walk_east(&mut player).await.unwrap();
    let lock = block_first_save(&pool).await.unwrap();
    turn(&mut player, 3).await.unwrap();
    jump(60).await;
    turn(&mut player, 5).await.unwrap();
    jump(60).await;

    lock.commit().await.unwrap();
    wait_for_facing(&pool, 5, 2).await.unwrap();
    drop(player);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn life_that_differs_from_the_stored_one_is_saved_without_moving(pool: PgPool) {
    let (server, simulation, address, _) = start(&pool).await.unwrap();
    let mut player = login(address, "Player", 1).await;
    send(&mut player, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut player).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    // More than any maximum, so the live life is the maximum and differs from the stored one.
    let prepared = sqlx::query("UPDATE characters SET current_health = 5000, experience = 77 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(prepared.rows_affected(), 1);
    select_knight(&mut player).await.unwrap();
    expect_lumen(&mut player).await;

    block_first_save(&pool).await.unwrap().commit().await.unwrap();

    let saved = timeout(WAIT, async {
        loop {
            let row: (f32, i64, i64) =
                sqlx::query_as("SELECT current_health, experience, save_version FROM characters WHERE name = 'Knight'")
                    .fetch_one(&pool)
                    .await?;
            if row.2 == 1 {
                return Ok::<_, sqlx::Error>(row);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the live values must be saved")
    .unwrap();
    assert!(saved.0 < 5000.0, "stored life is still {}", saved.0);
    assert_eq!(saved.1, 77);
    drop(player);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn reconnecting_keeps_the_next_deadline_and_an_idle_interval_does_not_bump_the_version(pool: PgPool) {
    let (server, simulation, address, account) = start(&pool).await.unwrap();
    let (mut player, _) = enter(address).await.unwrap();
    walk_east(&mut player).await.unwrap();
    block_first_save(&pool).await.unwrap().commit().await.unwrap();
    wait_for_facing(&pool, 7, 1).await.unwrap();
    jump(40).await;
    drop(player);
    reservation(&server, account).await;
    let mut returned = login(address, "Player", 1).await;
    select_knight(&mut returned).await.unwrap();
    expect_lumen(&mut returned).await;
    turn(&mut returned, 3).await.unwrap();
    // The original deadline passes before even the earliest new draw at 30 seconds.
    jump(5).await;
    let before: (i16, i64) =
        sqlx::query_as("SELECT facing_direction, save_version FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(before, (7, 1));
    jump(16).await;
    wait_for_facing(&pool, 3, 2).await.unwrap();
    jump(60).await;
    sleep(Duration::from_millis(200)).await;
    turn(&mut returned, 5).await.unwrap();
    jump(60).await;
    wait_for_facing(&pool, 5, 3).await.unwrap();
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_conflict_during_an_options_write_disconnects_before_the_next_interval(pool: PgPool) {
    let (server, simulation, address, _) = start(&pool).await.unwrap();
    let (mut player, _) = enter(address).await.unwrap();
    walk_east(&mut player).await.unwrap();

    let mut lock = block_first_save(&pool).await.unwrap();
    let saving: i32 = sqlx::query_scalar(
        "SELECT pid FROM pg_locks WHERE NOT granted AND pg_backend_pid() = ANY(pg_blocking_pids(pid))",
    )
    .fetch_one(&mut *lock)
    .await
    .unwrap();
    let mut body = [0; 25];
    body[0] = 0x30;
    send(&mut player, Packet::short(0xf3, &body).unwrap()).await;
    // The options write holds the local player lock while the position write owns the session row.
    super::reconcile::wait_for_session_lock(&pool, saving).await;
    sqlx::query("UPDATE characters SET save_version = save_version + 1 WHERE name = 'Knight'")
        .execute(&mut *lock)
        .await
        .unwrap();
    lock.commit().await.unwrap();

    assert!(timeout(WAIT, player.next()).await.unwrap().unwrap().is_none());
    let result: (i16, i64, bool) = sqlx::query_as(
        "SELECT position_x, save_version, client_settings IS NOT NULL FROM characters WHERE name = 'Knight'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(result, (133, 1, true));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

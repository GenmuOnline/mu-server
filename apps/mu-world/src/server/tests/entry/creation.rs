use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;
use tokio::time::{Instant, timeout};

use super::{WAIT, example, login, receive, send, start_with_config};

#[sqlx::test]
async fn a_starter_grant_confirmed_after_the_write_deadline_is_reported_as_created(pool: PgPool) {
    let mut config = example().unwrap();
    config.database.acquire_seconds = 2.try_into().unwrap();
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    delay_starter_commit(&pool, 3).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    let started = Instant::now();
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;

    let reply = receive(&mut client).await;
    assert_eq!(&reply.as_bytes()[..5], &[0xc1, 44, 0xf3, 1, 1]);
    assert!(started.elapsed() > Duration::from_secs(2));
    assert_eq!(granted_items(&pool).await.unwrap(), 1);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn an_unresolved_starter_grant_closes_without_a_creation_result(pool: PgPool) {
    let mut config = example().unwrap();
    config.database.acquire_seconds = 2.try_into().unwrap();
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await.unwrap();
    delay_starter_commit(&pool, 5).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;

    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    timeout(WAIT, async {
        while granted_items(&pool).await? == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(granted_items(&pool).await.unwrap(), 1);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn delay_starter_commit(pool: &PgPool, seconds: u8) -> sqlx::Result<()> {
    sqlx::query(
        "CREATE FUNCTION delay_starter_commit() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN PERFORM pg_sleep(TG_ARGV[0]::double precision); RETURN NEW; END; $$",
    )
    .execute(pool)
    .await?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE CONSTRAINT TRIGGER delay_starter_commit AFTER INSERT ON items
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION delay_starter_commit('{seconds}')",
    )))
    .execute(pool)
    .await?;
    Ok(())
}

async fn granted_items(pool: &PgPool) -> sqlx::Result<i64> {
    sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'small_axe'")
        .fetch_one(pool)
        .await
}

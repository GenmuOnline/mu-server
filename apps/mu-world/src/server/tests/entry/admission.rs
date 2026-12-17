use std::time::Duration;

use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};

use super::{Presence, WAIT, credentials, example, login, receive, send, start_with_admission, wire};

#[sqlx::test]
async fn a_login_cannot_finish_taking_over_a_session_after_admissions_close(pool: PgPool) {
    let mut config = example().unwrap();
    config.presence.ping_wait_seconds = 1.try_into().unwrap();
    let (registry, _) = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    });
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry.clone())
        .await
        .unwrap();
    let first = login(address, "Player", 1).await;
    let blocked = block_clearing_selection(&pool).await.unwrap();
    let mut second = wire::Wire::connect(address, true, None).await.unwrap();
    assert_eq!(receive(&mut second).await.code(), 0xf1);
    send(
        &mut second,
        wire::login_packet("Player", credentials::PASSWORD, b"10209", true),
    )
    .await;

    wait_for_selection_clear(&pool).await.unwrap();
    registry.send_modify(|row| row.is_accepting_players = false);
    blocked.commit().await.unwrap();

    let notice = receive(&mut second).await;
    assert_eq!(notice.code(), 0x0d, "expected an unavailable notice, got {notice:?}");
    assert_eq!(receive(&mut second).await.as_bytes(), [0xc1, 5, 0xf1, 1, 7]);
    timeout(WAIT, async {
        while registry.borrow().player_count > 0 {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the cancelled login releases its place");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM account_sessions")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 0);
    assert_eq!(registry.borrow().player_count, 0);
    drop((first, second));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn block_clearing_selection(pool: &PgPool) -> Result<Transaction<'static, Postgres>, sqlx::Error> {
    // The takeover changes the token. Only the subsequent selection clear must wait.
    sqlx::raw_sql(
        "CREATE FUNCTION wait_to_clear_selection() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_advisory_xact_lock_shared(1);
             RETURN NEW;
         END;
         $$;
         CREATE TRIGGER wait_to_clear_selection BEFORE UPDATE OF character_id ON account_sessions
             FOR EACH ROW WHEN (NEW.token = OLD.token) EXECUTE FUNCTION wait_to_clear_selection();",
    )
    .execute(pool)
    .await?;
    let mut lock = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *lock)
        .await?;
    Ok(lock)
}

async fn wait_for_selection_clear(pool: &PgPool) -> Result<(), Box<dyn std::error::Error>> {
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_locks WHERE locktype = 'advisory' AND NOT granted
                            AND database = (SELECT oid FROM pg_database WHERE datname = current_database()))",
        )
        .fetch_one(pool)
        .await?
        {
            sleep(Duration::from_millis(10)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

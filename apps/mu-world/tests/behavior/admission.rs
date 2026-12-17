use std::time::Duration;

use sqlx::{PgPool, Postgres, Transaction};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::login::{VERSION, greet, start};
use crate::program::{Running, type_into};
use crate::support::{Client, PASSWORD, WAIT, account, database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player, seed};

const SETTINGS: &str = "[registry]\nrenew_seconds = 1\nclose_after_seconds = 3\ntakeover_seconds = 30\n\
                         [shutdown]\nnotice = \"Closing in {seconds} s\"";

#[sqlx::test]
async fn admissions_close_while_a_renewal_is_blocked_and_reopen_when_it_succeeds(pool: PgPool) {
    seed(&pool, "Playing", "Knight", OPEN_CELL).await;
    account(&pool, "Arriving").await;
    let world = start(&pool, "blocked-renewal", SETTINGS, |config| config).await;
    let mut player = Player::login(&world, "Playing", false).await;
    player.enter("Knight", OPEN_CELL).await;
    let mut waiting = greet(&world).await;
    let lock = hold_renewals(&pool).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.seconds_since_seen.is_some_and(|age| age >= 4)).await;

    request_login(&mut waiting).await;
    expect_unavailable(&mut waiting).await;
    let mut new = greet(&world).await;
    request_login(&mut new).await;
    expect_unavailable(&mut new).await;
    assert_eq!(session_count(&pool).await, 1);

    player.step_east(OPEN_CELL, false).await;
    player
        .sees_move(player.key, [OPEN_CELL[0] + 1, OPEN_CELL[1]], 0x70)
        .await;

    lock.commit().await.expect("release the waiting renewal");
    wait_for_listed(&database, |world| {
        world.is_accepting_players && world.seconds_since_seen.is_some_and(|age| age < 2)
    })
    .await;
    expect_admission_to_reopen(&world).await;
}

#[sqlx::test]
async fn a_successful_renewal_cannot_reopen_admissions_during_shutdown(pool: PgPool) {
    account(&pool, "Arriving").await;
    let mut world = start(&pool, "shutdown-during-renewal", SETTINGS, |config| config).await;
    let mut waiting = greet(&world).await;
    let lock = hold_renewals(&pool).await;
    let database = database_of(&pool).await;
    wait_for_listed(&database, |world| world.seconds_since_seen.is_some_and(|age| age >= 4)).await;
    request_login(&mut waiting).await;
    expect_unavailable(&mut waiting).await;

    type_into(&mut world, "shutdown 30\n");
    let notice = waiting.receive().await;
    assert_eq!(notice.code(), 0x0d);
    assert_eq!(&notice.as_bytes()[13..], b"Closing in 30 s\0");
    lock.commit()
        .await
        .expect("release the waiting renewal during shutdown");
    wait_for_listed(&database, |world| {
        !world.is_accepting_players && world.seconds_since_seen.is_some_and(|age| age < 2)
    })
    .await;

    request_login(&mut waiting).await;
    waiting.expect_login_result(4).await;
    assert!(
        timeout(WAIT, TcpStream::connect(world.address))
            .await
            .expect("the connection attempt gets an answer")
            .is_err()
    );
    assert_eq!(session_count(&pool).await, 0);
}

async fn request_login(client: &mut Client) {
    client.login("Arriving", PASSWORD, VERSION, true).await;
}

async fn expect_unavailable(client: &mut Client) {
    let notice = client.receive().await;
    assert_eq!(notice.code(), 0x0d, "expected a notice, got {notice:?}");
    client.expect_login_result(7).await;
}

async fn expect_admission_to_reopen(world: &Running) {
    timeout(WAIT, async {
        loop {
            let mut client = greet(world).await;
            request_login(&mut client).await;
            let mut reply = client.receive().await;
            while reply.code() == 0x0d {
                reply = client.receive().await;
            }
            match reply.as_bytes() {
                [0xc1, 5, 0xf1, 1, 1] => return,
                [0xc1, 5, 0xf1, 1, 7] => sleep(Duration::from_millis(50)).await,
                other => panic!("unexpected login reply: {other:02x?}"),
            }
        }
    })
    .await
    .expect("a new login succeeds after the registry recovers");
}

async fn hold_renewals(pool: &PgPool) -> Transaction<'static, Postgres> {
    // A statement trigger waits before the update can lock the row that login reads.
    sqlx::raw_sql(
        "CREATE FUNCTION wait_to_renew() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_advisory_xact_lock_shared(1);
             RETURN NULL;
         END;
         $$;
         CREATE TRIGGER wait_to_renew BEFORE UPDATE OF last_seen_at ON worlds
             FOR EACH STATEMENT EXECUTE FUNCTION wait_to_renew();",
    )
    .execute(pool)
    .await
    .expect("intercept world renewals");
    let mut lock = pool.begin().await.expect("start the lock transaction");
    sqlx::query("SELECT pg_advisory_xact_lock(1)")
        .execute(&mut *lock)
        .await
        .expect("delay registry updates");
    lock
}

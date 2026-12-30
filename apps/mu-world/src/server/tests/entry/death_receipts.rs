use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::OwnedMutexGuard;
use tokio::time::timeout;

use super::reentry::{enter, expect_lumen, reservation, select_knight};
use super::{WAIT, example, login, receive, send, start, start_with_config};
use crate::character_inventory::SharedInventory;
use crate::server::tests::entry::wire::Wire;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[sqlx::test]
async fn a_charge_whose_receipt_is_gone_shows_the_stored_balance_without_charging_again(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let (first, _) = enter(address).await?;
    // The charge committed and its receipt was purged before the balance could be reloaded.
    server.presence.await_death_charge_for_test(10_000, 9_900).await;
    set_zen(&pool, 9_900).await?;
    drop(first);
    reservation(&server, account).await;

    let mut returned = login(address, "Player", 1).await;
    let packets = select_knight(&mut returned).await?;
    let entry = EnterWorld::read(&packets[0])?.ok_or("expected an entry packet")?;
    assert_eq!(entry.zen, 9_900);
    assert_eq!(stored_zen(&pool).await?, 9_900);

    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn returning_retries_a_death_charge_before_the_grace_runs_out(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.reconnect_seconds = 5.try_into()?;
    // Far longer than the grace, so only the return can bring the retry in time.
    config.registry.renew_seconds = 30.try_into()?;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let (first, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    server.presence.set_live_zen_for_test(10_000).await;
    let inventory = server.presence.active_inventory_for_test().await;
    let death = server.presence.active_death_for_test().await;

    // The charge takes the old token and waits for the inventory, so the token rotates before it is sent.
    let held = inventory.hold().await;
    death.die_for_test();
    death.wait_until_charging_for_test().await;
    drop(first);
    reservation(&server, account).await;
    let mut returned = login(address, "Player", 1).await;
    drop(held);
    death.wait_until_sent_for_test().await;
    assert_eq!(stored_zen(&pool).await?, 10_000);

    select_knight(&mut returned).await?;
    timeout(Duration::from_secs(3), async {
        while stored_zen(&pool).await? != 9_900 {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;

    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(stored_zen(&pool).await?, 9_900);
    Ok(())
}

#[sqlx::test]
async fn a_token_rotated_during_checkpoint_recovery_keeps_the_charge_and_newer_point(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    config.presence.reconnect_seconds = 10.try_into()?;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET zen = 10000, unspent_stat_points = 2 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut first).await?;
    let inventory = server.presence.active_inventory_for_test().await;
    let death = server.presence.active_death_for_test().await;
    let held = inventory.hold().await;
    server.presence.death_with_an_unanswered_checkpoint_for_test().await?;
    death.wait_until_charging_for_test().await;
    drop(first);
    reservation(&server, account).await;

    let (mut returned, charge) = return_during_checkpoint_read(&pool, address, &inventory, held).await?;
    select_knight(&mut returned).await?;
    if wait_for_zen(&pool, 9_900).await.is_err() {
        panic!(
            "the retained charge was not paid: stored Zen {}",
            stored_zen(&pool).await?
        );
    }
    let receipts: Vec<sqlx::types::Uuid> =
        sqlx::query_scalar("SELECT id FROM applied_operations WHERE kind = 'inventory' AND outcome = 'applied'")
            .fetch_all(&pool)
            .await?;
    assert_eq!(
        receipts.iter().map(sqlx::types::Uuid::as_u128).collect::<Vec<_>>(),
        [charge.as_u128()]
    );
    let points: (i32, i32) =
        sqlx::query_as("SELECT strength, unspent_stat_points FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(points, (29, 1));

    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn return_during_checkpoint_read(
    pool: &PgPool,
    address: std::net::SocketAddr,
    inventory: &SharedInventory,
    held: OwnedMutexGuard<()>,
) -> Result<(Wire, storage::OperationId), Box<dyn std::error::Error>> {
    let blocker = hold_token_rotation(pool).await?;
    let returning = login(address, "Player", 1);
    tokio::pin!(returning);
    tokio::select! {
        _ = &mut returning => panic!("the token rotation was not held"),
        result = wait_for_blocked_query(pool, "%token = gen_random_uuid()%") => result?,
    }
    drop(held);
    wait_for_blocked_query(pool, "%SELECT account_id FROM account_sessions%").await?;
    let charge = inventory
        .state
        .lock()
        .map_err(|_| "inventory lock was poisoned")?
        .pending
        .as_ref()
        .ok_or("no waiting death charge")?
        .id;
    blocker.commit().await?;
    Ok((returning.await, charge))
}

async fn hold_token_rotation(pool: &PgPool) -> Result<Transaction<'_, Postgres>, sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION hold_token_rotation() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(23402); RETURN NEW; END $$;
         CREATE TRIGGER hold_token_rotation AFTER UPDATE OF token ON account_sessions
         FOR EACH ROW EXECUTE FUNCTION hold_token_rotation()",
    )
    .execute(pool)
    .await?;
    let mut blocker = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(23402)")
        .execute(&mut *blocker)
        .await?;
    Ok(blocker)
}

pub(super) async fn wait_for_blocked_query(pool: &PgPool, query: &str) -> TestResult {
    timeout(WAIT, async {
        while !sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
                            WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE $1)",
        )
        .bind(query)
        .fetch_one(pool)
        .await?
        {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await
    .map_err(|_| format!("no blocked query matched {query}"))??;
    Ok(())
}

#[sqlx::test]
async fn a_passing_failure_is_retried_after_the_reconnect_grace(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.reconnect_seconds = 1.try_into()?;
    config.registry.renew_seconds = 3.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let (client, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    server.presence.set_live_zen_for_test(10_000).await;
    // Only the first debit fails; a sequence keeps counting through the rollback.
    sqlx::raw_sql(
        "CREATE SEQUENCE debits;
         CREATE FUNCTION fail_first_debit() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN IF nextval('debits') = 1 THEN RAISE EXCEPTION 'passing failure'; END IF; RETURN NEW; END $$;
         CREATE TRIGGER fail_first_debit BEFORE UPDATE OF zen ON characters
           FOR EACH ROW WHEN (NEW.zen < OLD.zen) EXECUTE FUNCTION fail_first_debit();",
    )
    .execute(&pool)
    .await?;

    server.presence.active_death_for_test().await.die_for_test();
    wait_for_zen(&pool, 9_900).await?;

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(stored_zen(&pool).await?, 9_900);
    Ok(())
}

#[sqlx::test]
async fn a_death_is_charged_after_an_earlier_write_was_given_up(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let (client, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    // A write that never committed left its mark behind.
    server.presence.await_death_charge_for_test(10_000, 10_000).await;

    server.presence.active_death_for_test().await.die_for_test();
    wait_for_zen(&pool, 9_900).await?;

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    assert_eq!(stored_zen(&pool).await?, 9_900);
    Ok(())
}

#[sqlx::test]
async fn a_potion_is_refused_while_another_writer_holds_the_inventory(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'large_healing_potion', 0, 3 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await?;
    select_knight(&mut client).await?;
    expect_lumen(&mut client).await;
    let inventory = server.presence.active_inventory_for_test().await;

    let held = inventory.hold().await;
    send(&mut client, Packet::encrypted_short(0x26, &[12, 0, 0])?).await;
    let answer = loop {
        let packet = receive(&mut client).await;
        // Regenerating life shares the code of the refusal, so match the refusal itself.
        if packet.code() == 0x2a || packet.as_bytes()[2..4] == [0x26, 0xfd] {
            break packet;
        }
    };
    assert_eq!(answer.as_bytes()[2..4], [0x26, 0xfd]);
    let units: i32 = sqlx::query_scalar("SELECT durability FROM items WHERE definition = 'large_healing_potion'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(units, 3);

    drop(held);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wait_for_zen(pool: &PgPool, zen: i64) -> TestResult {
    timeout(WAIT, async {
        while stored_zen(pool).await? != zen {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn leaving_keeps_the_selection_until_the_death_charge_is_confirmed(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.leave_seconds = 1.try_into()?;
    config.presence.reconnect_seconds = 60.try_into()?;
    config.registry.renew_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let (mut player, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    server.presence.set_live_zen_for_test(10_000).await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_charge() RETURNS trigger LANGUAGE plpgsql AS
           $$ BEGIN RAISE EXCEPTION 'the charge is out of order'; END $$;
         CREATE TRIGGER refuse_charge BEFORE UPDATE OF zen ON characters
             FOR EACH ROW EXECUTE FUNCTION refuse_charge();",
    )
    .execute(&pool)
    .await?;
    server.presence.active_death_for_test().await.die_for_test();
    send(&mut player, Packet::encrypted_short(0xf1, &[2, 1])?).await;
    // Longer than the countdown and one settlement, which lasts one database deadline.
    tokio::time::sleep(Duration::from_secs(9)).await;
    assert!(selection_held(&pool).await?);
    assert_eq!(stored_zen(&pool).await?, 10_000);

    sqlx::query("DROP TRIGGER refuse_charge ON characters")
        .execute(&pool)
        .await?;
    timeout(Duration::from_secs(40), async {
        while selection_held(&pool).await? {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    assert_eq!(stored_zen(&pool).await?, 9_900);

    drop(player);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_exit_that_lost_its_token_leaves_the_death_charge_to_the_new_one(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let (client, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    server.presence.set_live_zen_for_test(10_000).await;

    let saved = server.presence.leave_across_token_rotation_for_test(false).await?;
    assert_eq!(saved, [false, true]);
    assert_eq!(stored_zen(&pool).await?, 9_900);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_exit_that_lost_its_token_leaves_a_doubtful_trip_to_the_new_one(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let (client, _) = enter(address).await?;
    set_zen(&pool, 10_000).await?;
    server.presence.set_live_zen_for_test(10_000).await;

    let saved = server.presence.leave_across_token_rotation_for_test(true).await?;
    assert_eq!(saved, [false, true]);
    assert_eq!(stored_zen(&pool).await?, 9_900);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn selection_held(pool: &PgPool) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT FROM account_sessions WHERE character_id IS NOT NULL)")
        .fetch_one(pool)
        .await
}

async fn set_zen(pool: &PgPool, zen: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE characters SET zen = $1 WHERE name = 'Knight'")
        .bind(zen)
        .execute(pool)
        .await?;
    Ok(())
}

async fn stored_zen(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
}

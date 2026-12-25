//! Free points over TCP and PostgreSQL, where the test reaches into the world or the session.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;
use storage::AccountId;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use super::reentry::{expect_lumen, reservation, select_knight};
use super::scrolls::return_to_the_knight;
use super::wire::Wire;
use super::{Server, Simulation, WAIT, example, login, receive, send, start, start_with_config};
use crate::world_thread::{DamageOutcome, DeathCause, ToWorld};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const STRENGTH: u8 = 0;
const VITALITY: u8 = 2;

#[sqlx::test]
async fn a_fallen_character_spends_its_point_and_stays_fallen(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = knight(&pool, address, 28).await?;
    kill(&server, &simulation).await?;
    while !matches!(receive(&mut client).await.as_bytes(), [_, _, 0x26, 0xff, ..]) {}

    let told = spend(&mut client, VITALITY).await?;

    let expected: [&[u8]; 3] = [
        &[0xc1, 7, 0x26, 0xfe, 0, 113, 0],
        &[0xc1, 8, 0x27, 0xfe, 0, 20, 0, 26],
        &[0xc1, 10, 0xf3, 6, 0x12, 0, 113, 0, 26, 0],
    ];
    assert_eq!(told, expected);
    simulation
        .handle
        .send(ToWorld::Time(Duration::from_secs(100)))
        .map_err(|_| "the world stopped")?;
    let respawn = loop {
        let packet = receive(&mut client).await;
        if matches!(packet.as_bytes(), [_, _, 0xf3, 4, ..]) {
            break packet;
        }
    };
    // It comes back with the life of the new maximum.
    assert_eq!(respawn.as_bytes()[8..10], [113, 0]);
    wait_for_row(&pool, (28, 26, 1)).await?;
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_point_in_strength_raises_the_damage_the_world_deals(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = knight(&pool, address, 31).await?;
    let before = highest_damage(&server, &simulation).await?;

    spend(&mut client, STRENGTH).await?;

    // F22: a knight's highest damage is a quarter of its strength, from 7 to 8.
    assert_eq!(highest_damage(&server, &simulation).await?, before + 1);
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_point_whose_values_cannot_be_computed_is_not_spent(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = knight(&pool, address, 28).await?;
    let inventory = server.presence.active_inventory_for_test().await;
    let state = inventory.state.clone();
    let poisoning = std::thread::spawn(move || {
        let _held = state.lock();
        std::panic::resume_unwind(Box::new("poisoning the inventory"));
    });
    assert!(poisoning.join().is_err());

    let refused = spend(&mut client, STRENGTH).await?;

    inventory.state.clear_poison();
    assert_eq!(refused, [[0xc1, 10, 0xf3, 6, 0, 0, 0, 0, 0, 0]]);
    let answer = spend(&mut client, STRENGTH).await?;
    assert_eq!(answer.last().map(|packet| packet[4]), Some(0x10));
    wait_for_row(&pool, (29, 25, 1)).await?;
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_point_does_not_overtake_a_wear_save_of_unknown_outcome(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.presence.save_interval_seconds = NonZeroU32::MIN;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = knight(&pool, address, 28).await?;
    let durability = weapon_durability(&pool).await?;
    sqlx::raw_sql(
        "CREATE SEQUENCE refused_wear;
         CREATE FUNCTION refuse_wear() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM nextval('refused_wear'); RAISE EXCEPTION 'refused'; END $$;
         CREATE TRIGGER refuse_wear BEFORE UPDATE OF durability ON items
             FOR EACH ROW EXECUTE FUNCTION refuse_wear();",
    )
    .execute(&pool)
    .await?;
    server.presence.wear_weapon_for_test().await;
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>("SELECT is_called FROM refused_wear")
            .fetch_one(&pool)
            .await?
        {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;

    spend(&mut client, STRENGTH).await?;
    sleep(Duration::from_millis(500)).await;
    sqlx::query("DROP TRIGGER refuse_wear ON items").execute(&pool).await?;

    wait_for_row(&pool, (29, 25, 1)).await?;
    assert_eq!(weapon_durability(&pool).await?, durability - 1);
    let answer = spend(&mut client, STRENGTH).await?;
    assert_eq!(answer.last().map(|packet| packet[4]), Some(0x10), "the session goes on");
    wait_for_row(&pool, (30, 25, 0)).await?;
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_point_adopts_the_revision_of_a_wear_save_that_committed_and_lost_its_answer(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = 2.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = knight_with_points(&pool, address, 28, 3).await?;
    let durability = weapon_durability(&pool).await?;
    slow_wear_commits(&pool).await?;
    server.presence.wear_weapon_for_test().await;

    spend(&mut client, STRENGTH).await?;
    timeout(WAIT, async {
        while weapon_durability(&pool).await? != durability - 1 {
            sleep(Duration::from_millis(50)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;

    spend(&mut client, STRENGTH).await?;
    wait_for_row(&pool, (30, 25, 1)).await?;
    assert_eq!(
        weapon_durability(&pool).await?,
        durability - 1,
        "the wear is taken once"
    );
    let answer = spend(&mut client, STRENGTH).await?;
    assert_eq!(answer.last().map(|packet| packet[4]), Some(0x10), "the session goes on");
    wait_for_row(&pool, (31, 25, 0)).await?;
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_point_requested_after_the_selection_was_lost_is_refused(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.registry.renew_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = knight(&pool, address, 28).await?;
    let (locked, is_locked) = oneshot::channel();
    let (disowned, is_disowned) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = server.presence.clone();
    let holding = tokio::spawn(async move { presence.hold_ownership_for_test((locked, disowned), released).await });
    is_locked.await?;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await?;

    let first = spend(&mut client, STRENGTH).await?;
    timeout(WAIT, is_disowned).await??;
    let second = spend(&mut client, STRENGTH).await?;

    assert_eq!(first.last().map(|packet| packet[4]), Some(0x10));
    assert_eq!(second, [[0xc1, 10, 0xf3, 6, 0, 0, 0, 0, 0, 0]]);
    let _ = release.send(());
    holding.await?;
    timeout(WAIT, async {
        while client.next().await?.is_some() {}
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    wait_for_row(&pool, (28, 25, 2)).await?;
    stop(client, server, simulation).await
}

#[sqlx::test]
async fn a_return_does_not_resume_a_point_spent_after_the_selection_was_lost(pool: PgPool) -> TestResult {
    let mut config = example()?;
    // Neither a retry nor a periodic save may settle the ownership before the return does.
    config.registry.renew_seconds = 60.try_into()?;
    config.presence.save_interval_seconds = NonZeroU32::MAX;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = knight(&pool, address, 28).await?;
    let (locked, is_locked) = oneshot::channel();
    let (disowned, is_disowned) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = server.presence.clone();
    let holding = tokio::spawn(async move { presence.hold_ownership_for_test((locked, disowned), released).await });
    is_locked.await?;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await?;
    let spent = spend(&mut client, STRENGTH).await?;
    assert_eq!(spent.last().map(|packet| packet[4]), Some(0x10));
    timeout(WAIT, is_disowned).await??;
    let _ = release.send(());
    holding.await?;
    assert!(server.presence.spending_is_disowned_for_test().await);
    drop(client);
    reservation(&server, account).await;

    let (returned, entry) = return_to_the_knight(address).await?;

    let entry = EnterWorld::read(&entry)?.ok_or("expected an entry packet")?;
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    let stored: (i32, i32) =
        sqlx::query_as("SELECT strength, unspent_stat_points FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await?;
    // Strength and free points, as shown on return and as left in the store.
    assert_eq!(((entry.strength, entry.points_to_assign), stored), ((28, 2), (28, 2)));
    Ok(())
}

#[sqlx::test]
async fn a_return_keeps_an_unsaved_point_and_goes_on_spending(pool: PgPool) -> TestResult {
    let (server, simulation, address, client) = point_left_unsaved(&pool).await?;
    drop(client);

    let (mut returned, entry) = return_to_the_knight(address).await?;

    let entry = EnterWorld::read(&entry)?.ok_or("expected an entry packet")?;
    assert_eq!((entry.strength, entry.points_to_assign), (29, 1));
    wait_for_row(&pool, (28, 25, 2)).await?;
    sqlx::query("DROP TRIGGER refuse_point ON characters")
        .execute(&pool)
        .await?;
    let answer = spend(&mut returned, STRENGTH).await?;
    assert_eq!(answer.last().map(|packet| packet[4]), Some(0x10));
    wait_for_row(&pool, (30, 25, 0)).await?;
    stop(returned, server, simulation).await
}

#[sqlx::test]
async fn a_return_drops_an_unsaved_point_when_no_write_saw_the_selection_go(pool: PgPool) -> TestResult {
    let (server, simulation, address, client) = point_left_unsaved(&pool).await?;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await?;
    // Every save writes this column, so the refusal would also stop the final one.
    sqlx::query("DROP TRIGGER refuse_point ON characters")
        .execute(&pool)
        .await?;
    drop(client);

    let (returned, entry) = return_to_the_knight(address).await?;

    let entry = EnterWorld::read(&entry)?.ok_or("expected an entry packet")?;
    assert_eq!((entry.strength, entry.points_to_assign), (28, 2));
    wait_for_row(&pool, (28, 25, 2)).await?;
    stop(returned, server, simulation).await
}

#[sqlx::test]
async fn a_return_keeps_the_point_when_a_relayed_wear_save_loses_its_answer(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = 2.try_into()?;
    // Only the first check of the ownership may run before the return does.
    config.registry.renew_seconds = 60.try_into()?;
    config.presence.save_interval_seconds = NonZeroU32::MAX;
    // The return waits for the slow commit, far from the end of the grace.
    config.presence.safe_zone_seconds = 60.try_into()?;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let client = knight(&pool, address, 28).await?;
    let durability = weapon_durability(&pool).await?;
    slow_wear_commits(&pool).await?;
    spend_across_a_takeover(&server, (address, account), client).await?;
    // The old token writes nothing, so this is the save made again under the new one.
    wait_for_durability(&pool, durability - 1).await?;

    let (returned, entry) = return_to_the_knight(address).await?;

    let entry = EnterWorld::read(&entry)?.ok_or("expected an entry packet")?;
    assert_eq!((entry.strength, entry.points_to_assign), (29, 1));
    let held = server.presence.weapon_durability_for_test().await;
    assert_eq!(i32::from(held), durability - 1);
    stop(returned, server, simulation).await?;
    assert_eq!(
        weapon_durability(&pool).await?,
        durability - 1,
        "the wear is taken once"
    );
    wait_for_row(&pool, (29, 25, 1)).await
}

/// Spends a point on a worn weapon and lets it be saved only after another login has taken the session.
async fn spend_across_a_takeover(
    server: &Server,
    (address, account): (SocketAddr, AccountId),
    mut client: Wire,
) -> TestResult {
    let (held, is_held) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let presence = server.presence.clone();
    let holding = tokio::spawn(async move { presence.hold_checkpoint_for_test(held, released).await });
    is_held.await?;
    server.presence.wear_weapon_for_test().await;
    let spent = spend(&mut client, STRENGTH).await?;
    assert_eq!(spent.last().map(|packet| packet[4]), Some(0x10));
    drop(client);
    reservation(server, account).await;
    let successor = login(address, "Player", 1).await;
    drop(successor);
    // Retained again under the new token, and nobody holds the account when the write is let go.
    reservation(server, account).await;
    let _ = release.send(());
    holding.await?;
    Ok(())
}

#[sqlx::test]
async fn a_return_takes_the_stored_character_when_another_writer_moved_its_revision(pool: PgPool) -> TestResult {
    let (server, simulation, address, client) = point_left_unsaved(&pool).await?;
    // The selection stands; only the revision and the progress are someone else's.
    sqlx::query("UPDATE characters SET save_version = save_version + 1, experience = 7 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    // Every save writes this column, so the refusal would also stop the final one.
    sqlx::query("DROP TRIGGER refuse_point ON characters")
        .execute(&pool)
        .await?;
    drop(client);

    let (returned, entry) = return_to_the_knight(address).await?;

    let entry = EnterWorld::read(&entry)?.ok_or("expected an entry packet")?;
    assert_eq!((entry.strength, entry.points_to_assign, entry.experience), (28, 2, 7));
    stop(returned, server, simulation).await?;
    let stored: (i32, i32, i64) =
        sqlx::query_as("SELECT strength, unspent_stat_points, experience FROM characters WHERE name = 'Knight'")
            .fetch_one(&pool)
            .await?;
    assert_eq!(stored, (28, 2, 7));
    Ok(())
}

/// A knight whose spent point the store refused, with nothing but a return left to write it.
async fn point_left_unsaved(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr, Wire)> {
    let mut config = example()?;
    config.presence.save_interval_seconds = NonZeroU32::MAX;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = knight(pool, address, 28).await?;
    sqlx::raw_sql(
        "CREATE SEQUENCE refused_point;
         CREATE FUNCTION refuse_point() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM nextval('refused_point'); RAISE EXCEPTION 'refused'; END $$;
         CREATE TRIGGER refuse_point BEFORE UPDATE OF strength ON characters
             FOR EACH ROW EXECUTE FUNCTION refuse_point();",
    )
    .execute(pool)
    .await?;
    spend(&mut client, STRENGTH).await?;
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>("SELECT is_called FROM refused_point")
            .fetch_one(pool)
            .await?
        {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok((server, simulation, address, client))
}

#[sqlx::test]
async fn a_point_spent_across_a_token_relay_is_saved_under_the_current_token(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = knight_with_points(&pool, address, 28, 3).await?;
    server.presence.relay_token_for_test().await?;

    assert_eq!(
        spend(&mut client, STRENGTH).await?.last().map(|packet| packet[4]),
        Some(0x10)
    );
    wait_for_row(&pool, (29, 25, 2)).await?;
    wait_until_owned(&server).await?;
    assert_eq!(
        spend(&mut client, STRENGTH).await?.last().map(|packet| packet[4]),
        Some(0x10)
    );
    wait_for_row(&pool, (30, 25, 1)).await?;
    wait_until_owned(&server).await?;

    let last = spend(&mut client, STRENGTH).await?;
    assert_eq!(last.last().map(|packet| packet[4]), Some(0x10), "the session goes on");
    wait_for_row(&pool, (31, 25, 0)).await?;
    stop(client, server, simulation).await
}

async fn wait_until_owned(server: &Server) -> TestResult {
    timeout(WAIT, async {
        while server.presence.spending_is_disowned_for_test().await {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    Ok(())
}

/// A level 1 knight with an axe in hand, the given strength and two free points.
async fn knight(pool: &PgPool, address: SocketAddr, strength: i32) -> TestResult<Wire> {
    knight_with_points(pool, address, strength, 2).await
}

async fn knight_with_points(pool: &PgPool, address: SocketAddr, strength: i32, free: i32) -> TestResult<Wire> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET strength = $1, unspent_stat_points = $2 WHERE name = 'Knight'")
        .bind(strength)
        .bind(free)
        .execute(pool)
        .await?;
    select_knight(&mut client).await?;
    expect_lumen(&mut client).await;
    Ok(client)
}

/// Every packet the request brings, the answer last.
async fn spend(client: &mut Wire, stat: u8) -> TestResult<Vec<Vec<u8>>> {
    send(client, Packet::short(0xf3, &[6, stat])?).await;
    let mut told = Vec::new();
    loop {
        let packet = receive(client).await;
        told.push(packet.as_bytes().to_vec());
        if matches!(packet.as_bytes(), [_, _, 0xf3, 6, ..]) {
            return Ok(told);
        }
    }
}

async fn player(server: &Server) -> TestResult<game::PlayerId> {
    let found = server.presence.trade_connection_for_test("Knight").await;
    Ok(found.ok_or("expected the knight in the world")?.0)
}

async fn kill(server: &Server, simulation: &Simulation) -> TestResult {
    let (outcome, hit) = oneshot::channel();
    let damage = ToWorld::Damage {
        player: player(server).await?,
        amount: u32::MAX,
        cause: DeathCause::Monster,
        outcome,
    };
    simulation.handle.send(damage).map_err(|_| "the world stopped")?;
    assert_eq!(timeout(WAIT, hit).await??, DamageOutcome::Killed);
    Ok(())
}

async fn highest_damage(server: &Server, simulation: &Simulation) -> TestResult<u32> {
    let (reply, values) = oneshot::channel();
    let request = ToWorld::CombatValues {
        player: player(server).await?,
        reply,
    };
    simulation.handle.send(request).map_err(|_| "the world stopped")?;
    let values = timeout(WAIT, values).await??.ok_or("expected combat values")?;
    Ok(values.right_hand[1])
}

async fn weapon_durability(pool: &PgPool) -> Result<i32, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT i.durability::int4 FROM items i JOIN characters c ON c.id = i.character_id
         WHERE c.name = 'Knight' AND i.location = 'equipment' AND i.slot = 0",
    )
    .fetch_one(pool)
    .await
}

/// Wear commits, but its answer comes after the database deadline.
async fn slow_wear_commits(pool: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION slow_wear() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_sleep(5); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_wear AFTER UPDATE OF durability ON items DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW WHEN (OLD.durability IS DISTINCT FROM NEW.durability) EXECUTE FUNCTION slow_wear();",
    )
    .execute(pool)
    .await?;
    Ok(())
}

async fn wait_for_durability(pool: &PgPool, expected: i32) -> TestResult {
    timeout(WAIT, async {
        while weapon_durability(pool).await? != expected {
            sleep(Duration::from_millis(50)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

/// Waits for the stored strength, vitality and free points.
async fn wait_for_row(pool: &PgPool, expected: (i32, i32, i32)) -> TestResult {
    let query = "SELECT strength, vitality, unspent_stat_points FROM characters WHERE name = 'Knight'";
    let mut row: (i32, i32, i32) = (0, 0, 0);
    let reached = timeout(WAIT, async {
        while row != expected {
            sleep(Duration::from_millis(20)).await;
            row = sqlx::query_as(query).fetch_one(pool).await?;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await;
    assert!(reached.is_ok(), "stored {row:?}, expected {expected:?}");
    Ok(())
}

async fn stop(client: Wire, server: Server, simulation: Simulation) -> TestResult {
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

use protocol::Packet;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::oneshot;

use super::reconcile::wait_for_session_lock;
use super::reentry::reservation;
use super::wire::Wire;
use super::{Server, WAIT, example, login, receive, send, start, start_with_config};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The first cell of the backpack as the client numbers it.
const FIRST_CELL: u8 = 12;

/// A level 1 Dark Wizard with the energy of Fire Ball and its scroll in the first backpack cell.
async fn student(pool: &PgPool, address: std::net::SocketAddr) -> Result<Wire, Box<dyn std::error::Error>> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 40, current_health = 40")
        .execute(pool)
        .await?;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'scroll_of_fire_ball', 0, 1 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await?;
    send(&mut client, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    loop {
        let packet = receive(&mut client).await;
        if packet.as_bytes()[2..4] == [0xf3, 0x11] {
            return Ok(client);
        }
    }
}

async fn use_scroll(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::encrypted_short(0x26, &[FIRST_CELL, 0, 0])?).await;
    Ok(())
}

/// The next packet that answers the use of the scroll.
async fn answer(client: &mut Wire) -> Vec<u8> {
    loop {
        let packet = receive(client).await;
        if matches!(packet.code(), 0x26 | 0x28) {
            return packet.as_bytes().to_vec();
        }
    }
}

async fn counts(pool: &PgPool) -> Result<(i64, i64), sqlx::Error> {
    let scrolls = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'scroll_of_fire_ball'")
        .fetch_one(pool)
        .await?;
    let known = sqlx::query_scalar("SELECT count(*) FROM character_skills WHERE skill_key = 'fire_ball'")
        .fetch_one(pool)
        .await?;
    Ok((scrolls, known))
}

async fn lock_character(pool: &PgPool) -> Result<(Transaction<'static, Postgres>, i32), sqlx::Error> {
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    Ok((lock, blocker))
}

#[sqlx::test]
async fn a_character_who_falls_while_the_scroll_is_authorized_keeps_it(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    let death = server.presence.active_death_for_test().await;
    let charges = death.hold_charges_for_test().await;
    let (lock, blocker) = lock_character(&pool).await?;

    use_scroll(&mut client).await?;
    wait_for_session_lock(&pool, blocker).await;
    death.die_for_test();
    lock.commit().await?;

    assert_eq!(answer(&mut client).await[2..4], [0x26, 0xfd]);
    assert_eq!(counts(&pool).await?, (1, 0));

    drop(charges);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_use_that_waits_too_long_for_the_character_is_refused_and_the_next_one_learns(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = student(&pool, address).await?;
    let (ready, active) = oneshot::channel();
    let (release, paused) = oneshot::channel();
    let presence = server.presence.clone();
    let pause = tokio::spawn(async move { presence.pause_active_character_for_test(ready, paused).await });
    active.await?;

    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x26, 0xfd]);
    assert_eq!(counts(&pool).await?, (1, 0));

    release.send(()).map_err(|()| "the pause ended")?;
    pause.await?;
    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x28, FIRST_CELL]);
    assert_eq!(counts(&pool).await?, (0, 1));

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_in_grace_lists_the_saved_skills_after_the_list_could_not_be_read_again(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    // The skills are read again only if the list in the world lost the place the saved skill took.
    sqlx::raw_sql(
        "CREATE FUNCTION hide_skills() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN ALTER TABLE character_skills RENAME TO hidden_skills; RETURN NEW; END $$;
         CREATE TRIGGER hide_skills BEFORE INSERT ON applied_operations
             FOR EACH ROW EXECUTE FUNCTION hide_skills();",
    )
    .execute(&pool)
    .await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("no player")?;
    let (lock, blocker) = lock_character(&pool).await?;

    use_scroll(&mut client).await?;
    wait_for_session_lock(&pool, blocker).await;
    assert!(
        server
            .presence
            .replace_skills_for_test(player, &[(0, "energy_ball"), (2, "fire_ball")])
            .await
    );
    lock.commit().await?;
    reservation(&server, account).await;
    sqlx::raw_sql(
        "ALTER TABLE hidden_skills RENAME TO character_skills; DROP TRIGGER hide_skills ON applied_operations",
    )
    .execute(&pool)
    .await?;
    assert_eq!(counts(&pool).await?, (0, 1));

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    let list = loop {
        let packet = receive(&mut returned).await;
        if packet.as_bytes()[2..4] == [0xf3, 0x11] {
            break packet.as_bytes().to_vec();
        }
    };
    assert_eq!(list, [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 4, 4]);

    drop(returned);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_in_grace_lists_a_skill_saved_by_a_use_that_memory_could_not_reflect(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    // Holds the commit, after the last check against memory, until the test lets go.
    sqlx::raw_sql(
        "CREATE FUNCTION pause_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_advisory_xact_lock(7); RETURN NEW; END $$;
         CREATE CONSTRAINT TRIGGER pause_commit AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION pause_commit();",
    )
    .execute(&pool)
    .await?;
    let inventory = server.presence.inventory_for_test("Knight").await.ok_or("no player")?;
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock(7)")
        .fetch_one(&mut *lock)
        .await?;

    use_scroll(&mut client).await?;
    wait_for_session_lock(&pool, blocker).await;
    let forgotten = inventory.lock().map_err(|_| "poisoned")?.slots.remove(&FIRST_CELL);
    assert!(forgotten.is_some());
    lock.commit().await?;
    reservation(&server, account).await;
    assert_eq!(counts(&pool).await?, (0, 1));

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    let list = loop {
        let packet = receive(&mut returned).await;
        if packet.as_bytes()[2..4] == [0xf3, 0x11] {
            break packet.as_bytes().to_vec();
        }
    };
    assert_eq!(list, [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 4, 4]);
    use_scroll(&mut returned).await?;
    assert_eq!(answer(&mut returned).await[2..4], [0x26, 0xfd]);
    assert_eq!(counts(&pool).await?, (0, 1));

    drop(returned);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn saved_places(pool: &PgPool) -> Result<Vec<(String, i16)>, sqlx::Error> {
    sqlx::query_as("SELECT skill_key, position FROM character_skills ORDER BY position")
        .fetch_all(pool)
        .await
}

/// Empties the list in the world, so that a lesson aims at the place the saved Energy Ball holds.
async fn forget_listed_skills(server: &Server) -> TestResult {
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("no player")?;
    assert!(server.presence.replace_skills_for_test(player, &[]).await);
    Ok(())
}

#[sqlx::test]
async fn a_lesson_refused_by_a_taken_place_reads_the_list_again_and_the_next_use_learns(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    forget_listed_skills(&server).await?;

    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x26, 0xfd]);
    assert_eq!(counts(&pool).await?, (1, 0));

    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x28, FIRST_CELL]);
    assert_eq!(
        saved_places(&pool).await?,
        [("energy_ball".to_owned(), 0), ("fire_ball".to_owned(), 1)]
    );

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_refused_lesson_whose_list_cannot_be_read_ends_the_connection_until_the_return(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    forget_listed_skills(&server).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION hide_skills() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN ALTER TABLE character_skills RENAME TO hidden_skills; RETURN NEW; END $$;
         CREATE TRIGGER hide_skills BEFORE INSERT ON applied_operations
             FOR EACH ROW EXECUTE FUNCTION hide_skills();",
    )
    .execute(&pool)
    .await?;

    use_scroll(&mut client).await?;
    reservation(&server, account).await;
    sqlx::raw_sql(
        "ALTER TABLE hidden_skills RENAME TO character_skills; DROP TRIGGER hide_skills ON applied_operations",
    )
    .execute(&pool)
    .await?;
    assert_eq!(counts(&pool).await?, (1, 0));

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    assert_eq!(skill_list(&mut returned).await, [0xc1, 8, 0xf3, 0x11, 1, 0, 17, 1]);
    use_scroll(&mut returned).await?;
    assert_eq!(answer(&mut returned).await[2..4], [0x28, FIRST_CELL]);
    assert_eq!(counts(&pool).await?, (0, 1));

    drop(returned);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn skill_list(client: &mut Wire) -> Vec<u8> {
    loop {
        let packet = receive(client).await;
        if packet.as_bytes()[2..4] == [0xf3, 0x11] {
            return packet.as_bytes().to_vec();
        }
    }
}

/// Waits until something queues behind the commit that `blocker` is holding.
async fn wait_for_a_second_waiter(pool: &PgPool, blocker: i32) -> TestResult {
    let queued = "SELECT EXISTS (
                      SELECT FROM pg_stat_activity AS waiting, unnest(pg_blocking_pids(waiting.pid)) AS holder
                      WHERE $1 = ANY(pg_blocking_pids(holder)))";
    tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(queued)
            .bind(blocker)
            .fetch_one(pool)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok::<(), sqlx::Error>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn a_lesson_saved_without_a_receipt_is_not_answered_as_refused(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = student(&pool, address).await?;
    // The commit outlasts the deadline and lands with its receipt already purged.
    sqlx::raw_sql(
        "CREATE FUNCTION purge_at_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM set_config('lock_timeout', '0', true); PERFORM pg_advisory_xact_lock(7);
                DELETE FROM item_history_entries WHERE operation_id = NEW.id;
                DELETE FROM applied_operations WHERE id = NEW.id; RETURN NEW; END $$;
         CREATE CONSTRAINT TRIGGER purge_at_commit AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION purge_at_commit();",
    )
    .execute(&pool)
    .await?;
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock(7)")
        .fetch_one(&mut *lock)
        .await?;

    use_scroll(&mut client).await?;
    wait_for_a_second_waiter(&pool, blocker).await?;
    lock.commit().await?;
    reservation(&server, account).await;
    assert_eq!(counts(&pool).await?, (0, 1));

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    assert_eq!(
        skill_list(&mut returned).await,
        [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 4, 4]
    );

    drop(returned);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

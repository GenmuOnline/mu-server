use std::future::Future;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::{PgPool, Postgres, Transaction};
use storage::AccountId;
use tokio::sync::oneshot;

use super::credentials::PASSWORD;
use super::reconcile::wait_for_session_lock;
use super::reentry::reservation;
use super::wire::Wire;
use super::wire::login_packet;
use super::{Server, Simulation, WAIT, example, login, receive, send, start, start_with_config};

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

/// Makes a spend outlast its deadline and land with its receipt already purged, once the lock is let go.
async fn purge_the_receipt_at_commit(pool: &PgPool) -> Result<(Transaction<'static, Postgres>, i32), sqlx::Error> {
    sqlx::raw_sql(
        "CREATE FUNCTION purge_at_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM set_config('lock_timeout', '0', true); PERFORM pg_advisory_xact_lock(7);
                DELETE FROM item_history_entries WHERE operation_id = NEW.id;
                DELETE FROM applied_operations WHERE id = NEW.id; RETURN NEW; END $$;
         CREATE CONSTRAINT TRIGGER purge_at_commit AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION purge_at_commit();",
    )
    .execute(pool)
    .await?;
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock(7)")
        .fetch_one(&mut *lock)
        .await?;

    Ok((lock, blocker))
}

#[sqlx::test]
async fn a_lesson_saved_without_a_receipt_is_not_answered_as_refused(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = student(&pool, address).await?;
    let (lock, blocker) = purge_the_receipt_at_commit(&pool).await?;

    use_scroll(&mut client).await?;
    wait_for_a_second_waiter(&pool, blocker).await?;
    lock.commit().await?;
    reservation(&server, account).await;
    assert_eq!(counts(&pool).await?, (0, 1));

    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    assert!(!entry_places(&mut returned).await.contains(&FIRST_CELL));
    assert_eq!(skill_list(&mut returned).await, BOTH_SKILLS);

    drop(returned);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// Energy Ball and Fire Ball in the first two places.
const BOTH_SKILLS: [u8; 11] = [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 4, 4];

/// The places the entry shows an item in.
async fn entry_places(client: &mut Wire) -> Vec<u8> {
    loop {
        let packet = receive(client).await;
        if packet.as_bytes()[0] == 0xc4 && packet.as_bytes()[3..5] == [0xf3, 0x10] {
            return packet.as_bytes()[6..].chunks(8).map(|entry| entry[0]).collect();
        }
    }
}

/// The next skill list or answer to a use, whichever comes first.
async fn list_or_answer(client: &mut Wire) -> Vec<u8> {
    loop {
        let packet = receive(client).await;
        let bytes = packet.as_bytes();
        if bytes[2..4] == [0xf3, 0x11] || bytes[2..4] == [0x26, 0xfd] || packet.code() == 0x28 {
            return bytes.to_vec();
        }
    }
}

/// Saves a skill behind the back of the world, as another writer would.
async fn teach_behind_the_world(pool: &PgPool, key: &str, position: i16) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO character_skills (character_id, skill_key, position, level)
         SELECT id, $1, $2, 0 FROM characters WHERE name = 'Knight'",
    )
    .bind(key)
    .bind(position)
    .execute(pool)
    .await?;
    Ok(())
}

#[sqlx::test]
async fn a_refusal_that_changes_the_list_shows_it_before_refusing(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    teach_behind_the_world(&pool, "fire_ball", 1).await?;

    use_scroll(&mut client).await?;
    assert_eq!(list_or_answer(&mut client).await, BOTH_SKILLS);
    assert_eq!(list_or_answer(&mut client).await[2..4], [0x26, 0xfd]);
    assert_eq!(counts(&pool).await?, (1, 1));

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_refusal_that_leaves_the_visible_list_as_it_was_sends_no_list(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = student(&pool, address).await?;
    // A wizard holds but never sees a knight's skill, so only the place it takes is news.
    teach_behind_the_world(&pool, "cyclone", 1).await?;

    use_scroll(&mut client).await?;
    assert_eq!(list_or_answer(&mut client).await[2..4], [0x26, 0xfd]);
    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x28, FIRST_CELL]);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// Takes the items table as soon as the held spend lands, so that the inventory cannot be read.
async fn lock_items_behind(
    pool: &PgPool,
    spend: Transaction<'static, Postgres>,
) -> Result<Transaction<'static, Postgres>, Box<dyn std::error::Error>> {
    let mut unreadable = pool.begin().await?;
    let reader = tokio::spawn(async move {
        sqlx::query("LOCK TABLE items").execute(&mut *unreadable).await?;
        Ok::<_, sqlx::Error>(unreadable)
    });
    wait_for_table_lock(pool, "items").await?;
    spend.commit().await?;
    Ok(reader.await??)
}

/// Leaves a saved lesson whose outcome nobody could read, with the scroll still in memory.
async fn lesson_left_in_doubt(pool: &PgPool, server: &Server, client: &mut Wire, account: AccountId) -> TestResult {
    let (lock, blocker) = purge_the_receipt_at_commit(pool).await?;
    use_scroll(client).await?;
    wait_for_a_second_waiter(pool, blocker).await?;
    let unreadable = lock_items_behind(pool, lock).await?;
    reservation(server, account).await;
    unreadable.rollback().await?;
    sqlx::raw_sql("DROP TRIGGER purge_at_commit ON applied_operations")
        .execute(pool)
        .await?;
    Ok(())
}

async fn wait_for_table_lock(pool: &PgPool, table: &str) -> TestResult {
    let waiting = "SELECT EXISTS (SELECT FROM pg_locks WHERE NOT granted AND relation = $1::regclass
                                  AND mode = 'AccessExclusiveLock')";
    tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(waiting)
            .bind(table)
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
async fn a_return_does_not_enter_while_another_holds_a_lesson_in_doubt(pool: PgPool) -> TestResult {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = student(&pool, address).await?;
    let inventory = server
        .presence
        .shared_inventory_for_test("Knight")
        .await
        .ok_or("no player")?;
    lesson_left_in_doubt(&pool, &server, &mut client, account).await?;
    assert_eq!(counts(&pool).await?, (0, 1));
    // As a death charge holds it before it has settled the earlier write.
    let charge = inventory.try_hold().ok_or("the inventory is still held")?;

    let mut early = login(address, "Player", 1).await;
    send(&mut early, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    tokio::time::timeout(WAIT, async {
        while let Ok(Some(packet)) = early.next().await {
            assert_ne!(
                packet.as_bytes().get(3..5),
                Some([0xf3, 0x10].as_slice()),
                "entered in doubt"
            );
        }
    })
    .await?;
    reservation(&server, account).await;

    drop(charge);
    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    assert!(!entry_places(&mut returned).await.contains(&FIRST_CELL));
    assert_eq!(skill_list(&mut returned).await, BOTH_SKILLS);

    drop(returned);
    drop(early);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// Reads whatever was still on its way until the world closes the connection.
async fn until_closed(client: &mut Wire) {
    tokio::time::timeout(WAIT, async { while let Ok(Some(_)) = client.next().await {} })
        .await
        .unwrap_or_else(|_| panic!("the connection must close"));
}

async fn worn_student(
    pool: &PgPool,
    server: &Server,
    address: std::net::SocketAddr,
) -> Result<Wire, Box<dyn std::error::Error>> {
    let client = student(pool, address).await?;
    server.presence.wear_weapon_for_test().await;
    Ok(client)
}

#[sqlx::test]
async fn a_selection_found_lost_while_saving_wear_discards_the_character(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let mut client = worn_student(&pool, &server, address).await?;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await?;

    use_scroll(&mut client).await?;
    until_closed(&mut client).await;

    wait_until_released(&server, &simulation, account).await;
    assert_eq!(counts(&pool).await?, (1, 0));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_rotated_token_found_while_saving_wear_leaves_the_character_to_its_owner(pool: PgPool) -> TestResult {
    let (server, simulation, address, account) = start(pool.clone(), 65_536).await?;
    let mut client = worn_student(&pool, &server, address).await?;
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(&pool)
        .await?;

    use_scroll(&mut client).await?;
    until_closed(&mut client).await;

    reservation(&server, account).await;
    assert_eq!(counts(&pool).await?, (1, 0));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn wear_that_cannot_be_saved_for_now_only_refuses_the_use(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = worn_student(&pool, &server, address).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_wear() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'not now'; END $$;
         CREATE TRIGGER refuse_wear BEFORE UPDATE OF durability ON items
             FOR EACH ROW EXECUTE FUNCTION refuse_wear();",
    )
    .execute(&pool)
    .await?;

    use_scroll(&mut client).await?;
    assert_eq!(answer(&mut client).await[2..4], [0x26, 0xfd]);
    sqlx::raw_sql("DROP TRIGGER refuse_wear ON items")
        .execute(&pool)
        .await?;
    use_scroll(&mut client).await?;

    assert_eq!(answer(&mut client).await[2..4], [0x28, FIRST_CELL]);
    assert_eq!(counts(&pool).await?, (0, 1));
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// The character left the world and nothing of it is kept for a return.
async fn wait_until_released(server: &Server, simulation: &Simulation, account: AccountId) {
    tokio::time::timeout(WAIT, async {
        while !simulation.handle.players().is_empty() || server.presence.reservation(account).await.is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("a character without a selection must not wait for a return"));
}

/// A save finds the selection lost and nobody can say whose it is until the returned transaction ends.
pub(super) async fn lose_the_selection_without_saying_whose(
    pool: &PgPool,
    trigger_the_save: impl Future<Output = Result<(), protocol::PacketError>>,
) -> Result<Transaction<'static, Postgres>, Box<dyn std::error::Error>> {
    // Uncommitted, so the save waits for the row and then reads that the character is no longer selected.
    let mut save_held = pool.begin().await?;
    let blocker = sqlx::query_scalar("UPDATE account_sessions SET character_id = NULL RETURNING pg_backend_pid()")
        .fetch_one(&mut *save_held)
        .await?;
    trigger_the_save.await?;
    wait_for_session_lock(pool, blocker).await;
    let mut sessions = pool.begin().await?;
    // Queued behind the save, so it is granted before the question that follows it.
    let queued = tokio::spawn(async move {
        sqlx::query("LOCK TABLE account_sessions IN ACCESS EXCLUSIVE MODE")
            .execute(&mut *sessions)
            .await
            .map(|_| sessions)
    });
    wait_for_table_lock(pool, "account_sessions").await?;
    save_held.commit().await?;
    Ok(queued.await??)
}

/// Selects the knight again, however many connections it takes to be let back in.
pub(super) async fn return_to_the_knight(
    address: std::net::SocketAddr,
) -> Result<(Wire, Packet), Box<dyn std::error::Error>> {
    for _ in 0..3 {
        let mut client = login(address, "Player", 1).await;
        send(&mut client, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
        let entered = tokio::time::timeout(WAIT, entry_with_its_skills(&mut client)).await?;
        if let Some(entry) = entered {
            return Ok((client, entry));
        }
    }
    Err("the knight could not come back".into())
}

/// The entry packet, once the list that ends an entry arrives; `None` if the connection closed first.
async fn entry_with_its_skills(client: &mut Wire) -> Option<Packet> {
    let mut entry = None;
    while let Ok(Some(packet)) = client.next().await {
        match packet.as_bytes().get(2..4) {
            Some([0xf3, 3]) => entry = Some(packet),
            Some([0xf3, 0x11]) => return entry,
            _ => {}
        }
    }
    None
}

/// The connection is gone and the character waits for a return.
async fn worn_student_of_an_unknown_owner(
    pool: &PgPool,
) -> Result<(Server, Simulation, std::net::SocketAddr, Transaction<'static, Postgres>), Box<dyn std::error::Error>> {
    let mut config = example()?;
    config.database.acquire_seconds = std::num::NonZeroU64::MIN;
    let (server, simulation, address, account) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut client = worn_student(pool, &server, address).await?;
    let unanswered = lose_the_selection_without_saying_whose(pool, use_scroll(&mut client)).await?;
    until_closed(&mut client).await;
    reservation(&server, account).await;
    Ok((server, simulation, address, unanswered))
}

#[sqlx::test]
async fn a_return_does_not_resume_a_selection_lost_while_its_owner_was_unknown(pool: PgPool) -> TestResult {
    let (server, simulation, address, unanswered) = worn_student_of_an_unknown_owner(&pool).await?;
    unanswered.commit().await?;

    let (returned, _) = return_to_the_knight(address).await?;

    // The unit the lost session wore down was never saved.
    assert_eq!(
        server.presence.weapon_durability_for_test().await,
        stored_axe(&pool).await?
    );
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_resumes_once_the_unknown_owner_turns_out_to_keep_the_character(pool: PgPool) -> TestResult {
    let (server, simulation, address, mut unanswered) = worn_student_of_an_unknown_owner(&pool).await?;
    sqlx::query("UPDATE account_sessions SET character_id = (SELECT id FROM characters WHERE name = 'Knight')")
        .execute(&mut *unanswered)
        .await?;
    unanswered.commit().await?;

    let (returned, _) = return_to_the_knight(address).await?;

    assert_eq!(
        server.presence.weapon_durability_for_test().await,
        stored_axe(&pool).await? - 1
    );
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_does_not_resume_over_a_revision_that_another_writer_saved(pool: PgPool) -> TestResult {
    let (server, simulation, address, mut unanswered) = worn_student_of_an_unknown_owner(&pool).await?;
    sqlx::query("UPDATE account_sessions SET character_id = (SELECT id FROM characters WHERE name = 'Knight')")
        .execute(&mut *unanswered)
        .await?;
    // The character stays where it was, so only the revision and its progress tell the difference.
    sqlx::query("UPDATE characters SET save_version = save_version + 1, experience = 7 WHERE name = 'Knight'")
        .execute(&mut *unanswered)
        .await?;
    unanswered.commit().await?;

    let (returned, entry) = return_to_the_knight(address).await?;

    assert_eq!(EnterWorld::read(&entry)?.map(|entry| entry.experience), Some(7));
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_return_overtaken_while_settling_the_doubt_leaves_the_character_to_the_new_one(pool: PgPool) -> TestResult {
    let (server, simulation, address, mut unanswered) = worn_student_of_an_unknown_owner(&pool).await?;
    sqlx::query("UPDATE account_sessions SET character_id = (SELECT id FROM characters WHERE name = 'Knight')")
        .execute(&mut *unanswered)
        .await?;
    unanswered.commit().await?;
    let worn = stored_axe(&pool).await? - 1;
    let mut overtaken = login(address, "Player", 1).await;
    let mut held = pool.begin().await?;
    sqlx::query("SELECT token FROM account_sessions FOR UPDATE")
        .execute(&mut *held)
        .await?;
    // The takeover queues first, so the return that asks after it finds its token replaced.
    let mut successor = Wire::connect(address, true, None).await?;
    receive(&mut successor).await;
    send(&mut successor, login_packet("Player", PASSWORD, b"10209", true)).await;
    wait_for_waiting_locks(&pool, 1).await?;
    send(&mut overtaken, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    wait_for_waiting_locks(&pool, 2).await?;
    held.commit().await?;
    assert_eq!(receive(&mut successor).await.as_bytes(), [0xc1, 5, 0xf1, 1, 1]);
    until_closed(&mut overtaken).await;

    send(&mut successor, Packet::short(0xf3, b"\x03Knight\0\0\0\0")?).await;
    let entered = tokio::time::timeout(WAIT, entry_with_its_skills(&mut successor)).await?;

    // The new holder keeps what the character had reached.
    assert!(entered.is_some());
    assert_eq!(server.presence.weapon_durability_for_test().await, worn);
    drop(successor);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wait_for_waiting_locks(pool: &PgPool, waiting: i64) -> Result<(), Box<dyn std::error::Error>> {
    tokio::time::timeout(WAIT, async {
        while sqlx::query_scalar::<_, i64>("SELECT count(*) FROM pg_locks WHERE NOT granted")
            .fetch_one(pool)
            .await?
            < waiting
        {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

async fn stored_axe(pool: &PgPool) -> Result<u8, Box<dyn std::error::Error>> {
    let durability: i32 = sqlx::query_scalar("SELECT durability::int4 FROM items WHERE definition = 'small_axe'")
        .fetch_one(pool)
        .await?;
    Ok(u8::try_from(durability)?)
}

use std::net::SocketAddr;
use std::path::Path;

use protocol::profiles::custom_1_02_09::game::{
    EnterWorld, Notice, NpcsAppear, ObjectsDisappear, ObjectsDisappearObject, PlayersAppear,
};
use protocol::{Packet, TextEncoding};
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::watch;
use tokio::time::timeout;

use super::reconcile::wait_for_session_lock;
use super::reentry::{enter, expect_lumen, select_knight, walk_east};
use super::wire::Wire;
use super::{Presence, Server, Simulation, WAIT, example, login, receive, receive_code, send, start_with_config};
use crate::config::{Config, MoveConfig};

const GM_REQUIRED: &str = "The player.move permission is required.";
const KNIGHT_SENDER: &[u8; 10] = b"Knight\0\0\0\0";
const NORIA_MOVE: [u8; 8] = [0xc3, 8, 0x1c, 1, 3, 175, 112, 1];
const VIEWPORT_KEY_MASK: u16 = 0x7fff;

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

#[sqlx::test]
async fn luau_travel_charges_the_selected_character_and_saves_its_destination(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;

    command(&mut traveler, b"Imposter\0\0", "/move noria").await?;
    expect_notice(&mut traveler, "You must be level 50 to travel to this map.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 133, 127, 0));

    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    let chat = Packet::short(0x00, b"Imposter\0\0/warp 3\0unused")?;
    send(&mut traveler, chat).await;
    assert_eq!(receive(&mut traveler).await.as_bytes(), NORIA_MOVE);
    assert_eq!(
        receive(&mut traveler).await.as_bytes(),
        [0xc3, 9, 0x22, 0xfe, 0, 0, 0x0b, 0xb8, 0]
    );
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));
    expect_noria_shop(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &[0, 1])?).await;
    assert!(
        timeout(std::time::Duration::from_millis(200), traveler.next())
            .await
            .is_err()
    );

    return_to_selection(&mut traveler).await?;
    let packets = select_knight(&mut traveler).await?;
    let entry = EnterWorld::read(&packets[0])?.ok_or("expected an entry packet")?;
    assert_eq!((entry.map, entry.x, entry.y, entry.zen), (3, 175, 112, 3000));
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn paid_travel_keeps_the_session_after_a_death_receipt_was_left_pending(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    let (server, simulation, address) = start_moves_with_config(&pool, open_registry(), config).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    server.presence.leave_committed_death_receipt_for_test(5000, 4900).await;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    assert_eq!(receive(&mut traveler).await.as_bytes(), NORIA_MOVE);
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 2900));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn unusable_chat_keeps_a_playing_session_with_move_commands_enabled(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    send_unusable_chat(&mut traveler).await?;
    return_to_selection(&mut traveler).await?;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn unusable_chat_keeps_a_playing_session_with_move_commands_disabled(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.commands.movement = None;
    config.client.text_encoding = TextEncoding::Utf8;
    config.presence.leave_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool, 65_536, config).await?;
    let (mut traveler, _) = enter(address).await?;
    send_unusable_chat(&mut traveler).await?;
    return_to_selection(&mut traveler).await?;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn paid_travel_preserves_the_balance_and_destination_until_admission_reopens(pool: PgPool) -> TestResult<()> {
    let registry = open_registry();
    let (server, simulation, address) = start_moves_with_admission(&pool, registry.clone()).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    registry.send_modify(|row| row.is_accepting_players = false);
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    expect_notice(&mut traveler, "The move could not be confirmed.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 133, 127, 5000));

    registry.send_modify(|row| row.is_accepting_players = true);
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    assert_eq!(receive(&mut traveler).await.as_bytes(), NORIA_MOVE);
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn paid_travel_checks_admission_again_after_waiting_for_the_database(pool: PgPool) -> TestResult<()> {
    let registry = open_registry();
    let (server, simulation, address) = start_moves_with_admission(&pool, registry.clone()).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    let (lock, blocker) = lock_traveler(&pool).await?;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    wait_for_session_lock(&pool, blocker).await;
    registry.send_modify(|row| row.is_accepting_players = false);
    lock.commit().await?;

    expect_notice(&mut traveler, "The move could not be confirmed.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 133, 127, 5000));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn luau_travel_uses_the_live_inventory_balance(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 1000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    qualify_for_travel(&pool, 5000).await?;
    server.presence.set_live_zen_for_test(5000).await;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    assert_eq!(receive(&mut traveler).await.as_bytes(), NORIA_MOVE);
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn paid_travel_saturates_the_displayed_zen_after_debiting_the_full_balance(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, i64::from(u32::MAX) + 3000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    assert_eq!(receive(&mut traveler).await.as_bytes(), NORIA_MOVE);
    assert_eq!(
        receive(&mut traveler).await.as_bytes(),
        [0xc3, 9, 0x22, 0xfe, 0xff, 0xff, 0xff, 0xff, 0]
    );
    assert_eq!(
        saved_character(&pool, "Knight").await?,
        (3, 175, 112, i64::from(u32::MAX) + 1000)
    );

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_death_during_a_paid_move_is_saved_and_charged_after_a_failed_write(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("expected the Knight")?;
    // A sequence is not rolled back, so only the first write of the condition fails.
    sqlx::raw_sql(
        "CREATE SEQUENCE condition_writes;
         CREATE FUNCTION refuse_first_condition() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF nextval('condition_writes') = 1 THEN RAISE EXCEPTION 'not yet'; END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER refuse_first_condition BEFORE UPDATE OF experience ON characters
             FOR EACH ROW EXECUTE FUNCTION refuse_first_condition();",
    )
    .execute(&pool)
    .await?;

    let (lock, blocker) = lock_traveler(&pool).await?;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    wait_for_session_lock(&pool, blocker).await;
    server.presence.kill_for_test(player).await?;
    lock.commit().await?;
    wait_for_release(&pool).await?;

    // The trip cost 2000 and the death 1 % of what was left; the fallen stand up on the map they died on.
    let (map, _, _, zen) = saved_character(&pool, "Knight").await?;
    assert_eq!((map, zen), (0, 2970));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_death_during_an_unconfirmed_payment_is_still_charged(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    // Far enough into level 50 that the death stays above the floor of the level.
    sqlx::query("UPDATE characters SET experience = 1400000 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("expected the Knight")?;

    let (lock, blocker) = lock_traveler(&pool).await?;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    wait_for_session_lock(&pool, blocker).await;
    server.presence.kill_for_test(player).await?;
    // Past the deadlines of both the payment and the question of what happened to it.
    tokio::time::sleep(std::time::Duration::from_secs(12)).await;
    lock.commit().await?;
    wait_for_release(&pool).await?;

    let (map, _, _, zen) = saved_character(&pool, "Knight").await?;
    assert_eq!((map, zen), (0, 4950));
    // A hero loses 2 % of the 82420 experience of level 50.
    let experience: i64 = sqlx::query_scalar("SELECT experience FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(experience, 1_398_352);

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wait_for_release(pool: &PgPool) -> TestResult<()> {
    timeout(std::time::Duration::from_secs(40), async {
        while sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM account_sessions WHERE character_id IS NOT NULL)",
        )
        .fetch_one(pool)
        .await?
        {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    Ok(())
}

#[sqlx::test]
async fn a_tcp_cut_during_a_blocked_payment_preserves_the_paid_destination_on_reconnect(
    pool: PgPool,
) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut traveler, _) = enter(address).await?;
    return_to_selection(&mut traveler).await?;
    qualify_for_travel(&pool, 5000).await?;
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;
    walk_east(&mut traveler).await?;

    let (lock, blocker) = lock_traveler(&pool).await?;
    command(&mut traveler, KNIGHT_SENDER, "/move noria").await?;
    wait_for_session_lock(&pool, blocker).await;
    assert!(server.presence.character_request_in_flight_for_test().await);
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 133, 127, 5000));
    drop(traveler);
    lock.commit().await?;
    wait_for_paid_disconnect(&server, &pool).await?;

    let mut returned = login(address, "Player", 1).await;
    let packets = select_knight(&mut returned).await?;
    let entry = EnterWorld::read(&packets[0])?.ok_or("expected an entry packet after reconnecting")?;
    assert_eq!((entry.map, entry.x, entry.y, entry.zen), (3, 175, 112, 3000));
    expect_noria_shop(&mut returned).await;
    return_to_selection(&mut returned).await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));

    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn malformed_staff_coordinates_get_two_notices_and_one_role_read(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut client, _) = enter(address).await?;
    let before = server.presence.staff_role_reads_for_test().await;
    timeout(WAIT, async {
        for _ in 0..2 {
            command(&mut client, KNIGHT_SENDER, "/move Alice lorencia x 2").await?;
        }
        for _ in 0..2 {
            expect_notice(&mut client, "Coordinates must be integers from 0 to 255.").await?;
        }
        assert_eq!(server.presence.staff_role_reads_for_test().await, before + 1);
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_live_game_master_can_move_a_target_until_the_database_role_is_revoked(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut staff, _) = enter(address).await?;
    let staff_character = grant_game_master(&pool).await?;
    let mut target = enter_target(address).await?;
    let target_key = seen_player(&mut staff, "Second").await?;
    seen_player(&mut target, "Knight").await?;

    command(&mut target, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    expect_notice(&mut target, GM_REQUIRED).await?;
    command(&mut staff, KNIGHT_SENDER, "/gm off").await?;
    expect_notice(&mut staff, "Staff permissions follow your character's role.").await?;
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 256 112").await?;
    expect_notice(&mut staff, "Coordinates must be integers from 0 to 255.").await?;
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 179 112").await?;
    expect_notice(&mut staff, "The destination is not walkable.").await?;

    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    assert_eq!(receive(&mut target).await.as_bytes(), NORIA_MOVE);
    expect_noria_shop(&mut target).await;
    let removed = ObjectsDisappear::read(&receive(&mut staff).await)?.ok_or("expected the target to leave the view")?;
    assert_eq!(removed.objects, [ObjectsDisappearObject { key: target_key }]);

    sqlx::query("UPDATE characters SET staff_role = NULL WHERE id = $1")
        .bind(staff_character)
        .execute(&pool)
        .await?;
    command(&mut staff, KNIGHT_SENDER, "/move Second lorencia 133 127").await?;
    expect_notice(&mut staff, GM_REQUIRED).await?;
    return_to_selection(&mut target).await?;
    assert_eq!(saved_character(&pool, "Second").await?, (3, 175, 112, 0));
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 133, 127, 0));

    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_sibling_cannot_use_staff_moves(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_moves(&pool).await?;
    let (mut client, _) = enter(address).await?;
    grant_game_master(&pool).await?;
    command(&mut client, KNIGHT_SENDER, "/move Knight lorencia 133 127").await?;
    receive_code(&mut client, 0x1c).await;
    expect_lumen(&mut client).await;

    return_to_selection(&mut client).await?;
    create_target(&mut client).await?;
    select_target(&mut client).await?;

    command(&mut client, b"Second\0\0\0\0", "/move Second noria 175 112").await?;
    expect_notice(&mut client, GM_REQUIRED).await?;

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_pending_role_revocation_refuses_a_staff_relocation(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, mut target, staff_character) = enter_staff_pair(&pool, address).await?;

    let mut revocation = pool.begin().await?;
    let blocker: i32 =
        sqlx::query_scalar("UPDATE characters SET staff_role = NULL WHERE id = $1 RETURNING pg_backend_pid()")
            .bind(staff_character)
            .fetch_one(&mut *revocation)
            .await?;
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    wait_for_session_lock(&pool, blocker).await;
    revocation.commit().await?;

    expect_notice(&mut staff, GM_REQUIRED).await?;
    return_to_selection(&mut target).await?;
    assert_eq!(saved_character(&pool, "Second").await?, (0, 133, 127, 0));

    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn staff_relocation_finishes_before_a_waiting_role_revocation(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, mut target, staff_character) = enter_staff_pair(&pool, address).await?;
    let (paused, resume) = simulation.handle.pause_next_relocation();
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    timeout(WAIT, paused).await??;

    let mut revocation = pool.begin().await?;
    let waiter: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *revocation)
        .await?;
    {
        let update = sqlx::query("UPDATE characters SET staff_role = NULL WHERE id = $1")
            .bind(staff_character)
            .execute(&mut *revocation);
        tokio::pin!(update);
        tokio::select! {
            result = &mut update => panic!("revocation finished before relocation was published: {result:?}"),
            result = wait_for_revocation_lock(&pool, waiter) => result?,
        }
        resume.send(()).map_err(|()| "relocation stopped while paused")?;
        update.await?;
    }
    revocation.commit().await?;
    assert_eq!(receive(&mut target).await.as_bytes(), NORIA_MOVE);
    expect_noria_shop(&mut target).await;
    assert!(ObjectsDisappear::read(&receive(&mut staff).await)?.is_some());
    command(&mut staff, KNIGHT_SENDER, "/move Second lorencia 133 127").await?;
    expect_notice(&mut staff, GM_REQUIRED).await?;
    return_to_selection(&mut target).await?;
    assert_eq!(saved_character(&pool, "Second").await?, (3, 175, 112, 0));

    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

pub(super) async fn wait_for_revocation_lock(pool: &PgPool, waiter: i32) -> TestResult<()> {
    timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>("SELECT cardinality(pg_blocking_pids($1)) > 0")
            .bind(waiter)
            .fetch_one(pool)
            .await?
        {
            tokio::task::yield_now().await;
        }
        Ok(())
    })
    .await?
}

async fn enter_staff_pair(pool: &PgPool, address: SocketAddr) -> TestResult<(Wire, Wire, i64)> {
    let (mut staff, _) = enter(address).await?;
    let staff_character = grant_game_master(pool).await?;
    let mut target = enter_target(address).await?;
    seen_player(&mut staff, "Second").await?;
    seen_player(&mut target, "Knight").await?;
    Ok((staff, target, staff_character))
}

async fn start_moves(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr)> {
    start_moves_with_admission(pool, open_registry()).await
}

async fn start_moves_with_admission(
    pool: &PgPool,
    registry: watch::Sender<Presence>,
) -> TestResult<(Server, Simulation, SocketAddr)> {
    start_moves_with_config(pool, registry, example()?).await
}

async fn start_revocation_race(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr)> {
    let mut config = example()?;
    // The relocation can pause while the test observes the database lock.
    config.database.acquire_seconds = (3 * WAIT.as_secs()).try_into()?;
    start_moves_with_config(pool, open_registry(), config).await
}

async fn start_moves_with_config(
    pool: &PgPool,
    registry: watch::Sender<Presence>,
    config: Config,
) -> TestResult<(Server, Simulation, SocketAddr)> {
    start_moves_arranged(pool, registry, config, |_| {}).await
}

async fn start_moves_arranged(
    pool: &PgPool,
    registry: watch::Sender<Presence>,
    mut config: Config,
    arrange: impl FnOnce(&mut content::Generation),
) -> TestResult<(Server, Simulation, SocketAddr)> {
    super::delay_resource_updates(&mut config);
    config.client.text_encoding = TextEncoding::Utf8;
    config.world.max_players = 2.try_into()?;
    config.presence.leave_seconds = 1.try_into()?;
    let mut movement = toml::from_str::<MoveConfig>(
        "
module = 'scripts/move.luau'
aliases = ['warp']
memory_bytes = 1048576
execution_milliseconds = 1000

[travel]
enabled = true
[travel.arrivals]
noria = { x = 175, y = 112 }

[staff]
enabled = true
",
    )?;
    movement.module = config.world.generation.join(movement.module);
    movement.staff.roles = Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/roles.example.toml"));
    config.commands.movement = Some(movement);
    let (server, simulation, address, _) =
        super::start_arranged(pool.clone(), 65_536, config, registry, arrange).await?;
    Ok((server, simulation, address))
}

fn open_registry() -> watch::Sender<Presence> {
    watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0
}

async fn enter_target(address: SocketAddr) -> Result<Wire, protocol::PacketError> {
    let mut client = login(address, "Other", 1).await;
    create_target(&mut client).await?;
    select_target(&mut client).await?;
    Ok(client)
}

async fn select_target(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::short(0xf3, b"\x03Second\0\0\0\0")?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(client).await.as_bytes()[3..5], &[0xf3, 0x10]);
    super::reentry::expect_no_skills(client).await;
    expect_lumen(client).await;
    Ok(())
}

async fn create_target(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::short(0xf3, b"\x01Second\0\0\0\0\x10")?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    Ok(())
}

async fn seen_player(client: &mut Wire, name: &str) -> TestResult<u16> {
    let appearance = PlayersAppear::read(&receive(client).await, TextEncoding::Ascii)?
        .ok_or("expected a player to enter the view")?;
    assert_eq!(appearance.players.len(), 1);
    assert_eq!(appearance.players[0].name, name);
    Ok(appearance.players[0].key & VIEWPORT_KEY_MASK)
}

pub(super) async fn command(
    client: &mut Wire,
    claimed_sender: &[u8; 10],
    text: &str,
) -> Result<(), protocol::PacketError> {
    let mut body = claimed_sender.to_vec();
    body.extend_from_slice(text.as_bytes());
    body.push(0);
    send(client, Packet::short(0x00, &body)?).await;
    Ok(())
}

async fn send_unusable_chat(client: &mut Wire) -> Result<(), protocol::PacketError> {
    send(client, Packet::short(0x00, b"Knight\0\0\0\0\xff\0")?).await;
    send(client, Packet::short(0x00, KNIGHT_SENDER)?).await;
    Ok(())
}

pub(super) async fn expect_notice(client: &mut Wire, text: &str) -> TestResult<()> {
    check_notice(&receive(client).await, text)
}

pub(super) fn check_notice(packet: &Packet, text: &str) -> TestResult<()> {
    let notice = Notice::read(packet, TextEncoding::Ascii)?
        .ok_or_else(|| format!("expected notice {text:?}, received {packet:?}"))?;
    assert_eq!(notice.text, text);
    Ok(())
}

async fn return_to_selection(client: &mut Wire) -> TestResult<()> {
    send(client, Packet::encrypted_short(0xf1, &[2, 1])?).await;
    expect_notice(client, "Leaving in 1 s").await?;
    assert_eq!(receive(client).await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    Ok(())
}

async fn grant_game_master(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Knight' RETURNING id")
        .fetch_one(pool)
        .await
}

async fn qualify_for_travel(pool: &PgPool, zen: i64) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE characters SET level = 50, zen = $1 WHERE name = 'Knight'")
        .bind(zen)
        .execute(pool)
        .await?;
    Ok(())
}

async fn lock_traveler(pool: &PgPool) -> Result<(Transaction<'static, Postgres>, i32), sqlx::Error> {
    let mut lock = pool.begin().await?;
    let blocker = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    Ok((lock, blocker))
}

async fn wait_for_paid_disconnect(server: &Server, pool: &PgPool) -> TestResult<()> {
    timeout(WAIT, async {
        loop {
            let stored = saved_character(pool, "Knight").await?;
            match stored {
                (3, 175, 112, 3000) if server.clients.outboxes().is_empty() => return Ok::<_, sqlx::Error>(()),
                (0, 133, 127, 5000) | (3, 175, 112, 3000) => tokio::task::yield_now().await,
                _ => panic!("the payment or position was saved incorrectly: {stored:?}"),
            }
        }
    })
    .await
    .map_err(|_| "the trip must commit and the old socket must close before reconnecting")??;
    Ok(())
}

async fn saved_character(pool: &PgPool, name: &str) -> Result<(i16, i16, i16, i64), sqlx::Error> {
    sqlx::query_as("SELECT map_number, position_x, position_y, zen FROM characters WHERE name = $1")
        .bind(name)
        .fetch_one(pool)
        .await
}

async fn expect_noria_shop(client: &mut Wire) {
    assert_eq!(
        receive(client).await.as_bytes(),
        [
            0xc2, 0, 21, 0x13, 1, 0, 3, 0, 242, 0, 0, 0, 0, 173, 125, 173, 125, 0x10, 0, 0, 0
        ]
    );
}

#[sqlx::test]
async fn a_hidden_staff_move_target_is_absent_at_lookup_and_commit(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, mut target, _) = enter_staff_pair(&pool, address).await?;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Second'")
        .execute(&pool)
        .await?;
    let (paused, resume) = simulation.handle.pause_next_relocation();
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    timeout(WAIT, paused).await??;

    command(&mut target, b"Second\0\0\0\0", "/hide").await?;
    expect_notice(&mut target, "You are hidden.").await?;
    receive_code(&mut staff, 0x14).await;
    resume.send(()).map_err(|()| "relocation stopped while paused")?;
    expect_notice(&mut staff, "The character is unavailable for travel.").await?;
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    expect_notice(&mut staff, "The character is unavailable for travel.").await?;

    assert!(
        timeout(std::time::Duration::from_millis(200), receive_code(&mut target, 0x1c))
            .await
            .is_err()
    );
    return_to_selection(&mut target).await?;
    assert_eq!(saved_character(&pool, "Second").await?, (0, 133, 127, 0));
    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_staff_move_to_a_disconnected_target_answers_as_if_it_had_hidden(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, mut target, _) = enter_staff_pair(&pool, address).await?;
    let (paused, resume) = simulation.handle.pause_next_relocation();
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    timeout(WAIT, paused).await??;
    return_to_selection(&mut target).await?;
    receive_code(&mut staff, 0x14).await;
    resume.send(()).map_err(|()| "relocation stopped while paused")?;
    expect_notice(&mut staff, "The character is unavailable for travel.").await?;
    assert_eq!(saved_character(&pool, "Second").await?, (0, 133, 127, 0));
    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn ordinary_map_travel_does_not_reveal_hidden_staff(pool: PgPool) -> TestResult<()> {
    hidden_travel(&pool, "/move noria").await
}

#[sqlx::test]
async fn moving_oneself_as_staff_does_not_reveal_hidden_staff(pool: PgPool) -> TestResult<()> {
    hidden_travel(&pool, "/move Knight noria 175 112").await
}

async fn hidden_travel(pool: &PgPool, instruction: &str) -> TestResult<()> {
    let (server, simulation, address) = start_moves(pool).await?;
    let mut staff = qualified_staff(pool, address).await?;
    let mut observer = observer_in_noria(address, &mut staff).await?;
    assert_hidden_travel(instruction, &mut staff, &mut observer).await?;
    command(&mut staff, KNIGHT_SENDER, "/unhide").await?;
    super::staff::appearance(&mut observer, "Knight").await?;
    drop((staff, observer));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn qualified_staff(pool: &PgPool, address: SocketAddr) -> TestResult<Wire> {
    let (mut staff, _) = enter(address).await?;
    return_to_selection(&mut staff).await?;
    qualify_for_travel(pool, 5_000).await?;
    grant_game_master(pool).await?;
    select_knight(&mut staff).await?;
    expect_lumen(&mut staff).await;
    Ok(staff)
}

async fn observer_in_noria(address: SocketAddr, staff: &mut Wire) -> TestResult<Wire> {
    let mut observer = enter_target(address).await?;
    super::staff::appearance(staff, "Second").await?;
    super::staff::appearance(&mut observer, "Knight").await?;
    command(staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    assert_eq!(receive_code(&mut observer, 0x1c).await.as_bytes(), NORIA_MOVE);
    expect_noria_shop(&mut observer).await;
    receive_code(staff, 0x14).await;
    Ok(observer)
}

async fn assert_hidden_travel(instruction: &str, staff: &mut Wire, observer: &mut Wire) -> TestResult<()> {
    command(staff, KNIGHT_SENDER, "/hide").await?;
    expect_notice(staff, "You are hidden.").await?;
    command(staff, KNIGHT_SENDER, instruction).await?;
    assert_eq!(receive_code(staff, 0x1c).await.as_bytes(), NORIA_MOVE);
    super::staff::appearance(staff, "Second").await?;
    assert!(
        timeout(std::time::Duration::from_millis(200), receive_code(observer, 0x12))
            .await
            .is_err()
    );
    Ok(())
}

#[sqlx::test]
async fn a_staff_move_to_a_target_that_closes_during_send_answers_as_if_it_had_hidden(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, target, _) = enter_staff_pair(&pool, address).await?;
    let (_, _, outbox) = server
        .presence
        .trade_connection_for_test("Second")
        .await
        .ok_or("online target")?;
    let (paused, resume) = simulation.handle.pause_next_relocation_send();
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    timeout(WAIT, paused).await??;
    outbox.close();
    resume.send(())?;
    expect_notice(&mut staff, "The character is unavailable for travel.").await?;
    assert_eq!(saved_character(&pool, "Second").await?, (0, 133, 127, 0));
    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}
#[sqlx::test]
async fn a_staff_move_to_a_target_whose_outbox_fills_answers_as_if_it_had_hidden(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address) = start_revocation_race(&pool).await?;
    let (mut staff, target, _) = enter_staff_pair(&pool, address).await?;
    let (_, _, outbox) = server
        .presence
        .trade_connection_for_test("Second")
        .await
        .ok_or("online target")?;
    let (paused, resume) = simulation.handle.pause_next_relocation_send();
    command(&mut staff, KNIGHT_SENDER, "/move Second noria 175 112").await?;
    timeout(WAIT, paused).await??;
    let mut batch = outbox.batch();
    batch.push(Packet::long(0x71, &vec![0; 65_530])?)?;
    resume.send(())?;
    expect_notice(&mut staff, "The character is unavailable for travel.").await?;
    assert!(outbox.is_closed());
    drop(batch);
    assert_eq!(saved_character(&pool, "Second").await?, (0, 133, 127, 0));
    drop((staff, target));
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn reputation_profile_denies_service_access_and_travel_before_payment(pool: PgPool) -> TestResult<()> {
    let (_fixture, config) = reputation_service_config("reputation-denied", true)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "murderer", 3, (116, 141)).await?;

    talk_at(&mut knight, 1).await?;
    expect_notice(&mut knight, "Your reputation bars you from this shop.").await?;
    talk_at(&mut knight, 2).await?;
    expect_notice(&mut knight, "Your reputation bars you from this vault.").await?;
    command(&mut knight, KNIGHT_SENDER, "/move noria").await?;
    expect_notice(&mut knight, "Your reputation bars you from command travel.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 116, 141, 5000));

    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn reputation_profile_can_deny_the_vault_without_denying_the_shop(pool: PgPool) -> TestResult<()> {
    let (_fixture, config) = reputation_service_config("reputation-separate", true)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "outlaw", 2, (116, 141)).await?;

    talk_at(&mut knight, 2).await?;
    expect_notice(&mut knight, "Your reputation bars you from this vault.").await?;
    talk_at(&mut knight, 1).await?;
    assert_eq!(receive_code(&mut knight, 0x30).await.as_bytes()[3], 0);

    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_world_without_pvp_keeps_reputation_services_available(pool: PgPool) -> TestResult<()> {
    let (_fixture, config) = reputation_service_config("reputation-peaceful", false)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "murderer", 3, (116, 141)).await?;

    talk_at(&mut knight, 1).await?;
    assert_eq!(receive_code(&mut knight, 0x30).await.as_bytes()[3], 0);
    receive_code(&mut knight, 0x31).await;
    send(&mut knight, Packet::short(0x31, &[])?).await;
    talk_at(&mut knight, 2).await?;
    assert_eq!(receive_code(&mut knight, 0x30).await.as_bytes()[3], 2);
    receive_code(&mut knight, 0x83).await;
    send(&mut knight, Packet::short(0x82, &[])?).await;
    command(&mut knight, KNIGHT_SENDER, "/move noria").await?;
    assert_eq!(receive_code(&mut knight, 0x1c).await.as_bytes(), NORIA_MOVE);
    assert_eq!(saved_character(&pool, "Knight").await?, (3, 175, 112, 3000));

    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn the_reputation_fixture_announces_the_sentinel_at_its_post(pool: PgPool) -> TestResult<()> {
    let (_fixture, config) = reputation_service_config("reputation-post", false)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (knight, appearance) = enter_for_reputation_services(&pool, address, "commoner", 0, (179, 116)).await?;
    let npcs = NpcsAppear::read(&appearance)?.ok_or("expected the sentinel")?.npcs;
    let sentinel = npcs.iter().find(|npc| npc.class == 400).ok_or("sentinel absent")?;
    assert_eq!(
        (sentinel.x, sentinel.y, sentinel.target_x, sentinel.target_y),
        (180, 116, 180, 116)
    );

    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn start_reputation_moves(pool: &PgPool, config: Config) -> TestResult<(Server, Simulation, SocketAddr)> {
    let mut population = config.load_generation()?;
    population.spawns.retain(|spawn| spawn.monster == "waypost_sentinel");
    assert_eq!(population.spawns.len(), 1);
    start_moves_arranged(pool, open_registry(), config, |generation| {
        generation.monsters = population.monsters;
        generation.spawns = population.spawns;
    })
    .await
}

fn reputation_service_config(label: &str, pvp: bool) -> TestResult<(super::death::GenerationCopy, Config)> {
    let fixture = super::death::GenerationCopy::of_the_packaged(label)?;
    for (file, addition) in [
        (
            "profiles/repack-1.02i.toml",
            include_str!("fixtures/reputation/profile.toml"),
        ),
        (
            "content/monsters.toml",
            include_str!("fixtures/reputation/monsters.toml"),
        ),
        ("content/spawns.toml", include_str!("fixtures/reputation/spawns.toml")),
    ] {
        let path = fixture.0.join(file);
        let original = std::fs::read_to_string(&path)?;
        std::fs::write(path, format!("{original}\n{addition}"))?;
    }
    let npcs = fixture.0.join("content/npcs.toml");
    let text = std::fs::read_to_string(&npcs)?;
    std::fs::write(npcs, text.replace("x = 147, y = 145", "x = 116, y = 141"))?;
    let mut config = example()?;
    config.world.generation.clone_from(&fixture.0);
    config.world.pvp = pvp;
    Ok((fixture, config))
}

async fn enter_for_reputation_services(
    pool: &PgPool,
    address: SocketAddr,
    rank: &str,
    murders: i32,
    cell: (i16, i16),
) -> TestResult<(Wire, Packet)> {
    let mut knight = login(address, "Player", 1).await;
    send(&mut knight, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut knight).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    qualify_for_travel(pool, 5000).await?;
    sqlx::query(
        "UPDATE characters SET position_x = $3, position_y = $4, reputation = $1, murder_count = $2 WHERE name = 'Knight'",
    )
    .bind(rank)
    .bind(murders)
    .bind(cell.0)
    .bind(cell.1)
    .execute(pool)
    .await?;
    select_knight(&mut knight).await?;
    let appearance = receive_code(&mut knight, 0x13).await;
    Ok((knight, appearance))
}

async fn talk_at(knight: &mut Wire, npc: u16) -> TestResult<()> {
    send(knight, Packet::encrypted_short(0x30, &npc.to_be_bytes())?).await;
    Ok(())
}

#[sqlx::test]
async fn paid_travel_uses_the_reputation_locked_with_the_character(pool: PgPool) -> TestResult<()> {
    travel_checks_reputation_after_waiting_for_the_row(pool, false).await
}

#[sqlx::test]
async fn free_travel_uses_the_reputation_locked_with_the_character(pool: PgPool) -> TestResult<()> {
    travel_checks_reputation_after_waiting_for_the_row(pool, true).await
}

async fn travel_checks_reputation_after_waiting_for_the_row(pool: PgPool, free: bool) -> TestResult<()> {
    let label = if free { "free-travel-rank" } else { "paid-travel-rank" };
    let (fixture, mut config) = reputation_service_config(label, true)?;
    config.database.acquire_seconds = (3 * WAIT.as_secs()).try_into()?;
    configure_free_travel(&fixture, free)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "commoner", 0, (116, 141)).await?;
    verify_travel_denial_keeps_the_saved_character(&pool, &mut knight).await?;
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn verify_travel_denial_keeps_the_saved_character(pool: &PgPool, knight: &mut Wire) -> TestResult<()> {
    let version: i64 = sqlx::query_scalar("SELECT save_version FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await?;
    change_rank_while_travel_waits(pool, knight).await?;
    expect_notice(knight, "Your reputation bars you from command travel.").await?;
    assert_eq!(saved_character(pool, "Knight").await?, (0, 116, 141, 5000));
    let after: i64 = sqlx::query_scalar("SELECT save_version FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await?;
    assert_eq!(after, version);
    Ok(())
}

fn configure_free_travel(fixture: &super::death::GenerationCopy, free: bool) -> TestResult<()> {
    if free {
        let script = fixture.0.join("scripts/move.luau");
        let text = std::fs::read_to_string(&script)?;
        std::fs::write(script, text.replace("zen = 2000", "zen = 0"))?;
    }
    Ok(())
}

async fn change_rank_while_travel_waits(pool: &PgPool, knight: &mut Wire) -> TestResult<()> {
    let (mut lock, blocker) = lock_traveler(pool).await?;
    command(knight, KNIGHT_SENDER, "/move noria").await?;
    wait_for_session_lock(pool, blocker).await;
    sqlx::query("UPDATE characters SET reputation = 'murderer', murder_count = 3 WHERE name = 'Knight'")
        .execute(&mut *lock)
        .await?;
    lock.commit().await?;

    Ok(())
}

#[sqlx::test]
async fn a_rank_confirmed_during_vault_opening_refuses_publication_and_releases_the_reservation(
    pool: PgPool,
) -> TestResult<()> {
    use crate::world_thread::ToWorld;

    let (_fixture, mut config) = reputation_service_config("vault-opening-rank", true)?;
    config.database.acquire_seconds = (3 * WAIT.as_secs()).try_into()?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "commoner", 0, (116, 141)).await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("not playing")?;
    let mut lock = pool.begin().await?;
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM account_sessions FOR UPDATE")
        .fetch_one(&mut *lock)
        .await?;
    talk_at(&mut knight, 2).await?;
    wait_for_session_lock(&pool, blocker).await;
    simulation.handle.send(ToWorld::ReputationConfirmed {
        player,
        rank: game::Reputation::Outlaw,
    })?;
    simulation.handle.position(player).await.ok_or("not in world")?;
    lock.commit().await?;

    check_notice(
        &receive_code(&mut knight, 0x0d).await,
        "Your reputation bars you from this vault.",
    )?;
    simulation.handle.send(ToWorld::ReputationConfirmed {
        player,
        rank: game::Reputation::Warned,
    })?;
    simulation.handle.position(player).await.ok_or("not in world")?;
    talk_at(&mut knight, 2).await?;
    assert_eq!(receive_code(&mut knight, 0x30).await.as_bytes()[3], 2);

    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn travel_restricts_the_effective_rank_after_entry_normalization(pool: PgPool) -> TestResult<()> {
    let (fixture, config) = reputation_service_config("travel-normalized-rank", true)?;
    let profile = fixture.0.join("profiles/repack-1.02i.toml");
    let text = std::fs::read_to_string(&profile)?;
    std::fs::write(
        profile,
        text.replace("deny_travel = [\"murderer\"]", "deny_travel = [\"hero\"]"),
    )?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "commoner", 0, (116, 141)).await?;
    command(&mut knight, KNIGHT_SENDER, "/move noria").await?;
    expect_notice(&mut knight, "Your reputation bars you from command travel.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 116, 141, 5000));
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_uncertain_reputation_write_cannot_authorize_travel(pool: PgPool) -> TestResult<()> {
    let (_fixture, config) = reputation_service_config("travel-uncertain-rank", true)?;
    let (server, simulation, address) = start_reputation_moves(&pool, config).await?;
    let (mut knight, _) = enter_for_reputation_services(&pool, address, "outlaw", 2, (116, 141)).await?;
    let ledger = server.presence.reputation_for_test("Knight").await;
    ledger.writing.lock().await.uncertain = Some(storage::StoredReputation {
        rank: "murderer".into(),
        murders: 3,
        progress: 0,
    });
    command(&mut knight, KNIGHT_SENDER, "/move noria").await?;
    expect_notice(&mut knight, "The move could not be confirmed.").await?;
    assert_eq!(saved_character(&pool, "Knight").await?, (0, 116, 141, 5000));
    ledger.writing.lock().await.uncertain = None;
    drop(knight);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

//! Staff marks, visibility and monster behavior observed over TCP.

use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::time::Duration;

use game::{Cell, MapNumber, Spawn, SpawnFacing};
use protocol::profiles::custom_1_02_09::game::{ObjectsDisappear, PlayersAppear};
use protocol::{Packet, TextEncoding};
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::timeout;

use super::moves::{command, expect_notice};
use super::reentry::{reservation, select_knight};
use super::wire::Wire;
use super::{Presence, Server, Simulation, WAIT, example, login, receive, receive_code, send, start_arranged};

mod audit;

const ATTACK_RESULT: u8 = 0xd7;
/// Covers several decision pulses and more than one attack interval of the monster.
const QUIET: Duration = Duration::from_secs(3);

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

#[sqlx::test]
async fn a_moderator_is_struck_like_any_player(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool, false).await?;
    let mut client = create_knight(&pool, address).await?;
    set_knight_role(&pool, Some("moderator")).await?;
    select_knight(&mut client).await?;

    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_game_master_character_is_left_alone(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool, false).await?;
    let mut client = create_knight(&pool, address).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut client).await?;

    assert_left_alone(&mut client).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_return_reads_the_role_again(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account) = start_beside_a_monster(&pool, false).await?;
    let mut client = create_knight(&pool, address).await?;
    select_knight(&mut client).await?;
    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    reservation(&server, account).await;

    set_knight_role(&pool, Some("game_master")).await?;
    let mut client = return_to_the_knight(address).await?;
    assert_left_alone(&mut client).await;
    drop(client);
    reservation(&server, account).await;

    set_knight_role(&pool, None).await?;
    let mut client = return_to_the_knight(address).await?;
    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

/// A world whose only monster stands one cell east of where the knight is put.
async fn start_beside_a_monster(
    pool: &PgPool,
    hunt_game_masters: bool,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId)> {
    let mut config = example()?;
    config.world.max_players = std::num::NonZeroU32::MIN;
    config.world.staff_role_check_seconds = 1.try_into()?;
    if !hunt_game_masters {
        config.world.content_settings =
            Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shared/original-monster-hunt.toml"));
    }
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    start_arranged(pool.clone(), 65_536, config, registry, |generation| {
        let den = Cell { x: 181, y: 127 };
        generation.monsters = vec![crate::test_monsters::bull_fighter()];
        generation.spawns = vec![Spawn {
            id: None,
            monster: "bull_fighter".into(),
            map: MapNumber(0),
            start: den,
            end: den,
            distance: 0,
            facing: SpawnFacing::from(0),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        }];
    })
    .await
}

async fn set_knight_role(pool: &PgPool, role: Option<&str>) -> Result<(), sqlx::Error> {
    let updated = sqlx::query("UPDATE characters SET staff_role = $1 WHERE name = 'Knight'")
        .bind(role)
        .execute(pool)
        .await?;
    assert_eq!(updated.rows_affected(), 1);
    Ok(())
}

/// Creates the knight outside the town, beside the monster.
async fn create_knight(pool: &PgPool, address: SocketAddr) -> TestResult<Wire> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET map_number = 0, position_x = 180, position_y = 127 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    Ok(client)
}

async fn return_to_the_knight(address: SocketAddr) -> TestResult<Wire> {
    let mut client = login(address, "Player", 1).await;
    select_knight(&mut client).await?;
    Ok(client)
}

/// No blow reaches the client for a while; a closed connection would be a failure, not silence.
async fn assert_left_alone(client: &mut Wire) {
    let struck = timeout(QUIET, receive_code(client, ATTACK_RESULT)).await;
    assert!(struck.is_err(), "a monster struck a game master");
}

async fn stop(server: Server, simulation: Simulation) {
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn world_entry_marks_game_masters_and_administrators(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account) = start_beside_a_monster(&pool, false).await?;
    let mut client = create_knight(&pool, address).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    assert_eq!(select_knight(&mut client).await?[0].as_bytes()[45], 0x08);

    for (role, mark) in [(Some("administrator"), 8), (Some("moderator"), 0), (None, 0)] {
        drop(client);
        reservation(&server, account).await;
        set_knight_role(&pool, role).await?;
        client = login(address, "Player", 1).await;
        let packets = select_knight(&mut client).await?;
        assert_eq!(packets[0].as_bytes()[45], mark, "role {role:?}");
    }

    drop(client);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn observers_receive_the_game_master_effect_bit(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_staff_world(&pool).await?;
    let mut staff = create_nearby(address, "Player", b"Knight\0\0\0\0").await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;

    assert_eq!(
        &appearance(&mut observer, "Knight").await?.as_bytes()[29..33],
        &[0, 0, 0, 1]
    );
    assert_eq!(
        &appearance(&mut staff, "Second").await?.as_bytes()[29..33],
        &[0, 0, 0, 0]
    );

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn hide_keeps_the_staff_view_and_unhide_restores_the_observers_view(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_staff_world(&pool).await?;
    sqlx::query("INSERT INTO accounts (login_name, password_hash) SELECT 'Third', password_hash FROM accounts WHERE login_name = 'Other'")
        .execute(&pool)
        .await?;
    let sender = b"Knight\0\0\0\0";
    let mut staff = create_nearby(address, "Player", sender).await?;
    set_knight_role(&pool, Some("administrator")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    let seen = appearance(&mut observer, "Knight").await?;
    let key = u16::from_be_bytes([seen.as_bytes()[5] & 0x7f, seen.as_bytes()[6]]);

    command(&mut staff, sender, "/hide").await?;
    let disappeared = receive_code(&mut observer, 0x14).await;
    let removed = ObjectsDisappear::read(&disappeared)?.ok_or("expected disappearance")?;
    assert_eq!(
        removed.objects.iter().map(|object| object.key).collect::<Vec<_>>(),
        [key]
    );

    let mut third = enter_nearby(address, "Third", b"Third\0\0\0\0\0").await?;
    appearance(&mut staff, "Third").await?;
    assert_no_appearance(&mut third, "Knight").await?;

    command(&mut staff, sender, "/unhide").await?;
    appearance(&mut observer, "Knight").await?;
    appearance(&mut third, "Knight").await?;

    drop((staff, observer, third));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_player_without_a_level_cannot_hide(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_staff_world(&pool).await?;
    let sender = b"Knight\0\0\0\0";
    let mut player = enter_nearby(address, "Player", sender).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut observer, "Knight").await?;
    appearance(&mut player, "Second").await?;

    command(&mut player, sender, "/hide").await?;
    expect_notice(&mut player, "Only game masters and administrators can hide.").await?;
    assert!(
        timeout(Duration::from_millis(200), receive_code(&mut observer, 0x14))
            .await
            .is_err()
    );

    drop((player, observer));
    stop(server, simulation).await;
    Ok(())
}

async fn start_staff_world(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId)> {
    let mut config = example()?;
    config.world.max_players = 3.try_into()?;
    config.world.staff_role_check_seconds = 1.try_into()?;
    config.commands.movement = None;
    start_staff_world_with(pool, config).await
}

async fn start_staff_world_with(
    pool: &PgPool,
    config: crate::config::Config,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId)> {
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, account) = start_arranged(pool.clone(), 65_536, config, registry, |generation| {
        generation.spawns.clear();
    })
    .await?;
    Ok((server, simulation, address, account))
}

async fn create_nearby(address: SocketAddr, account: &str, name: &[u8; 10]) -> TestResult<Wire> {
    let mut client = login(address, account, 1).await;
    let create = [&[1][..], name, &[0x10]].concat();
    send(&mut client, Packet::short(0xf3, &create)?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    Ok(client)
}

async fn enter_nearby(address: SocketAddr, account: &str, name: &[u8; 10]) -> TestResult<Wire> {
    let mut client = create_nearby(address, account, name).await?;
    enter_named(&mut client, name).await?;
    Ok(client)
}

async fn enter_named(client: &mut Wire, name: &[u8; 10]) -> TestResult<()> {
    send(client, Packet::short(0xf3, &[&[3][..], name].concat())?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(client).await.as_bytes()[3..5], &[0xf3, 0x10]);
    super::reentry::expect_no_skills(client).await;
    Ok(())
}

pub(super) async fn appearance(client: &mut Wire, name: &str) -> TestResult<Packet> {
    loop {
        let packet = receive_code(client, 0x12).await;
        let players = PlayersAppear::read(&packet, TextEncoding::Ascii)?.ok_or("expected player appearance")?;
        if players.players.iter().any(|player| player.name == name) {
            assert_eq!(players.players.len(), 1);
            return Ok(packet);
        }
    }
}

async fn assert_no_appearance(client: &mut Wire, name: &str) -> TestResult<()> {
    let seen = timeout(Duration::from_millis(200), appearance(client, name)).await;
    assert!(seen.is_err(), "{name} appeared in the viewport");
    Ok(())
}

#[sqlx::test]
async fn the_bundled_profile_lets_a_monster_strike_the_visible_game_master(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool, true).await?;
    let mut client = create_knight(&pool, address).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut client).await?;

    receive_code(&mut client, ATTACK_RESULT).await;

    drop(client);
    stop(server, simulation).await;
    Ok(())
}

const KNIGHT: &[u8; 10] = b"Knight\0\0\0\0";

async fn staff_pair(
    pool: &PgPool,
    role: Option<&str>,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId, Wire, Wire)> {
    staff_pair_with_period(pool, role, 1).await
}

async fn staff_pair_with_period(
    pool: &PgPool,
    role: Option<&str>,
    seconds: u32,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId, Wire, Wire)> {
    let mut config = example()?;
    config.world.max_players = 3.try_into()?;
    config.world.staff_role_check_seconds = seconds.try_into()?;
    config.commands.movement = None;
    let (server, simulation, address, account) = start_staff_world_with(pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(pool, role).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut staff, "Second").await?;
    appearance(&mut observer, "Knight").await?;
    Ok((server, simulation, address, account, staff, observer))
}

async fn await_staff_reservation(server: &Server, account: storage::AccountId) -> TestResult<()> {
    timeout(WAIT, async {
        while server.presence.reservation(account).await.is_none() {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    Ok(())
}

#[sqlx::test]
async fn observers_get_the_new_mark_in_both_directions_after_a_return(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account, mut staff, mut observer) =
        staff_pair(&pool, Some("game_master")).await?;

    for (role, mark) in [(None, 0), (Some("administrator"), 1)] {
        drop(staff);
        await_staff_reservation(&server, account).await?;
        set_knight_role(&pool, role).await?;
        staff = login(address, "Player", 1).await;
        let intro = select_knight(&mut staff).await?;
        assert_eq!(intro[0].as_bytes()[45], mark * 8);
        receive_code(&mut observer, 0x14).await;
        let shown = appearance(&mut observer, "Knight").await?;
        assert_eq!(&shown.as_bytes()[29..33], &[0, 0, 0, mark]);
    }

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hidden_character_can_unhide_after_its_role_is_revoked(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) =
        staff_pair_with_period(&pool, Some("game_master"), 60).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    receive_code(&mut observer, 0x14).await;
    set_knight_role(&pool, None).await?;

    command(&mut staff, KNIGHT, "/unhide").await?;
    appearance(&mut observer, "Knight").await?;

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hidden_character_returns_visible_after_its_role_is_revoked(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account, mut staff, mut observer) =
        staff_pair(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    receive_code(&mut observer, 0x14).await;
    drop(staff);
    await_staff_reservation(&server, account).await?;
    set_knight_role(&pool, None).await?;

    let staff = return_to_the_knight(address).await?;
    assert_eq!(
        &appearance(&mut observer, "Knight").await?.as_bytes()[29..33],
        &[0, 0, 0, 0]
    );

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hide_waiting_for_revocation_is_refused(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) =
        staff_pair_with_period(&pool, Some("game_master"), 60).await?;
    let mut revocation = pool.begin().await?;
    let blocker: i32 =
        sqlx::query_scalar("UPDATE characters SET staff_role = NULL WHERE name = 'Knight' RETURNING pg_backend_pid()")
            .fetch_one(&mut *revocation)
            .await?;

    command(&mut staff, KNIGHT, "/hide").await?;
    tokio::select! {
        packet = receive_code(&mut staff, 0x0d) => panic!("hide answered before revocation committed: {packet:?}"),
        () = super::reconcile::wait_for_session_lock(&pool, blocker) => {}
    }
    revocation.commit().await?;
    expect_notice(&mut staff, "Only game masters and administrators can hide.").await?;
    assert!(
        timeout(Duration::from_millis(200), receive_code(&mut observer, 0x14))
            .await
            .is_err()
    );

    set_knight_role(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    timeout(WAIT, set_knight_role(&pool, Some("game_master"))).await??;

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hidden_trade_peer_is_answered_as_absent(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    let removed = receive_code(&mut observer, 0x14).await;
    let key = &removed.as_bytes()[4..6];

    send(&mut observer, Packet::encrypted_short(0x36, key)?).await;
    let invitation = timeout(Duration::from_millis(200), receive_code(&mut staff, 0x36)).await;
    assert!(invitation.is_err(), "the hidden peer received a trade invitation");
    assert!(
        timeout(Duration::from_millis(200), receive_code(&mut observer, 0x37))
            .await
            .is_err()
    );

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn connected_staff_retains_no_mark_after_sql_revokes_its_role(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, staff, mut observer) = staff_pair(&pool, Some("game_master")).await?;
    set_knight_role(&pool, None).await?;
    timeout(WAIT, async {
        receive_code(&mut observer, 0x14).await;
        assert_eq!(&appearance(&mut observer, "Knight").await?.as_bytes()[29..33], &[0; 4]);
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn connected_player_gets_a_mark_after_sql_grants_a_role(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, staff, mut observer) = staff_pair(&pool, None).await?;
    set_knight_role(&pool, Some("administrator")).await?;
    timeout(WAIT, async {
        receive_code(&mut observer, 0x14).await;
        assert_eq!(
            &appearance(&mut observer, "Knight").await?.as_bytes()[29..33],
            &[0, 0, 0, 1]
        );
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await??;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn connected_hidden_staff_reappears_after_sql_revokes_its_role(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    set_knight_role(&pool, None).await?;
    let shown = timeout(WAIT, appearance(&mut observer, "Knight")).await??;
    assert_eq!(&shown.as_bytes()[29..33], &[0; 4]);
    expect_notice(&mut staff, "You are visible: your staff level changed.").await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hidden_game_master_stays_absent_to_observers_after_returning(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account, mut staff, mut observer) =
        staff_pair(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    drop(staff);
    await_staff_reservation(&server, account).await?;
    assert_no_appearance(&mut observer, "Knight").await?;
    let staff = return_to_the_knight(address).await?;
    assert_no_appearance(&mut observer, "Knight").await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn after_the_grace_a_hidden_character_enters_visible(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.world.max_players = 2.try_into()?;
    config.presence.reconnect_seconds = 1.try_into()?;
    config.presence.safe_zone_seconds = 1.try_into()?;
    let (server, simulation, address, account) = start_staff_world_with(&pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut observer, "Knight").await?;
    appearance(&mut staff, "Second").await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    drop(staff);
    await_staff_reservation(&server, account).await?;
    timeout(WAIT, async {
        while server.presence.reservation(account).await.is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    let staff = return_to_the_knight(address).await?;
    assert_eq!(
        &appearance(&mut observer, "Knight").await?.as_bytes()[29..33],
        &[0, 0, 0, 1]
    );
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn hide_waits_for_revocation_and_the_periodic_check_updates_the_mark(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair(&pool, Some("game_master")).await?;
    let mut revocation = pool.begin().await?;
    let blocker = sqlx::query_scalar::<_, i32>(
        "UPDATE characters SET staff_role = NULL WHERE name = 'Knight' RETURNING pg_backend_pid()",
    )
    .fetch_one(&mut *revocation)
    .await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    super::reconcile::wait_for_session_lock(&pool, blocker).await;
    assert!(
        timeout(Duration::from_millis(100), receive_code(&mut staff, 0x0d))
            .await
            .is_err()
    );
    revocation.commit().await?;

    expect_notice(&mut staff, "Only game masters and administrators can hide.").await?;
    receive_code(&mut observer, 0x14).await;
    assert_eq!(&appearance(&mut observer, "Knight").await?.as_bytes()[29..33], &[0; 4]);
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_monster_can_choose_revealed_staff_after_revocation(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool, false).await?;
    let mut staff = create_knight(&pool, address).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    receive_code(&mut staff, 0x13).await;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    set_knight_role(&pool, None).await?;
    timeout(WAIT, receive_code(&mut staff, ATTACK_RESULT)).await?;
    drop(staff);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_hide_that_expires_after_the_world_checks_cannot_hide_later(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.world.max_players = 2.try_into()?;
    config.world.staff_role_check_seconds = 60.try_into()?;
    config.database.acquire_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_staff_world_with(&pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut staff, "Second").await?;
    appearance(&mut observer, "Knight").await?;

    let (paused, release) = simulation.handle.pause_next_visibility();
    command(&mut staff, KNIGHT, "/hide").await?;
    timeout(WAIT, paused).await??;
    expect_notice(&mut staff, "Could not change your visibility.").await?;
    timeout(WAIT, set_knight_role(&pool, None)).await??;
    release.send(())?;
    simulation.handle.marked_staff(WAIT).await?;
    assert!(
        timeout(Duration::from_millis(250), receive_code(&mut observer, 0x14))
            .await
            .is_err()
    );
    assert!(
        timeout(Duration::from_millis(250), receive_code(&mut staff, 0x0d))
            .await
            .is_err()
    );

    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_stalled_visibility_request_expires_and_releases_the_role_lock(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.world.max_players = 2.try_into()?;
    config.database.acquire_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_staff_world_with(&pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut observer, "Knight").await?;
    appearance(&mut staff, "Second").await?;
    let (reached, paused) = tokio::sync::oneshot::channel();
    let (release, resume) = std::sync::mpsc::channel();
    simulation
        .handle
        .send(crate::world_thread::ToWorld::Pause { reached, resume })?;
    timeout(WAIT, paused).await??;

    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "Could not change your visibility.").await?;
    timeout(WAIT, set_knight_role(&pool, Some("game_master"))).await??;
    release.send(())?;
    simulation.handle.marked_staff(WAIT).await?;
    assert!(
        timeout(Duration::from_millis(250), receive_code(&mut observer, 0x14))
            .await
            .is_err()
    );
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn accepting_a_trade_after_the_inviter_hid_does_not_open_it(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_staff_world(&pool).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    let shown = appearance(&mut staff, "Second").await?;
    let staff_key = [shown.as_bytes()[5] & 0x7f, shown.as_bytes()[6]];
    appearance(&mut observer, "Knight").await?;
    send(&mut staff, Packet::encrypted_short(0x36, &staff_key)?).await;
    receive_code(&mut observer, 0x36).await;
    command(&mut staff, KNIGHT, "/hide").await?;
    receive_code(&mut staff, 0x3d).await;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    send(&mut observer, Packet::short(0x37, &[1])?).await;
    assert!(
        timeout(Duration::from_millis(200), receive_code(&mut observer, 0x37))
            .await
            .is_err()
    );
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_sealed_trade_refuses_to_hide_with_a_settlement_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, mut staff, mut observer, lease) = uncertain_trade(&pool, 10).await?;
    release_first_retry(&lease).await?;
    wait_for_trade_success(&mut staff).await?;
    wait_for_trade_success(&mut observer).await?;
    receive_code(&mut staff, 0xf3).await;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

async fn release_first_retry(lease: &crate::presence::TradeLease) -> TestResult<()> {
    timeout(Duration::from_secs(15), lease.1.first_retry.notified()).await?;
    lease.1.uncertain.store(false, std::sync::atomic::Ordering::Release);
    lease.1.release.notify_one();
    Ok(())
}

async fn wait_for_trade_success(client: &mut Wire) -> TestResult<()> {
    let packet = timeout(Duration::from_secs(15), async {
        while let Some(packet) = client.next().await? {
            if packet.code() == 0x3d {
                return Ok::<_, std::io::Error>(Some(packet));
            }
        }
        Ok(None)
    })
    .await??
    .ok_or("connection closed before the trade result")?;
    assert_eq!(packet.as_bytes()[3], 1);
    Ok(())
}

#[sqlx::test]
async fn an_uncertain_trade_closes_its_connections_before_returning_offers(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, mut staff, mut observer, lease) = uncertain_trade(&pool, 2).await?;
    let (player, index, outbox) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    assert!(timeout(WAIT, staff.next()).await??.is_none());
    assert!(timeout(WAIT, observer.next()).await??.is_none());
    check_trade_release(&pool, &simulation, &lease, (player, index, outbox)).await?;
    check_returned_balances(address).await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_rolled_back_trade_remains_reserved_until_reconciliation(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, mut staff, mut observer) = trade_world_with(&pool, 2, [90, 10]).await?;
    sqlx::raw_sql(
        "CREATE FUNCTION rollback_trade() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             IF cardinality(NEW.character_ids) = 2 THEN RAISE EXCEPTION 'roll back this trade'; END IF;
             RETURN NEW;
         END $$;
         CREATE TRIGGER rollback_trade BEFORE INSERT ON applied_operations
         FOR EACH ROW EXECUTE FUNCTION rollback_trade()",
    )
    .execute(&pool)
    .await?;
    let lease = begin_uncertain_trade(&server, &simulation, &mut staff, &mut observer).await?;
    let actor = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    submit_zen_trade(&mut staff, &mut observer).await?;
    timeout(WAIT, async {
        while !lease.is_sealed() {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    assert!(timeout(WAIT, staff.next()).await??.is_none());
    assert!(timeout(WAIT, observer.next()).await??.is_none());
    check_trade_release(&pool, &simulation, &lease, actor).await?;
    check_returned_balances(address).await?;
    stop(server, simulation).await;
    Ok(())
}

async fn check_trade_release(
    pool: &PgPool,
    simulation: &Simulation,
    lease: &crate::presence::TradeLease,
    (player, index, outbox): (game::PlayerId, u16, runtime::Outbox),
) -> TestResult<()> {
    assert!(
        simulation
            .handle
            .trade_peers(player, index, outbox.clone())
            .await
            .is_some()
    );
    assert_eq!(stored_zen(pool).await?, [90, 10]);
    release_first_retry(lease).await?;
    timeout(WAIT, async {
        while simulation
            .handle
            .trade_peers(player, index, outbox.clone())
            .await
            .is_some()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await?;
    assert_eq!(stored_zen(pool).await?, [90, 10]);
    Ok(())
}

async fn check_returned_balances(address: SocketAddr) -> TestResult<()> {
    for (account, name, zen) in [("Player", KNIGHT, 90u32), ("Other", b"Second\0\0\0\0", 10)] {
        let mut client = login(address, account, 1).await;
        send(&mut client, Packet::short(0xf3, &[&[3][..], name].concat())?).await;
        let entry = receive(&mut client).await;
        assert_eq!(&entry.as_bytes()[2..4], &[0xf3, 3]);
        assert_eq!(&entry.as_bytes()[40..44], &zen.to_le_bytes());
    }
    Ok(())
}

#[sqlx::test]
async fn an_uncertain_trade_cut_preserves_both_unsaved_walks(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, mut staff, mut observer) = trade_world_with(&pool, 2, [100, 0]).await?;
    let shown = appearance(&mut staff, "Second").await?;
    let key = [shown.as_bytes()[5] & 0x7f, shown.as_bytes()[6]];
    appearance(&mut observer, "Knight").await?;
    super::reentry::walk_east(&mut staff).await?;
    receive_code(&mut observer, 0xd3).await;
    super::reentry::walk_east(&mut observer).await?;
    let lease = open_held_trade(&server, &simulation, &mut staff, &mut observer, key).await?;
    submit_zen_trade(&mut staff, &mut observer).await?;
    wait_for_uncertain_trade(&pool, &mut staff).await?;
    assert!(timeout(WAIT, staff.next()).await??.is_none());
    assert!(timeout(WAIT, observer.next()).await??.is_none());
    release_first_retry(&lease).await?;
    drop((staff, observer));
    for (account, name) in [("Player", KNIGHT), ("Other", b"Second\0\0\0\0")] {
        let mut returned = login(address, account, 1).await;
        send(&mut returned, Packet::short(0xf3, &[&[3][..], name].concat())?).await;
        let entry = receive(&mut returned).await;
        assert_eq!(&entry.as_bytes()[2..6], &[0xf3, 3, 134, 127]);
    }
    stop(server, simulation).await;
    let saved = sqlx::query_as::<_, (i16, i16, i64)>(
        "SELECT position_x, position_y, zen FROM characters WHERE name IN ('Knight', 'Second') ORDER BY name",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(saved, [(134, 127, 90), (134, 127, 10)]);
    Ok(())
}

#[sqlx::test]
async fn an_uncertain_trade_cut_preserves_a_pending_death_charge(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, mut staff, mut observer) = trade_world_with(&pool, 2, [200, 0]).await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    let lease = begin_uncertain_trade(&server, &simulation, &mut staff, &mut observer).await?;
    submit_zen_trade(&mut staff, &mut observer).await?;
    wait_for_uncertain_trade(&pool, &mut staff).await?;
    super::death::kill(&simulation, player).await?;
    receive_code(&mut staff, 0x17).await;
    receive_code(&mut observer, 0x17).await;
    wait_for_trade_cut(&mut staff).await?;
    wait_for_trade_cut(&mut observer).await?;
    release_first_retry(&lease).await?;
    timeout(WAIT, async {
        while stored_zen(&pool).await? != [189, 10] {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    stop(server, simulation).await;
    assert_eq!(stored_zen(&pool).await?, [189, 10]);
    Ok(())
}

async fn wait_for_trade_cut(wire: &mut Wire) -> TestResult<()> {
    timeout(WAIT, async {
        while let Some(packet) = wire.next().await? {
            assert_ne!(packet.code(), 0x3d, "offers were returned before reconciliation");
        }
        Ok::<_, std::io::Error>(())
    })
    .await??;
    Ok(())
}

async fn stored_zen(pool: &PgPool) -> Result<Vec<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT zen FROM characters WHERE name IN ('Knight', 'Second') ORDER BY name")
        .fetch_all(pool)
        .await
}

async fn uncertain_trade(
    pool: &PgPool,
    acquire: u64,
) -> TestResult<(
    Server,
    Simulation,
    SocketAddr,
    Wire,
    Wire,
    std::sync::Arc<crate::presence::TradeLease>,
)> {
    let (server, simulation, address, mut staff, mut observer) = trade_world_with(pool, acquire, [100, 0]).await?;
    let lease = begin_uncertain_trade(&server, &simulation, &mut staff, &mut observer).await?;
    submit_zen_trade(&mut staff, &mut observer).await?;
    wait_for_uncertain_trade(pool, &mut staff).await?;
    Ok((server, simulation, address, staff, observer, lease))
}

async fn trade_world_with(
    pool: &PgPool,
    acquire: u64,
    zen: [i64; 2],
) -> TestResult<(Server, Simulation, SocketAddr, Wire, Wire)> {
    let mut config = example()?;
    config.database.acquire_seconds = acquire.try_into()?;
    config.world.staff_role_check_seconds = 60.try_into()?;
    config.presence.reconnect_seconds = 1.try_into()?;
    config.presence.safe_zone_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_staff_world_with(pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    sqlx::query("UPDATE characters SET zen = $1, staff_role = 'game_master' WHERE name = 'Knight'")
        .bind(zen[0])
        .execute(pool)
        .await?;
    select_knight(&mut staff).await?;
    let mut observer = create_nearby(address, "Other", b"Second\0\0\0\0").await?;
    sqlx::query("UPDATE characters SET zen = $1 WHERE name = 'Second'")
        .bind(zen[1])
        .execute(pool)
        .await?;
    enter_named(&mut observer, b"Second\0\0\0\0").await?;
    Ok((server, simulation, address, staff, observer))
}

async fn begin_uncertain_trade(
    server: &Server,
    simulation: &Simulation,
    staff: &mut Wire,
    observer: &mut Wire,
) -> TestResult<std::sync::Arc<crate::presence::TradeLease>> {
    let shown = appearance(staff, "Second").await?;
    let observer_key = [shown.as_bytes()[5] & 0x7f, shown.as_bytes()[6]];
    appearance(observer, "Knight").await?;
    open_held_trade(server, simulation, staff, observer, observer_key).await
}

async fn open_held_trade(
    server: &Server,
    simulation: &Simulation,
    staff: &mut Wire,
    observer: &mut Wire,
    observer_key: [u8; 2],
) -> TestResult<std::sync::Arc<crate::presence::TradeLease>> {
    send(staff, Packet::encrypted_short(0x36, &observer_key)?).await;
    receive_code(observer, 0x36).await;
    send(observer, Packet::short(0x37, &[1])?).await;
    receive_code(staff, 0x37).await;
    receive_code(observer, 0x37).await;
    let (player, index, outbox) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    let peers = simulation
        .handle
        .trade_peers(player, index, outbox)
        .await
        .ok_or("open trade")?;
    let lease = peers.lease.ok_or("trade reservation")?;
    use std::sync::atomic::Ordering::Relaxed;
    lease.1.uncertain.store(true, Relaxed);

    Ok(lease)
}

async fn submit_zen_trade(staff: &mut Wire, observer: &mut Wire) -> TestResult<()> {
    send(staff, Packet::short(0x3a, &[0, 10, 0, 0, 0])?).await;
    receive_code(staff, 0x3a).await;
    receive_code(observer, 0x3b).await;
    send(staff, Packet::encrypted_short(0x3c, &[1])?).await;
    receive_code(observer, 0x3c).await;
    send(observer, Packet::encrypted_short(0x3c, &[1])?).await;
    receive_code(staff, 0x3c).await;

    Ok(())
}

async fn wait_for_uncertain_trade(pool: &PgPool, staff: &mut Wire) -> TestResult<()> {
    timeout(WAIT, async {
        while sqlx::query_scalar::<_, i64>("SELECT zen FROM characters WHERE name = 'Second'")
            .fetch_one(pool)
            .await?
            != 10
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    command(staff, KNIGHT, "/hide").await?;
    expect_notice(staff, "Your trade is being settled. Try again in a moment.").await?;
    Ok(())
}

#[sqlx::test]
async fn refresh_does_not_lock_characters_whose_staff_mark_matches_the_database(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, staff, observer) = staff_pair_with_period(&pool, Some("game_master"), 60).await?;
    let mut held = pool.begin().await?;
    let blocker = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid() FROM characters FOR UPDATE")
        .fetch_all(&mut *held)
        .await?;
    assert_eq!(blocker.len(), 2);
    tokio::select! {
        result = server.presence.refresh_staff_roles_for_test() => assert!(result),
        () = super::reconcile::wait_for_session_lock(&pool, blocker[0]) => panic!("refresh locked an unchanged role"),
    }
    held.rollback().await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_staff_answer_bound_to_an_old_socket_cannot_mark_a_returned_player(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account, staff, mut observer) = staff_pair_with_period(&pool, None, 60).await?;
    let (player, old_index, old_outbox) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("first connection")?;
    drop(staff);
    await_staff_reservation(&server, account).await?;
    let staff = return_to_the_knight(address).await?;
    let (returned, new_index, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("returned connection")?;
    assert_eq!(returned, player);
    set_knight_role(&pool, Some("game_master")).await?;
    for index in [old_index, new_index] {
        let mut late = server
            .presence
            .capture_staff_change_for_test(player)
            .await?
            .ok_or("locked role")?;
        late.actor.index = index;
        late.outbox = old_outbox.clone();
        simulation.handle.apply_staff_role(late).await?;
        assert!(!simulation.handle.marked_staff(WAIT).await?.contains_key(&player));
    }
    assert_no_appearance(&mut observer, "Knight").await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_staff_answer_follows_the_same_connection_to_its_new_map(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, staff, observer) = staff_pair_with_period(&pool, None, 60).await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    set_knight_role(&pool, Some("game_master")).await?;
    let change = server
        .presence
        .capture_staff_change_for_test(player)
        .await?
        .ok_or("locked role")?;
    let world = &simulation.handle;
    let target = world
        .online_target(change.actor, None)
        .await?
        .ok_or("current connection")?;
    let map = MapNumber(3);
    assert!(world.relocate(target, map, Cell { x: 175, y: 112 }, None).await?);
    world.apply_staff_role(change).await?;
    assert!(world.marked_staff(WAIT).await?.contains_key(&player));
    assert_eq!(world.position(player).await.ok_or("current cell")?.map, map);
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_replaced_world_cannot_refresh_its_old_characters_staff_role(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, staff, mut observer) =
        staff_pair_with_period(&pool, Some("game_master"), 60).await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("online knight")?;
    set_knight_role(&pool, None).await?;
    assert!(server.presence.replace_world_run_for_test().await?);
    assert!(server.presence.refresh_staff_roles_for_test().await);
    assert!(simulation.handle.marked_staff(WAIT).await?.contains_key(&player));
    assert_no_appearance(&mut observer, "Knight").await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_refresh_reveals_staff_revoked_after_a_grant_was_discovered(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair_with_period(&pool, None, 60).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    let refresh = server.presence.refresh_staff_roles_after_discovery_for_test(async {
        command(&mut staff, KNIGHT, "/hide").await.unwrap();
        expect_notice(&mut staff, "You are hidden.").await.unwrap();
        receive_code(&mut observer, 0x14).await;
        set_knight_role(&pool, None).await.unwrap();
    });
    assert!(refresh.await);
    expect_notice(&mut staff, "You are visible: your staff level changed.").await?;
    assert_eq!(&appearance(&mut observer, "Knight").await?.as_bytes()[29..33], &[0; 4]);
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_refresh_reveals_staff_granted_and_revoked_after_discovery(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair_with_period(&pool, None, 60).await?;
    let refresh = server.presence.refresh_staff_roles_after_discovery_for_test(async {
        set_knight_role(&pool, Some("game_master")).await.unwrap();
        command(&mut staff, KNIGHT, "/hide").await.unwrap();
        expect_notice(&mut staff, "You are hidden.").await.unwrap();
        receive_code(&mut observer, 0x14).await;
        set_knight_role(&pool, None).await.unwrap();
    });
    assert!(refresh.await);
    expect_notice(&mut staff, "You are visible: your staff level changed.").await?;
    assert_eq!(&appearance(&mut observer, "Knight").await?.as_bytes()[29..33], &[0; 4]);
    assert!(timeout(Duration::from_millis(200), staff.next()).await.is_err());
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_refresh_marks_staff_who_hid_before_their_first_refresh(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mut observer) = staff_pair_with_period(&pool, None, 60).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    receive_code(&mut observer, 0x14).await;
    assert!(server.presence.refresh_staff_roles_for_test().await);
    command(&mut staff, KNIGHT, "/unhide").await?;
    assert_eq!(
        &appearance(&mut observer, "Knight").await?.as_bytes()[29..33],
        &[0, 0, 0, 1]
    );
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_claimed_hide_keeps_the_role_locked_past_the_deadline(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.database.acquire_seconds = 1.try_into()?;
    config.world.staff_role_check_seconds = 60.try_into()?;
    let (server, simulation, address, _) = start_staff_world_with(&pool, config).await?;
    let mut staff = create_nearby(address, "Player", KNIGHT).await?;
    set_knight_role(&pool, Some("game_master")).await?;
    select_knight(&mut staff).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut observer, "Knight").await?;
    let (paused, release) = simulation.handle.pause_next_claimed_visibility();
    command(&mut staff, KNIGHT, "/hide").await?;
    timeout(WAIT, paused).await??;
    let mut revocation = pool.begin().await?;
    let waiter = sqlx::query_scalar::<_, i32>("SELECT pg_backend_pid()")
        .fetch_one(&mut *revocation)
        .await?;
    {
        let revoke =
            sqlx::query("UPDATE characters SET staff_role = NULL WHERE name = 'Knight'").execute(&mut *revocation);
        tokio::pin!(revoke);
        tokio::select! {
            result = &mut revoke => panic!("revocation finished during the claimed hide: {result:?}"),
            result = super::moves::wait_for_revocation_lock(&pool, waiter) => result?,
        }
        tokio::select! {
            result = &mut revoke => panic!("revocation stopped waiting during the claimed hide: {result:?}"),
            packet = receive_code(&mut staff, 0x0d) => panic!("hide answered while paused: {packet:?}"),
            () = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
        super::moves::wait_for_revocation_lock(&pool, waiter).await?;
        release.send(())?;
        expect_notice(&mut staff, "You are hidden.").await?;
        receive_code(&mut observer, 0x14).await;
        timeout(WAIT, revoke).await??;
    }
    revocation.commit().await?;
    drop((staff, observer));
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn revocation_updates_the_party_roster_of_a_connected_member(pool: PgPool) -> TestResult<()> {
    let (server, simulation, _, _, mut staff, mate, roster) = hidden_party_member(&pool).await?;
    set_knight_role(&pool, None).await?;
    assert!(server.presence.refresh_staff_roles_for_test().await);
    expect_notice(&mut staff, "You are visible: your staff level changed.").await?;
    check_restored_party(staff, mate, roster, server, simulation).await
}

#[sqlx::test]
async fn returning_after_revocation_updates_the_party_and_sends_one_own_roster(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account, staff, mate, roster) = hidden_party_member(&pool).await?;
    drop(staff);
    await_staff_reservation(&server, account).await?;
    set_knight_role(&pool, None).await?;
    let mut staff = return_to_the_knight(address).await?;
    receive_code(&mut staff, 0x42).await;
    simulation.handle.marked_staff(WAIT).await?;
    assert!(
        timeout(Duration::from_millis(250), receive_code(&mut staff, 0x42))
            .await
            .is_err()
    );
    check_restored_party(staff, mate, roster, server, simulation).await
}

async fn hidden_party_member(
    pool: &PgPool,
) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId, Wire, Wire, Packet)> {
    let (server, simulation, address, account, mut staff, mut mate) =
        staff_pair_with_period(pool, Some("game_master"), 60).await?;
    let visible = form_staff_party(&server, &mut staff, &mut mate).await?;
    command(&mut staff, KNIGHT, "/hide").await?;
    expect_notice(&mut staff, "You are hidden.").await?;
    let concealed = receive_code(&mut mate, 0x42).await;
    assert_ne!(concealed.as_bytes(), visible.as_bytes());
    Ok((server, simulation, address, account, staff, mate, visible))
}

async fn form_staff_party(server: &Server, staff: &mut Wire, mate: &mut Wire) -> TestResult<Packet> {
    let (_, index, _) = server
        .presence
        .trade_connection_for_test("Second")
        .await
        .ok_or("online party member")?;
    send(staff, Packet::encrypted_short(0x40, &index.to_be_bytes())?).await;
    let invite = receive_code(mate, 0x40).await;
    send(
        mate,
        Packet::encrypted_short(0x41, &[1, invite.as_bytes()[3], invite.as_bytes()[4]])?,
    )
    .await;
    receive_code(staff, 0x42).await;
    let visible = receive_code(mate, 0x42).await;
    Ok(visible)
}

async fn check_restored_party(
    staff: Wire,
    mut mate: Wire,
    visible: Packet,
    server: Server,
    simulation: Simulation,
) -> TestResult<()> {
    assert_eq!(receive_code(&mut mate, 0x42).await.as_bytes(), visible.as_bytes());
    assert!(
        timeout(Duration::from_millis(250), receive_code(&mut mate, 0x0d))
            .await
            .is_err()
    );
    drop((staff, mate));
    stop(server, simulation).await;
    Ok(())
}

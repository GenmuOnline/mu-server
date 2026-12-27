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
    let (server, simulation, address) = start_staff_world(&pool).await?;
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
    let (server, simulation, address) = start_staff_world(&pool).await?;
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
    let (server, simulation, address) = start_staff_world(&pool).await?;
    let sender = b"Knight\0\0\0\0";
    let mut player = enter_nearby(address, "Player", sender).await?;
    let mut observer = enter_nearby(address, "Other", b"Second\0\0\0\0").await?;
    appearance(&mut observer, "Knight").await?;
    appearance(&mut player, "Second").await?;

    command(&mut player, sender, "/hide").await?;
    expect_notice(&mut player, "Only game masters and administrators can hide or unhide.").await?;
    assert!(
        timeout(Duration::from_millis(200), receive_code(&mut observer, 0x14))
            .await
            .is_err()
    );

    drop((player, observer));
    stop(server, simulation).await;
    Ok(())
}

async fn start_staff_world(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr)> {
    let mut config = example()?;
    config.world.max_players = 3.try_into()?;
    config.commands.movement = None;
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_arranged(pool.clone(), 65_536, config, registry, |generation| {
        generation.spawns.clear();
    })
    .await?;
    Ok((server, simulation, address))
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
    send(&mut client, Packet::short(0xf3, &[&[3][..], name].concat())?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut client).await.as_bytes()[3..5], &[0xf3, 0x10]);
    super::reentry::expect_no_skills(&mut client).await;
    Ok(client)
}

async fn appearance(client: &mut Wire, name: &str) -> TestResult<Packet> {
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

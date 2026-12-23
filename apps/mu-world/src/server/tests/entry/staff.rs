//! A staff account on the wire: monsters leave the game master alone, and only that role.

use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::time::Duration;

use game::{Cell, MapNumber, Spawn, SpawnFacing};
use protocol::Packet;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::timeout;

use super::reentry::{reservation, select_knight};
use super::wire::Wire;
use super::{Presence, Server, Simulation, WAIT, example, login, receive, receive_code, send, start_arranged};

const ATTACK_RESULT: u8 = 0xd7;
/// Covers several decision pulses and more than one attack interval of the monster.
const QUIET: Duration = Duration::from_secs(3);
const GRANT_GLOBAL: &str = "INSERT INTO account_roles (account_id, role, granted_by)
     SELECT id, $1, 'console' FROM accounts WHERE login_name = 'Player'";
const GRANT_HERE: &str = "INSERT INTO account_roles (account_id, world_id, role, granted_by)
     SELECT accounts.id, worlds.id, $1, 'console' FROM accounts, worlds WHERE login_name = 'Player'";

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

#[sqlx::test]
async fn a_moderator_is_struck_like_any_player(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool).await?;
    grant(&pool, GRANT_GLOBAL, "moderator").await?;

    let mut client = first_entry(&pool, address).await?;

    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_game_master_of_this_world_is_left_alone(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_beside_a_monster(&pool).await?;
    grant(&pool, GRANT_HERE, "game_master").await?;

    let mut client = first_entry(&pool, address).await?;

    assert_left_alone(&mut client).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

#[sqlx::test]
async fn a_return_reads_the_role_again(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, account) = start_beside_a_monster(&pool).await?;
    let mut client = first_entry(&pool, address).await?;
    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    reservation(&server, account).await;

    grant(&pool, GRANT_GLOBAL, "game_master").await?;
    let mut client = return_to_the_knight(address).await?;
    assert_left_alone(&mut client).await;
    drop(client);
    reservation(&server, account).await;

    sqlx::query("DELETE FROM account_roles").execute(&pool).await?;
    let mut client = return_to_the_knight(address).await?;
    receive_code(&mut client, ATTACK_RESULT).await;
    drop(client);
    stop(server, simulation).await;
    Ok(())
}

/// A world whose only monster stands one cell east of where the knight is put.
async fn start_beside_a_monster(pool: &PgPool) -> TestResult<(Server, Simulation, SocketAddr, storage::AccountId)> {
    let mut config = example()?;
    config.world.max_players = std::num::NonZeroU32::MIN;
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

async fn grant(pool: &PgPool, statement: &'static str, role: &str) -> Result<(), sqlx::Error> {
    let granted = sqlx::query(statement).bind(role).execute(pool).await?;
    assert_eq!(granted.rows_affected(), 1);
    Ok(())
}

/// Creates the knight outside the town, beside the monster, and enters with it.
async fn first_entry(pool: &PgPool, address: SocketAddr) -> TestResult<Wire> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET map_number = 0, position_x = 180, position_y = 127 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    select_knight(&mut client).await?;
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

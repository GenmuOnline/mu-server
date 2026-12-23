//! A basic attack from the client's packet to what the attacker and the others receive.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::login::{greet, start};
use crate::program::Running;
use crate::support::{Client, WAIT, database_of};
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
const ACTION: u8 = 0x78;
const EAST: u8 = 3;

/// One Budge Dragon that never wanders, one cell east of the knight.
pub(crate) async fn still_monster(pool: &PgPool) {
    let database = database_of(pool).await;
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    let monsters = regex::Regex::new(r#""move_range": ?\d+"#)
        .unwrap()
        .replace_all(&catalog.monsters, r#""move_range": 0"#)
        .into_owned();
    let monsters = regex::Regex::new(r#""attribute": ?\d+"#)
        .unwrap()
        .replace_all(&monsters, r#""attribute": 0"#);
    let rows = r#"[{"id":"still","monster":"budge_dragon","map":0,"distance":5,"start":[179,116],"end":[179,116],"facing":254,"count":1}]"#;
    let published = database
        .publish_population("season-1", catalog.revision, &monsters, rows)
        .await
        .unwrap();
    assert_eq!(published, Some(catalog.revision + 1));
}

struct Fight {
    running: Running,
    knight: Player,
    watcher: Player,
    monster: [u8; 2],
}

/// Skips what entering shows until a packet with `code` arrives.
pub(crate) async fn next(client: &mut Client, code: u8) -> Packet {
    loop {
        let packet = client.receive().await;
        if packet.code() == code {
            return packet;
        }
    }
}

/// Reads the appearance of the monster and of the other player, in either order.
async fn arrivals(client: &mut Client) -> [u8; 2] {
    let mut monster = None;
    let mut player = false;
    while monster.is_none() || !player {
        let packet = client.receive().await;
        match packet.code() {
            0x13 => monster = Some([packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]]),
            0x12 => player = true,
            _ => {}
        }
    }
    monster.unwrap()
}

async fn fight(pool: &PgPool, label: &str, obfuscated: bool) -> Fight {
    fight_in(pool, label, obfuscated, |config| {
        if obfuscated {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await
}

async fn seed_fight(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    still_monster(pool).await;
}

async fn fight_in(pool: &PgPool, label: &str, obfuscated: bool, amend: impl FnOnce(String) -> String) -> Fight {
    seed_fight(pool).await;
    let running = start(pool, label, "", amend).await;
    let mut knight = Player::login(&running, "Player", obfuscated).await;
    let mut watcher = Player::login(&running, "Second", obfuscated).await;
    knight.enter("Knight", OPEN_CELL).await;
    watcher.enter("Watcher", WATCHER_CELL).await;
    let monster = arrivals(&mut knight.client).await;
    arrivals(&mut watcher.client).await;
    Fight {
        running,
        knight,
        watcher,
        monster,
    }
}

fn attack(opcode: u8, [high, low]: [u8; 2], action: u8, facing: u8) -> Packet {
    Packet::short(opcode, &[high, low, action, facing]).unwrap()
}

/// The damage is rolled by the world, so only the addressee and the shape are fixed.
fn assert_result(packet: &Packet, [high, low]: [u8; 2]) {
    assert_eq!(packet.as_bytes().len(), 8);
    assert_eq!(&packet.as_bytes()[..5], &[0xc1, 8, 0xd7, high, low]);
}

fn swing_of([high, low]: [u8; 2]) -> [u8; 7] {
    [0xc1, 7, 0x18, high, low, EAST, ACTION]
}

#[sqlx::test]
async fn an_attack_answers_the_attacker_and_shows_the_swing_to_others(pool: PgPool) {
    let mut fight = fight(&pool, "attack", false).await;
    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;

    assert_result(&fight.knight.client.receive().await, fight.monster);
    assert_eq!(
        fight.watcher.client.receive().await.as_bytes(),
        swing_of(fight.knight.key)
    );
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn an_attack_of_the_original_client_arrives_as_a4(pool: PgPool) {
    let mut fight = fight(&pool, "attack-original-transport", true).await;
    fight
        .knight
        .client
        .send(attack(0xa4, fight.monster, ACTION, EAST))
        .await;

    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn another_player_cannot_be_attacked(pool: PgPool) {
    let mut fight = fight(&pool, "attack-a-player", false).await;
    fight
        .knight
        .client
        .send(attack(0xd7, fight.watcher.key, ACTION, EAST))
        .await;
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn a_number_naming_nothing_is_ignored(pool: PgPool) {
    let mut fight = fight(&pool, "attack-nothing", false).await;
    fight.knight.client.send(attack(0xd7, [0x0f, 0xff], ACTION, EAST)).await;
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn an_unsupported_attack_action_is_ignored(pool: PgPool) {
    let mut fight = fight(&pool, "attack-action", false).await;
    fight.knight.client.send(attack(0xd7, fight.monster, 0x93, EAST)).await;
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_eq!(
        fight.watcher.client.receive().await.as_bytes(),
        swing_of(fight.knight.key)
    );
}

#[sqlx::test]
async fn an_invalid_attack_direction_closes_only_its_connection(pool: PgPool) {
    let mut fight = fight(&pool, "attack-direction", false).await;
    fight.knight.client.send(attack(0xd7, fight.monster, ACTION, 8)).await;

    fight.knight.client.expect_closed_after_traffic(WAIT).await;
    fight
        .watcher
        .client
        .expect_no_opcode(0x18, Duration::from_millis(150))
        .await;
}

#[sqlx::test]
async fn an_attack_after_walking_in_the_same_breath_follows_the_walk(pool: PgPool) {
    let mut fight = fight(&pool, "attack-after-walk", false).await;
    fight
        .knight
        .client
        .send_sequence([
            Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x71, 0x30]).unwrap(),
            attack(0xd7, fight.monster, ACTION, EAST),
        ])
        .await;

    // Skipping to the walk would lose a swing shown before it.
    next(&mut fight.watcher.client, 0xd3).await;
    assert_eq!(
        next(&mut fight.watcher.client, 0x18).await.as_bytes(),
        swing_of(fight.knight.key)
    );
}

#[sqlx::test]
async fn a_returning_player_attacks_with_the_retained_character(pool: PgPool) {
    let fight = fight(&pool, "attack-after-return", false).await;
    let monster = fight.monster;
    drop(fight.knight);

    let mut returned = Player::login(&fight.running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    arrivals(&mut returned.client).await;
    returned.client.send(attack(0xd7, monster, ACTION, EAST)).await;

    assert_result(&returned.client.receive().await, monster);
}

#[sqlx::test]
async fn an_attack_before_choosing_a_character_closes_the_connection(pool: PgPool) {
    let running = start(&pool, "attack-before-login", "", |config| config).await;
    let mut client = greet(&running).await;
    client.send(attack(0xd7, [0, 5], ACTION, EAST)).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_limiting_world_drops_the_third_swing_even_after_returning(pool: PgPool) {
    // A minute per swing, so that nothing is earned while the test runs.
    let settings = std::env::temp_dir().join(format!("mu-attack-limit-{}.toml", std::process::id()));
    std::fs::write(
        &settings,
        "[attack_speed]\nmode = 'limit'\nbase_interval_milliseconds = 60000\n",
    )
    .unwrap();
    let mut fight = fight_in(&pool, "attack-limit", false, |config| {
        config.replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", settings.display()),
        )
    })
    .await;
    for _ in 0..3 {
        let swing = attack(0xd7, fight.monster, ACTION, EAST);
        fight.knight.client.send(swing).await;
    }
    for _ in 0..2 {
        assert_result(&fight.knight.client.receive().await, fight.monster);
    }
    fight.knight.client.expect_silence(Duration::from_millis(150)).await;

    drop(fight.knight);
    let mut returned = Player::login(&fight.running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    arrivals(&mut returned.client).await;
    returned.client.send(attack(0xd7, fight.monster, ACTION, EAST)).await;
    returned.client.expect_silence(Duration::from_millis(150)).await;
}

//! A support skill, from the client's packet to what the caster, the receiver and those around them get.

mod expiry;
mod lasting;
mod reconnection;
mod refusals;

use protocol::profiles::custom_1_02_09::game::PlayersAppear;
use protocol::{Packet, TextEncoding};
use sqlx::PgPool;

use crate::login::start;
use crate::program::Running;
use crate::support::{Client, delay_resources};
use crate::world::{OPEN_CELL, Player, seed};

const RECEIVER_CELL: [u8; 2] = [178, 117];
const ONLOOKER_CELL: [u8; 2] = [177, 117];
const HEAL: u8 = 26;
const GREATER_DEFENSE: u8 = 27;

struct Scene {
    _running: Running,
    caster: Player,
    receiver: Player,
}

async fn execute(pool: &PgPool, statements: &[&'static str]) {
    for &statement in statements {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

/// `Caster` beside `Receiver`, a level 1 knight with 40 of 110 life.
async fn seed_pair(pool: &PgPool, caster_cell: [u8; 2], receiver_cell: [u8; 2], setup: &[&'static str]) {
    seed(pool, "Player", "Caster", caster_cell).await;
    seed(pool, "Second", "Receiver", receiver_cell).await;
    execute(
        pool,
        &["UPDATE characters SET current_health = 40 WHERE name = 'Receiver'"],
    )
    .await;
    execute(pool, setup).await;
}

/// An elf with 200 energy and 100 mana who knows Heal and Greater Defense, with 30 of 90 life.
const ELF: [&str; 2] = [
    "UPDATE characters SET class = 'fairy_elf', energy = 200, current_mana = 100, current_health = 30
     WHERE name = 'Caster'",
    "INSERT INTO character_skills (character_id, position, skill_key, level)
     SELECT id, place, skill, 0 FROM characters,
            (VALUES (0, 'heal'), (1, 'greater_defense')) AS known (place, skill)
     WHERE name = 'Caster'",
];

/// Both in the world, with whatever their entry had to tell still unread.
async fn scene(pool: &PgPool, label: &str) -> Scene {
    let running = start(pool, label, "", delay_resources).await;
    join(running).await
}

async fn join(running: Running) -> Scene {
    join_seeing(running, &["Receiver"]).await
}

/// Both in the world, once the caster has been told of everyone named here and the receiver of the caster.
async fn join_seeing(running: Running, around_the_caster: &[&str]) -> Scene {
    let mut caster = Player::login(&running, "Player", false).await;
    let mut receiver = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    receiver.select("Receiver").await;
    sees_players(&mut caster.client, around_the_caster).await;
    sees_players(&mut receiver.client, &["Caster"]).await;
    Scene {
        _running: running,
        caster,
        receiver,
    }
}

fn player_in(appeared: &Packet, name: &str) -> Option<u32> {
    let appeared = PlayersAppear::read(appeared, TextEncoding::Ascii).unwrap()?;
    let seen = appeared
        .players
        .iter()
        .find(|player| player.name.trim_end_matches('\0') == name);
    seen.map(|player| player.effects)
}

/// Reads until every one of these players has appeared, however their records are grouped.
async fn sees_players(client: &mut Client, names: &[&str]) {
    let mut missing = names.to_vec();
    while !missing.is_empty() {
        let packet = client.receive().await;
        missing.retain(|name| player_in(&packet, name).is_none());
    }
}

/// A skill names its receiver by object number, the caster included.
async fn cast(caster: &mut Player, skill: u8, [high, low]: [u8; 2]) {
    let request = Packet::encrypted_short(0x19, &[skill, high, low]).unwrap();
    caster.client.send(request).await;
}

async fn cast_on_self(caster: &mut Player, skill: u8) {
    let own = caster.key;
    cast(caster, skill, own).await;
}

fn echo_of(skill: u8, [source_high, source_low]: [u8; 2], [high, low]: [u8; 2]) -> [u8; 8] {
    [0xc3, 8, 0x19, skill, source_high, source_low, high | 0x80, low]
}

/// The first packet of each code, in whatever order they come.
async fn first_of_each<const COUNT: usize>(client: &mut Client, codes: [u8; COUNT]) -> [Packet; COUNT] {
    let mut found: [Option<Packet>; COUNT] = std::array::from_fn(|_| None);
    while found.iter().any(Option::is_none) {
        let packet = client.receive().await;
        if let Some(at) = codes.iter().position(|&code| code == packet.code())
            && found[at].is_none()
        {
            found[at] = Some(packet);
        }
    }
    found.map(Option::unwrap)
}

/// Every packet with any of these codes, in arrival order, until each code has come once.
async fn until_each<const COUNT: usize>(client: &mut Client, codes: [u8; COUNT]) -> Vec<Packet> {
    let mut seen: Vec<Packet> = Vec::new();
    while !codes
        .iter()
        .all(|&code| seen.iter().any(|packet| packet.code() == code))
    {
        let packet = client.receive().await;
        if codes.contains(&packet.code()) {
            seen.push(packet);
        }
    }
    seen
}

/// The next packets with any of these codes, which have to come in exactly this order.
async fn in_order<const COUNT: usize>(client: &mut Client, codes: [u8; COUNT]) -> [Packet; COUNT] {
    let mut seen = Vec::new();
    while seen.len() < COUNT {
        let packet = client.receive().await;
        if codes.contains(&packet.code()) {
            seen.push(packet);
        }
    }
    let told: Vec<_> = seen.iter().map(Packet::code).collect();
    assert_eq!(told, codes, "{seen:?}");
    seen.try_into().unwrap()
}

fn life_now(life: u16) -> [u8; 7] {
    let [high, low] = life.to_be_bytes();
    [0xc1, 7, 0x26, 0xff, high, low, 0]
}

fn maximum_life(life: u16) -> [u8; 7] {
    let [high, low] = life.to_be_bytes();
    [0xc1, 7, 0x26, 0xfe, high, low, 0]
}

fn mana_of(packet: &Packet) -> u16 {
    let bytes = packet.as_bytes();
    assert_eq!(&bytes[..4], &[0xc1, 8, 0x27, 0xff], "{packet:?}");
    u16::from_be_bytes([bytes[4], bytes[5]])
}

fn ag_of(packet: &Packet) -> u16 {
    let bytes = packet.as_bytes();
    u16::from_be_bytes([bytes[6], bytes[7]])
}

#[sqlx::test]
async fn heal_gives_another_player_life_costs_mana_and_is_shown_to_those_around(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    seed(&pool, "Third", "Onlooker", ONLOOKER_CELL).await;
    let running = start(&pool, "aid-heal", "", delay_resources).await;
    let mut onlooker = Player::login(&running, "Third", false).await;
    onlooker.select("Onlooker").await;
    let mut scene = join_seeing(running, &["Receiver", "Onlooker"]).await;
    sees_players(&mut onlooker.client, &["Caster"]).await;
    let echo = echo_of(HEAL, scene.caster.key, scene.receiver.key);

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    let [shown, mana] = in_order(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), 80);
    let [life, shown] = in_order(&mut scene.receiver.client, [0x26, 0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
    // 40, plus 5 and a fifth of 200 energy.
    assert_eq!(life.as_bytes(), life_now(85));
    let [shown] = first_of_each(&mut onlooker.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

#[sqlx::test]
async fn an_elf_heals_herself(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    let mut scene = scene(&pool, "aid-heal-self").await;
    let echo = echo_of(HEAL, scene.caster.key, scene.caster.key);

    cast_on_self(&mut scene.caster, HEAL).await;

    let [life, shown, mana] = in_order(&mut scene.caster.client, [0x26, 0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(life.as_bytes(), life_now(75));
    assert_eq!(mana_of(&mana), 80);
    let [shown] = first_of_each(&mut scene.receiver.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

#[sqlx::test]
async fn heal_does_not_pass_the_maximum_life(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        &pool,
        &["UPDATE characters SET current_health = 100 WHERE name = 'Receiver'"],
    )
    .await;
    let mut scene = scene(&pool, "aid-heal-limit").await;

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    let [life, _] = in_order(&mut scene.receiver.client, [0x26, 0x19]).await;
    assert_eq!(life.as_bytes(), life_now(110));
}

#[sqlx::test]
async fn heal_on_a_player_with_full_life_still_tells_the_life_and_charges(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        &pool,
        &["UPDATE characters SET current_health = 110 WHERE name = 'Receiver'"],
    )
    .await;
    let mut scene = scene(&pool, "aid-heal-full").await;

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    let [life, _] = in_order(&mut scene.receiver.client, [0x26, 0x19]).await;
    assert_eq!(life.as_bytes(), life_now(110));
    let [_, mana] = in_order(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(mana_of(&mana), 80);
}

#[sqlx::test]
async fn greater_defense_on_another_player_costs_its_mana_and_is_shown(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    let mut scene = scene(&pool, "aid-defense-up").await;
    let echo = echo_of(GREATER_DEFENSE, scene.caster.key, scene.receiver.key);

    cast(&mut scene.caster, GREATER_DEFENSE, scene.receiver.key).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), 70);
    let [shown] = first_of_each(&mut scene.receiver.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

#[sqlx::test]
async fn a_hidden_caster_cannot_heal_another_player(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        &pool,
        &["UPDATE characters SET staff_role = 'game_master' WHERE name = 'Caster'"],
    )
    .await;
    let mut scene = scene(&pool, "hidden-heal-neighbor").await;
    scene
        .caster
        .client
        .send(Packet::short(0, b"Caster\0\0\0\0/hide\0").unwrap())
        .await;
    let [_] = first_of_each(&mut scene.caster.client, [0x0d]).await;
    let [_] = first_of_each(&mut scene.receiver.client, [0x14]).await;

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    let [notice] = first_of_each(&mut scene.caster.client, [0x0d]).await;
    assert!(
        notice
            .as_bytes()
            .windows(b"You cannot cast on another player while hidden.".len())
            .any(|text| text == b"You cannot cast on another player while hidden.")
    );
    scene
        .receiver
        .client
        .expect_silence(std::time::Duration::from_millis(200))
        .await;

    cast_on_self(&mut scene.caster, HEAL).await;
    let [mana] = first_of_each(&mut scene.caster.client, [0x27]).await;
    assert_eq!(mana_of(&mana), 80);
}

//! A support skill, from the client's packet to what the caster, the receiver and those around them get.

mod lasting;
mod refusals;

use protocol::Packet;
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
    let mut caster = Player::login(&running, "Player", false).await;
    let mut receiver = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    receiver.select("Receiver").await;
    sees_a_player(&mut caster.client).await;
    sees_a_player(&mut receiver.client).await;
    Scene {
        _running: running,
        caster,
        receiver,
    }
}

async fn sees_a_player(client: &mut Client) {
    crate::attack::next(client, 0x12).await;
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

fn life_now(life: u8) -> [u8; 7] {
    [0xc1, 7, 0x26, 0xff, 0, life, 0]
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
    let mut scene = join(running).await;
    crate::attack::next(&mut scene.caster.client, 0x12).await;
    let echo = echo_of(HEAL, scene.caster.key, scene.receiver.key);

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), 80);
    let [shown, life] = first_of_each(&mut scene.receiver.client, [0x19, 0x26]).await;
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

    let [shown, life, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x26, 0x27]).await;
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

    let [life] = first_of_each(&mut scene.receiver.client, [0x26]).await;
    assert_eq!(life.as_bytes(), life_now(110));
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

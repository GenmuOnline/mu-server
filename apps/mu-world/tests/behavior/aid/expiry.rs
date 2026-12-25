//! What is told while a support runs and when it ends.

use protocol::profiles::custom_1_02_09::game::PlayersAppear;
use protocol::{Packet, TextEncoding};
use sqlx::PgPool;

use super::{
    ELF, GREATER_DEFENSE, HEAL, ONLOOKER_CELL, RECEIVER_CELL, ag_of, cast, cast_on_self, echo_of, execute, in_order,
    join, life_now, mana_of, maximum_life, seed_pair, until_each,
};
use crate::attack::next;
use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::Client;
use crate::world::{OPEN_CELL, Player, seed};

const GREATER_FORTITUDE: u8 = 48;

/// A level 120 knight with 100 energy and 100 mana who knows Greater Fortitude, and starts with 57 AG.
const FORTIFIED_KNIGHT: [&str; 2] = [
    "UPDATE characters SET level = 120, energy = 100, current_mana = 100 WHERE name = 'Caster'",
    "INSERT INTO character_skills (character_id, position, skill_key, level)
     SELECT id, 0, 'greater_fortitude', 0 FROM characters WHERE name = 'Caster'",
];

/// A copy of the season where the skill under this table lasts `seconds`; it lives as long as its world.
fn short_lived(label: &str, table: &str, lasting: &str, seconds: u8) -> Generation {
    let generation = Generation::copy(label);
    let skills = include_str!("../../../../../generations/season-1/content/skills.toml");
    let (before, after) = skills.split_once(table).unwrap();
    assert!(after.contains(lasting));
    let after = after.replacen(lasting, &format!("seconds = {seconds}"), 1);
    generation.write("content/skills.toml", &format!("{before}{table}{after}"));
    generation
}

async fn short_fortitude(pool: &PgPool, label: &str, seconds: u8) -> (Generation, Running) {
    let lasting = "seconds = { base = 60, energy_divisor = 10 }";
    let generation = short_lived(label, "[skills.greater_fortitude]", lasting, seconds);
    let running = start(pool, label, "", |config| generation.apply(config)).await;
    (generation, running)
}

fn ended(skill: u8, [high, low]: [u8; 2]) -> [u8; 6] {
    [0xc1, 6, 0x1b, skill, high, low]
}

#[sqlx::test]
async fn greater_fortitude_tells_the_raised_maximum_before_the_skill_is_shown(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &FORTIFIED_KNIGHT).await;
    let running = start(&pool, "aid-fortitude", "", |config| config).await;
    let mut scene = join(running).await;
    let echo = echo_of(GREATER_FORTITUDE, scene.caster.key, scene.caster.key);

    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;

    let told = until_each(&mut scene.caster.client, [0x26, 0x19, 0x27]).await;
    let at = |code| told.iter().position(|packet| packet.code() == code).unwrap();
    assert!(at(0x26) < at(0x19), "{told:?}");
    // 13 percent of 348: 12, plus a sixtieth of 100 energy.
    assert_eq!(told[at(0x26)].as_bytes(), maximum_life(393));
    assert_eq!(told[at(0x19)].as_bytes(), echo);
    assert_eq!((mana_of(&told[at(0x27)]), ag_of(&told[at(0x27)])), (78, 33));
    assert_eq!(next(&mut scene.receiver.client, 0x19).await.as_bytes(), echo);
}

/// Reads up to the first life notice that is not the raised maximum, keeping what was paid on the way.
async fn after_the_renewal(client: &mut Client) -> (Packet, Option<(u16, u16)>) {
    let mut paid = None;
    loop {
        let packet = client.receive().await;
        match packet.code() {
            0x27 => paid = Some((mana_of(&packet), ag_of(&packet))),
            0x26 if packet.as_bytes() != maximum_life(393) => return (packet, paid),
            0x1b => panic!("ended before the maximum was told: {packet:?}"),
            _ => {}
        }
    }
}

/// The next packet that tells a life or an ending.
async fn life_or_ending(client: &mut Client) -> Packet {
    loop {
        let packet = client.receive().await;
        if matches!(packet.code(), 0x26 | 0x1b) {
            return packet;
        }
    }
}

#[sqlx::test]
async fn greater_fortitude_does_not_add_up_and_ends_telling_the_maximum_first(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &FORTIFIED_KNIGHT).await;
    let (_generation, running) = short_fortitude(&pool, "aid-fortitude-ends", 2).await;
    let mut scene = join(running).await;
    let over = ended(GREATER_FORTITUDE, scene.caster.key);

    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;
    until_each(&mut scene.caster.client, [0x26, 0x19, 0x27]).await;
    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;

    let (bare, paid) = after_the_renewal(&mut scene.caster.client).await;
    assert_eq!(paid, Some((56, 9)));
    assert_eq!(bare.as_bytes(), maximum_life(348));
    // Life under the bare maximum is not trimmed, so the ending comes next.
    assert_eq!(life_or_ending(&mut scene.caster.client).await.as_bytes(), over);
    assert_eq!(next(&mut scene.receiver.client, 0x1b).await.as_bytes(), over);
}

#[sqlx::test]
async fn an_ending_fortitude_trims_the_life_before_it_is_told_over(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &FORTIFIED_KNIGHT).await;
    execute(
        &pool,
        &[
            "UPDATE characters SET current_health = 348 WHERE name = 'Caster'",
            "UPDATE characters SET class = 'fairy_elf', energy = 200, current_mana = 100 WHERE name = 'Receiver'",
            "INSERT INTO character_skills (character_id, position, skill_key, level)
             SELECT id, 0, 'heal', 0 FROM characters WHERE name = 'Receiver'",
        ],
    )
    .await;
    let (_generation, running) = short_fortitude(&pool, "aid-fortitude-trims", 4).await;
    let mut scene = join(running).await;
    let over = ended(GREATER_FORTITUDE, scene.caster.key);
    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;
    until_each(&mut scene.caster.client, [0x26, 0x19, 0x27]).await;
    next(&mut scene.receiver.client, 0x19).await;

    cast(&mut scene.receiver, HEAL, scene.caster.key).await;
    let [healed, _] = in_order(&mut scene.caster.client, [0x26, 0x19]).await;
    assert_eq!(healed.as_bytes(), life_now(393));

    let [maximum, life, ending] = in_order(&mut scene.caster.client, [0x26, 0x26, 0x1b]).await;
    assert_eq!(maximum.as_bytes(), maximum_life(348));
    assert_eq!(life.as_bytes(), life_now(348));
    assert_eq!(ending.as_bytes(), over);
    assert_eq!(next(&mut scene.receiver.client, 0x1b).await.as_bytes(), over);
}

/// The effects a newcomer is told the named player carries.
async fn effects_of(newcomer: &mut Player, name: &str) -> u32 {
    loop {
        let packet = newcomer.client.receive().await;
        if let Some(appeared) = PlayersAppear::read(&packet, TextEncoding::Ascii).unwrap()
            && let Some(seen) = appeared
                .players
                .iter()
                .find(|player| player.name.trim_end_matches('\0') == name)
        {
            return seen.effects;
        }
    }
}

#[sqlx::test]
async fn greater_defense_is_seen_by_a_newcomer_until_it_ends(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    seed(&pool, "Third", "Onlooker", ONLOOKER_CELL).await;
    seed(&pool, "Fourth", "Latecomer", ONLOOKER_CELL).await;
    let generation = short_lived("aid-defense-ends", "[skills.greater_defense]", "seconds = 60", 4);
    let running = start(&pool, "aid-defense-ends", "", |config| generation.apply(config)).await;
    // Logged in beforehand, so that hashing the password does not eat into the duration.
    let mut onlooker = Player::login(&running, "Third", false).await;
    let mut latecomer = Player::login(&running, "Fourth", false).await;
    let mut scene = join(running).await;
    let over = ended(GREATER_DEFENSE, scene.receiver.key);
    cast(&mut scene.caster, GREATER_DEFENSE, scene.receiver.key).await;
    next(&mut scene.caster.client, 0x19).await;

    onlooker.select("Onlooker").await;

    assert_eq!(effects_of(&mut onlooker, "Receiver").await, 0x08);
    for client in [
        &mut scene.receiver.client,
        &mut scene.caster.client,
        &mut onlooker.client,
    ] {
        assert_eq!(next(client, 0x1b).await.as_bytes(), over);
    }
    latecomer.select("Latecomer").await;
    assert_eq!(effects_of(&mut latecomer, "Receiver").await, 0);
}

//! Supports that stay on a player for a while.

use sqlx::PgPool;

use super::{ELF, RECEIVER_CELL, Scene, ag_of, cast, echo_of, first_of_each, join, mana_of, scene, seed_pair};
use crate::attack::{arrivals, attack, next, still_monster};
use crate::casting::soft_monster_with_life;
use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::delay_resources;
use crate::world::{OPEN_CELL, Player};

const GREATER_DAMAGE: u8 = 28;
const GREATER_FORTITUDE: u8 = 48;
const SOUL_BARRIER: u8 = 16;
const INCREASE_CRITICAL_DAMAGE: u8 = 64;
const EAST: u8 = 3;

async fn monster_scene(running: Running) -> (Scene, [u8; 2]) {
    let mut caster = Player::login(&running, "Player", false).await;
    let mut receiver = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    receiver.select("Receiver").await;
    arrivals(&mut caster.client).await;
    let monster = arrivals(&mut receiver.client).await;
    let scene = Scene {
        _running: running,
        caster,
        receiver,
    };
    (scene, monster)
}

/// Swings until one lands, and tells how much it took.
async fn first_damage(attacker: &mut Player, monster: [u8; 2]) -> u16 {
    for _ in 0..10 {
        attacker.client.send(attack(0xd7, monster, 0x78, EAST)).await;
        let result = next(&mut attacker.client, 0xd7).await;
        let bytes = result.as_bytes();
        assert_eq!(&bytes[3..5], &monster);
        let dealt = u16::from_be_bytes([bytes[5], bytes[6]]);
        if dealt > 0 {
            return dealt;
        }
    }
    panic!("ten swings without a hit");
}

#[sqlx::test]
async fn greater_damage_on_a_knight_adds_to_what_his_swing_takes(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    let learned = "UPDATE character_skills SET skill_key = 'greater_damage' WHERE position = 0";
    sqlx::query(learned).execute(&pool).await.unwrap();
    still_monster(&pool).await;
    soft_monster_with_life(&pool, 30000).await;
    let running = start(&pool, "aid-damage-up", "", delay_resources).await;
    let (mut scene, monster) = monster_scene(running).await;

    cast(&mut scene.caster, GREATER_DAMAGE, scene.receiver.key).await;
    let [_, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(mana_of(&mana), 60);
    next(&mut scene.receiver.client, 0x19).await;

    // His bare hands deal 4 to 7; the elf adds (3 + 200 / 7) and a tenth more for a knight: 34.
    let dealt = first_damage(&mut scene.receiver, monster).await;
    assert!((38..=41).contains(&dealt), "{dealt}");
}

/// A knight with 100 energy and 100 mana who knows Greater Fortitude, and starts with 57 AG.
const FORTIFIED_KNIGHT: [&str; 2] = [
    "UPDATE characters SET energy = 100, current_mana = 100 WHERE name = 'Caster'",
    "INSERT INTO character_skills (character_id, position, skill_key, level)
     SELECT id, 0, 'greater_fortitude', 0 FROM characters WHERE name = 'Caster'",
];

fn maximum_life(life: u8) -> [u8; 7] {
    [0xc1, 7, 0x26, 0xfe, 0, life, 0]
}

#[sqlx::test]
async fn greater_fortitude_raises_the_maximum_life_until_it_ends_and_does_not_add_up(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &FORTIFIED_KNIGHT).await;
    let generation = Generation::copy("aid-fortitude");
    let skills = include_str!("../../../../../generations/season-1/content/skills.toml");
    let lasting = "seconds = { base = 60, energy_divisor = 10 }";
    assert!(skills.contains(lasting));
    generation.write("content/skills.toml", &skills.replace(lasting, "seconds = 2"));
    let running = start(&pool, "aid-fortitude", "", |config| generation.apply(config)).await;
    let mut scene = join(running).await;
    let echo = echo_of(GREATER_FORTITUDE, scene.caster.key, scene.caster.key);

    cast(&mut scene.caster, GREATER_FORTITUDE, scene.caster.key).await;
    let [shown, maximum, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x26, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    // 13 percent of 110: 12, plus a sixtieth of 100 energy.
    assert_eq!(maximum.as_bytes(), maximum_life(124));
    assert_eq!((mana_of(&mana), ag_of(&mana)), (78, 33));
    assert_eq!(next(&mut scene.receiver.client, 0x19).await.as_bytes(), echo);

    cast(&mut scene.caster, GREATER_FORTITUDE, scene.caster.key).await;

    // The next life told is the bare maximum, once it ends: the second cast added nothing.
    let mut paid = None;
    let ended = loop {
        let packet = scene.caster.client.receive().await;
        match packet.code() {
            0x27 => paid = Some((mana_of(&packet), ag_of(&packet))),
            0x26 => break packet,
            _ => {}
        }
    };
    assert_eq!(paid, Some((56, 9)));
    assert_eq!(ended.as_bytes(), maximum_life(110));
}

/// Casts on oneself and checks the echo and what is left of 100 mana and of the starting AG.
async fn assert_cast_on_self(pool: &PgPool, label: &str, skill: u8, left: (u16, u16)) {
    let mut scene = scene(pool, label).await;
    let echo = echo_of(skill, scene.caster.key, scene.caster.key);

    cast(&mut scene.caster, skill, scene.caster.key).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!((mana_of(&mana), ag_of(&mana)), left);
    assert_eq!(next(&mut scene.receiver.client, 0x19).await.as_bytes(), echo);
}

#[sqlx::test]
async fn a_wizard_raises_his_soul_barrier_for_mana_and_ag(pool: PgPool) {
    let wizard = [
        "UPDATE characters SET class = 'dark_wizard', energy = 500, current_mana = 100 WHERE name = 'Caster'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'soul_barrier', 0 FROM characters WHERE name = 'Caster'",
    ];
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &wizard).await;

    assert_cast_on_self(&pool, "aid-barrier", SOUL_BARRIER, (30, 37)).await;
}

#[sqlx::test]
async fn a_dark_lord_raises_his_critical_damage_for_mana_and_ag(pool: PgPool) {
    let lord = [
        "UPDATE characters SET class = 'dark_lord', energy = 600, current_mana = 100 WHERE name = 'Caster'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'increase_critical_damage', 0 FROM characters WHERE name = 'Caster'",
    ];
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &lord).await;

    assert_cast_on_self(&pool, "aid-critical", INCREASE_CRITICAL_DAMAGE, (50, 2)).await;
}

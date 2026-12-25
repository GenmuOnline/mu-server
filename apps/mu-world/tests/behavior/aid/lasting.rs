//! What each lasting support costs, shows and changes when it is cast.

use sqlx::PgPool;

use super::{ELF, RECEIVER_CELL, Scene, ag_of, cast, cast_on_self, echo_of, first_of_each, mana_of, scene, seed_pair};
use crate::attack::{arrivals, attack, next, still_monster};
use crate::casting::soft_monster_with_life;
use crate::login::start;
use crate::program::Running;
use crate::support::delay_resources;
use crate::world::{OPEN_CELL, Player};

const GREATER_DAMAGE: u8 = 28;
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

/// Casts on oneself and checks the echo and what is left of 100 mana and of the starting AG.
async fn assert_cast_on_self(pool: &PgPool, label: &str, skill: u8, left: (u16, u16), told: Echo) {
    let mut scene = scene(pool, label).await;
    let echo = echo_of(skill, scene.caster.key, scene.caster.key);

    cast_on_self(&mut scene.caster, skill).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!((mana_of(&mana), ag_of(&mana)), left);
    let mut observed = echo;
    if told == Echo::MarkedForTheReceiver {
        observed[6] &= 0x7f;
    }
    assert_eq!(next(&mut scene.receiver.client, 0x19).await.as_bytes(), observed);
}

/// Who gets the target number with its high bit set.
#[derive(Clone, Copy, PartialEq)]
enum Echo {
    MarkedForEveryone,
    MarkedForTheReceiver,
}

#[sqlx::test]
async fn a_wizard_raises_his_soul_barrier_for_mana_and_ag(pool: PgPool) {
    let wizard = [
        "UPDATE characters SET class = 'dark_wizard', energy = 500, current_mana = 100 WHERE name = 'Caster'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'soul_barrier', 0 FROM characters WHERE name = 'Caster'",
    ];
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &wizard).await;

    assert_cast_on_self(&pool, "aid-barrier", SOUL_BARRIER, (30, 37), Echo::MarkedForEveryone).await;
}

#[sqlx::test]
async fn a_dark_lord_raises_his_critical_damage_for_mana_and_ag(pool: PgPool) {
    let lord = [
        "UPDATE characters SET class = 'dark_lord', energy = 600, command = 300, current_mana = 100
         WHERE name = 'Caster'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'increase_critical_damage', 0 FROM characters WHERE name = 'Caster'",
    ];
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &lord).await;

    let skill = INCREASE_CRITICAL_DAMAGE;
    assert_cast_on_self(&pool, "aid-critical", skill, (50, 2), Echo::MarkedForTheReceiver).await;
}

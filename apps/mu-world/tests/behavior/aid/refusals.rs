//! A refused support shows and costs nothing: the accepted cast that follows is the first one seen and paid.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use super::{
    ELF, GREATER_DEFENSE, HEAL, RECEIVER_CELL, Scene, ag_of, cast, cast_on_self, echo_of, execute, first_of_each, join,
    mana_of, scene, seed_pair,
};
use crate::attack::{arrivals, next, still_monster};
use crate::characters::Generation;
use crate::login::start;
use crate::support::{Client, delay_resources};
use crate::world::{OPEN_CELL, Player};

const DEFENSE: u8 = 18;
const GREATER_FORTITUDE: u8 = 48;
const EAST: u8 = 3;

/// Heals the elf herself, which has to be the first cast anyone hears of and to cost one Heal.
async fn assert_only_the_next_heal_happens(scene: &mut Scene, mana_left: u16) {
    let echo = echo_of(HEAL, scene.caster.key, scene.caster.key);
    cast_on_self(&mut scene.caster, HEAL).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), mana_left);
    let [shown] = first_of_each(&mut scene.receiver.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

#[sqlx::test]
async fn a_support_the_elf_has_not_learned_is_refused(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        &pool,
        &["DELETE FROM character_skills WHERE skill_key = 'greater_defense'"],
    )
    .await;
    let mut scene = scene(&pool, "aid-unlearned").await;

    cast(&mut scene.caster, GREATER_DEFENSE, scene.receiver.key).await;

    assert_only_the_next_heal_happens(&mut scene, 80).await;
}

#[sqlx::test]
async fn a_support_without_enough_mana_is_refused(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        &pool,
        &["UPDATE characters SET current_mana = 25 WHERE name = 'Caster'"],
    )
    .await;
    let mut scene = scene(&pool, "aid-shortage").await;

    cast(&mut scene.caster, GREATER_DEFENSE, scene.receiver.key).await;

    assert_only_the_next_heal_happens(&mut scene, 5).await;
}

#[sqlx::test]
async fn a_player_seven_cells_away_is_past_the_range_of_heal(pool: PgPool) {
    seed_pair(&pool, [179, 116], [172, 116], &ELF).await;
    let mut scene = scene(&pool, "aid-far").await;

    cast(&mut scene.caster, HEAL, scene.receiver.key).await;

    assert_only_the_next_heal_happens(&mut scene, 80).await;
}

#[sqlx::test]
async fn heal_on_a_number_that_names_nobody_is_refused(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    let mut scene = scene(&pool, "aid-nobody").await;

    cast(&mut scene.caster, HEAL, [0x7f, 0xff]).await;

    assert_only_the_next_heal_happens(&mut scene, 80).await;
}

#[sqlx::test]
async fn heal_on_a_monster_is_refused(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    still_monster(&pool).await;
    let running = start(&pool, "aid-monster", "", delay_resources).await;
    let mut caster = Player::login(&running, "Player", false).await;
    let mut receiver = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    receiver.select("Receiver").await;
    let monster = arrivals(&mut caster.client).await;
    arrivals(&mut receiver.client).await;
    let mut scene = Scene {
        _running: running,
        caster,
        receiver,
    };

    cast(&mut scene.caster, HEAL, monster).await;

    assert_only_the_next_heal_happens(&mut scene, 80).await;
}

/// A level 120 knight with 100 mana who knows Greater Fortitude and has Defense on his list.
const KNIGHT: [&str; 2] = [
    "UPDATE characters SET level = 120, energy = 100, current_mana = 100 WHERE name = 'Caster'",
    "INSERT INTO character_skills (character_id, position, skill_key, level)
     SELECT id, place, skill, 0 FROM characters,
            (VALUES (0, 'greater_fortitude'), (1, 'defense')) AS known (place, skill)
     WHERE name = 'Caster'",
];

/// Sends the refused cast and then Greater Fortitude, which has to be the only one heard and paid.
async fn assert_knight_is_refused(scene: &mut Scene, skill: u8, target: [u8; 2]) {
    let echo = echo_of(GREATER_FORTITUDE, scene.caster.key, scene.caster.key);

    cast(&mut scene.caster, skill, target).await;
    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), 78);
    let shown = next_of(&mut scene.receiver.client, &[0x18, 0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

/// The next packet with any of these codes.
async fn next_of(client: &mut Client, codes: &[u8]) -> Packet {
    loop {
        let packet = client.receive().await;
        if codes.contains(&packet.code()) {
            return packet;
        }
    }
}

#[sqlx::test]
async fn a_support_for_oneself_is_refused_on_another_player(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &KNIGHT).await;
    let mut scene = scene(&pool, "aid-self-only").await;
    let other = scene.receiver.key;

    assert_knight_is_refused(&mut scene, GREATER_FORTITUDE, other).await;
}

const WORN_SHIELD: [&str; 2] = [
    "UPDATE characters SET strength = 100 WHERE name = 'Caster'",
    "INSERT INTO items (character_id, location, slot, definition, level, durability)
     SELECT id, 'equipment', 1, 'small_shield', 0, 22 FROM characters WHERE name = 'Caster'",
];

/// The knight wearing a small shield, in a copy of the season where that shield can give Defense.
async fn shield_scene(pool: &PgPool, label: &str, setup: &[&'static str]) -> (Generation, Scene) {
    seed_pair(pool, OPEN_CELL, RECEIVER_CELL, &KNIGHT).await;
    execute(pool, &WORN_SHIELD).await;
    execute(pool, setup).await;
    let generation = Generation::copy(label);
    let items = include_str!("../../../../../generations/season-1/content/items.toml");
    let (before, shield) = items.split_once(r#"[items.small_shield]"#).unwrap();
    let options = r#"options = ["luck", "additional_blocking", "excellent_armor"]"#;
    assert!(shield.contains(options));
    let giving = r#"options = ["luck", "additional_blocking", "excellent_armor"]
grants_skill = "defense""#;
    let shield = shield.replacen(options, giving, 1);
    let items = format!(r#"{before}[items.small_shield]{shield}"#);
    generation.write("content/items.toml", &items);
    let running = start(pool, label, "", |config| generation.apply(config)).await;
    (generation, join(running).await)
}

#[sqlx::test]
async fn a_shield_with_the_skill_option_gives_the_defense(pool: PgPool) {
    let setup = [
        "DELETE FROM character_skills WHERE skill_key = 'defense'",
        "INSERT INTO item_options (item_id, definition, rank)
         SELECT id, 'skill', 1 FROM items WHERE definition = 'small_shield'",
    ];
    let (_generation, mut scene) = shield_scene(&pool, "aid-shield", &setup).await;
    let [high, low] = scene.caster.key;
    // Turned first, so that the direction the others are shown is known.
    let turn = Packet::short(0x18, &[EAST, 0x7a]).unwrap();
    scene.caster.client.send(turn).await;

    cast_on_self(&mut scene.caster, DEFENSE).await;

    let mana = next_of(&mut scene.caster.client, &[0x18, 0x19, 0x27]).await;
    assert_eq!(mana_of(&mana), 70);
    let turned = next_of(&mut scene.receiver.client, &[0x18, 0x19]).await;
    assert_eq!(turned.as_bytes(), [0xc1, 7, 0x18, high, low, EAST, 0x7a]);
    let guarding = next_of(&mut scene.receiver.client, &[0x18, 0x19]).await;
    assert_eq!(guarding.as_bytes(), [0xc1, 7, 0x18, high, low, EAST, 0x12]);
    let quiet = Duration::from_millis(300);
    scene.caster.client.expect_none_of(&[0x18, 0x19], quiet).await;
    scene.receiver.client.expect_none_of(&[0x18, 0x19], quiet).await;
}

#[sqlx::test]
async fn the_shield_defense_is_refused_behind_a_shield_without_the_skill_option(pool: PgPool) {
    let (_generation, mut scene) = shield_scene(&pool, "aid-plain-shield", &[]).await;
    let own = scene.caster.key;

    assert_knight_is_refused(&mut scene, DEFENSE, own).await;
}

#[sqlx::test]
async fn a_third_fortitude_without_enough_ag_is_refused(pool: PgPool) {
    seed_pair(&pool, OPEN_CELL, RECEIVER_CELL, &KNIGHT).await;
    let mut scene = scene(&pool, "aid-no-ag").await;
    for left in [(78, 33), (56, 9)] {
        cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;
        let [_, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
        assert_eq!((mana_of(&mana), ag_of(&mana)), left);
        next(&mut scene.receiver.client, 0x19).await;
    }

    cast_on_self(&mut scene.caster, GREATER_FORTITUDE).await;
    let turn = Packet::short(0x18, &[EAST, 0x7a]).unwrap();
    scene.caster.client.send(turn).await;

    // The turn is the next thing the other player hears of him, and nothing was charged.
    loop {
        let packet = scene.receiver.client.receive().await;
        assert_ne!(packet.code(), 0x19, "a third cast was shown");
        if packet.code() == 0x18 {
            break;
        }
    }
    let quiet = Duration::from_millis(300);
    scene.caster.client.expect_none_of(&[0x19, 0x27], quiet).await;
}

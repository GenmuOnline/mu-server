//! A refused support shows and costs nothing: the accepted cast that follows is the first one seen and paid.

use sqlx::PgPool;

use super::{
    ELF, GREATER_DEFENSE, HEAL, RECEIVER_CELL, Scene, cast, echo_of, execute, first_of_each, mana_of, scene, seed_pair,
};
use crate::attack::{arrivals, still_monster};
use crate::login::start;
use crate::support::delay_resources;
use crate::world::{OPEN_CELL, Player};

const DEFENSE: u8 = 18;
const GREATER_FORTITUDE: u8 = 48;

/// Heals the elf herself, which has to be the first cast anyone hears of and to cost one Heal.
async fn assert_only_the_next_heal_happens(scene: &mut Scene, mana_left: u16) {
    let echo = echo_of(HEAL, scene.caster.key, scene.caster.key);
    cast(&mut scene.caster, HEAL, scene.caster.key).await;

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

/// A knight with 100 mana who knows Greater Fortitude and Defense, without a shield.
const KNIGHT: [&str; 2] = [
    "UPDATE characters SET energy = 100, current_mana = 100 WHERE name = 'Caster'",
    "INSERT INTO character_skills (character_id, position, skill_key, level)
     SELECT id, place, skill, 0 FROM characters,
            (VALUES (0, 'greater_fortitude'), (1, 'defense')) AS known (place, skill)
     WHERE name = 'Caster'",
];

/// Sends the refused cast and then Greater Fortitude, which has to be the only one heard and paid.
async fn assert_knight_is_refused(pool: &PgPool, label: &str, skill: u8, on_the_other: bool) {
    seed_pair(pool, OPEN_CELL, RECEIVER_CELL, &KNIGHT).await;
    let mut scene = scene(pool, label).await;
    let target = if on_the_other {
        scene.receiver.key
    } else {
        scene.caster.key
    };
    let echo = echo_of(GREATER_FORTITUDE, scene.caster.key, scene.caster.key);

    cast(&mut scene.caster, skill, target).await;
    cast(&mut scene.caster, GREATER_FORTITUDE, scene.caster.key).await;

    let [shown, mana] = first_of_each(&mut scene.caster.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo);
    assert_eq!(mana_of(&mana), 78);
    let [shown] = first_of_each(&mut scene.receiver.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo);
}

#[sqlx::test]
async fn a_support_for_oneself_is_refused_on_another_player(pool: PgPool) {
    assert_knight_is_refused(&pool, "aid-self-only", GREATER_FORTITUDE, true).await;
}

#[sqlx::test]
async fn the_shield_defense_is_refused_without_a_shield(pool: PgPool) {
    assert_knight_is_refused(&pool, "aid-no-shield", DEFENSE, false).await;
}

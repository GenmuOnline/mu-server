//! A player who resumes a character within the grace has a new number of its own; the others keep the old one.

use sqlx::PgPool;

use super::{
    ELF, HEAL, RECEIVER_CELL, Scene, cast, cast_on_self, echo_of, execute, in_order, life_now, mana_of, scene,
    seed_pair, sees_players,
};
use crate::world::{OPEN_CELL, Player};

/// Two elves who know Heal, the first of them back on a new connection after losing hers.
async fn resumed_scene(pool: &PgPool, label: &str) -> (Scene, [u8; 2]) {
    seed_pair(pool, OPEN_CELL, RECEIVER_CELL, &ELF).await;
    execute(
        pool,
        &[
            "UPDATE characters SET class = 'fairy_elf', energy = 200, current_mana = 100 WHERE name = 'Receiver'",
            "INSERT INTO character_skills (character_id, position, skill_key, level)
             SELECT id, 0, 'heal', 0 FROM characters WHERE name = 'Receiver'",
        ],
    )
    .await;
    let Scene {
        _running: running,
        caster,
        receiver,
    } = scene(pool, label).await;
    let original = caster.key;
    drop(caster);
    let mut returned = Player::login(&running, "Player", false).await;
    // The place keeps the old number for as long as the others see it.
    assert_ne!(returned.key, original);
    returned.select("Caster").await;
    sees_players(&mut returned.client, &["Receiver"]).await;
    let scene = Scene {
        _running: running,
        caster: returned,
        receiver,
    };
    (scene, original)
}

#[sqlx::test]
async fn a_returned_elf_heals_herself_by_her_new_number_while_others_see_the_old(pool: PgPool) {
    let (mut scene, original) = resumed_scene(&pool, "aid-resumed-self").await;
    let own = scene.caster.key;

    cast_on_self(&mut scene.caster, HEAL).await;

    let [life, shown, mana] = in_order(&mut scene.caster.client, [0x26, 0x19, 0x27]).await;
    assert_eq!(life.as_bytes(), life_now(75));
    assert_eq!(shown.as_bytes(), echo_of(HEAL, own, own));
    assert_eq!(mana_of(&mana), 80);
    let [shown] = in_order(&mut scene.receiver.client, [0x19]).await;
    assert_eq!(shown.as_bytes(), echo_of(HEAL, original, original));
}

#[sqlx::test]
async fn a_returned_elf_is_healed_by_the_number_the_others_still_see(pool: PgPool) {
    let (mut scene, original) = resumed_scene(&pool, "aid-resumed-other").await;
    let (own, healer) = (scene.caster.key, scene.receiver.key);

    cast(&mut scene.receiver, HEAL, original).await;

    let [life, shown] = in_order(&mut scene.caster.client, [0x26, 0x19]).await;
    // 30, plus 45.
    assert_eq!(life.as_bytes(), life_now(75));
    assert_eq!(shown.as_bytes(), echo_of(HEAL, healer, own));
    let [shown, mana] = in_order(&mut scene.receiver.client, [0x19, 0x27]).await;
    assert_eq!(shown.as_bytes(), echo_of(HEAL, healer, original));
    assert_eq!(mana_of(&mana), 80);
}

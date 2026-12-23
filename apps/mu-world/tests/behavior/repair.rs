//! What a player pays to repair, where it is accepted and what survives of the wear.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::inventory::request;
use crate::login::start;
use crate::program::Running;
use crate::world::{OPEN_CELL, Player, seed};

const SHOP_CELL: [u8; 2] = [116, 141];
const WEAPON_HAND: u8 = 0;
const FIRST_RING: u8 = 10;
const BACKPACK: u8 = 12;
const STARTING_ZEN: i64 = 1_000_000;
const REFUSED: [u8; 8] = [0xc1, 8, 0x34, 0, 0, 0, 0, 0];

async fn seed_owner(pool: &PgPool, level: i32, cell: [u8; 2]) {
    seed(pool, "Player", "Knight", cell).await;
    sqlx::query("UPDATE characters SET level = $1, strength = 100, zen = $2 WHERE name = 'Knight'")
        .bind(level)
        .bind(STARTING_ZEN)
        .execute(pool)
        .await
        .unwrap();
}

async fn seed_worn(pool: &PgPool, slot: u8, definition: &str, durability: i32) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', $1, $2, 0, $3 FROM characters WHERE name = 'Knight'",
    )
    .bind(i32::from(slot))
    .bind(definition)
    .bind(durability)
    .execute(pool)
    .await
    .unwrap();
}

/// The wire bytes of the only item carried.
async fn enter(player: &mut Player) -> [u8; 7] {
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    let inventory = player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[3..5], &[0xf3, 0x10]);
    inventory.as_bytes()[7..14].try_into().unwrap()
}

async fn damaged_axe(pool: &PgPool, label: &str, level: i32, cell: [u8; 2]) -> (Running, Player) {
    seed_owner(pool, level, cell).await;
    seed_worn(pool, WEAPON_HAND, "small_axe", 5).await;
    let running = start(pool, label, "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter(&mut player).await;
    (running, player)
}

async fn repair(player: &mut Player, slot: u8, from_inventory: u8) {
    player
        .client
        .send(Packet::encrypted_short(0x34, &[slot, from_inventory]).unwrap())
        .await;
}

async fn refused(player: &mut Player) {
    assert_eq!(player.client.receive().await.as_bytes(), REFUSED);
}

/// The Zen announced after repairing the axe, which must be what was persisted.
async fn repaired(player: &mut Player, pool: &PgPool) -> i64 {
    let durability = player.client.receive().await;
    assert_eq!(durability.as_bytes(), [0xc1, 6, 0x2a, WEAPON_HAND, 18, 0]);
    let result = player.client.receive().await;
    assert_eq!(&result.as_bytes()[..4], &[0xc1, 8, 0x34, 0]);
    let zen = i64::from(u32::from_le_bytes(result.as_bytes()[4..8].try_into().unwrap()));
    assert!(zen < STARTING_ZEN);
    assert_eq!(persisted(pool).await, (zen, 18));
    zen
}

async fn persisted(pool: &PgPool) -> (i64, i32) {
    sqlx::query_as(
        "SELECT c.zen, i.durability::int4 FROM characters c JOIN items i ON i.character_id = c.id
         WHERE c.name = 'Knight'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn open_shop(player: &mut Player) {
    assert_eq!(player.client.receive().await.code(), 0x13);
    player
        .client
        .send(Packet::encrypted_short(0x30, &1_u16.to_be_bytes()).unwrap())
        .await;
    for code in [0xb2, 0x30, 0x31] {
        assert_eq!(player.client.receive().await.code(), code);
    }
}

#[sqlx::test]
async fn a_repairer_serves_only_its_open_window(pool: PgPool) {
    let (_running, mut player) = damaged_axe(&pool, "repair-window", 1, SHOP_CELL).await;
    repair(&mut player, WEAPON_HAND, 0).await;
    // The npc appearance may arrive before or after the refusal.
    let first = player.client.receive().await;
    let second = player.client.receive().await;
    assert!([&first, &second].iter().any(|packet| packet.as_bytes() == REFUSED));
    assert_eq!(persisted(&pool).await, (STARTING_ZEN, 5));
    player
        .client
        .send(Packet::encrypted_short(0x30, &1_u16.to_be_bytes()).unwrap())
        .await;
    for code in [0xb2, 0x30, 0x31] {
        assert_eq!(player.client.receive().await.code(), code);
    }
    repair(&mut player, WEAPON_HAND, 0).await;
    repaired(&mut player, &pool).await;
}

#[sqlx::test]
async fn closing_the_window_ends_the_right_to_repair(pool: PgPool) {
    let (_running, mut player) = damaged_axe(&pool, "repair-closed", 1, SHOP_CELL).await;
    open_shop(&mut player).await;
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    repair(&mut player, WEAPON_HAND, 0).await;
    refused(&mut player).await;
    assert_eq!(persisted(&pool).await, (STARTING_ZEN, 5));
}

#[sqlx::test]
async fn repairing_again_charges_nothing_and_survives_a_return(pool: PgPool) {
    let (running, mut player) = damaged_axe(&pool, "repair-again", 1, SHOP_CELL).await;
    open_shop(&mut player).await;
    repair(&mut player, WEAPON_HAND, 0).await;
    let zen = repaired(&mut player, &pool).await;
    repair(&mut player, WEAPON_HAND, 0).await;
    refused(&mut player).await;
    drop(player);
    let mut returned = Player::login(&running, "Player", false).await;
    enter(&mut returned).await;
    assert_eq!(persisted(&pool).await, (zen, 18));
}

#[sqlx::test]
async fn self_repair_is_refused_below_level_50(pool: PgPool) {
    let (_running, mut player) = damaged_axe(&pool, "self-repair-49", 49, OPEN_CELL).await;
    repair(&mut player, WEAPON_HAND, 1).await;
    refused(&mut player).await;
    assert_eq!(persisted(&pool).await, (STARTING_ZEN, 5));
}

#[sqlx::test]
async fn self_repair_charges_from_level_50(pool: PgPool) {
    let (_running, mut player) = damaged_axe(&pool, "self-repair-50", 50, OPEN_CELL).await;
    repair(&mut player, WEAPON_HAND, 1).await;
    repaired(&mut player, &pool).await;
}

/// Every point of periodic wear costs one unit of durability, once a second.
fn fast_wear(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/content/wear.toml");
    let fast = shipped
        .replacen("periodic_limit = 564", "periodic_limit = 1", 1)
        .replacen("periodic_interval = 10", "periodic_interval = 1", 1);
    generation.write("content/wear.toml", &fast);
    generation
}

#[sqlx::test]
async fn a_worn_ring_loses_durability_and_an_item_move_saves_it(pool: PgPool) {
    seed_owner(&pool, 100, OPEN_CELL).await;
    seed_worn(&pool, FIRST_RING, "wizard_ring", 30).await;
    let generation = fast_wear("ring-wear");
    let running = start(&pool, "ring-wear", "", |config| generation.apply(config)).await;
    let mut player = Player::login(&running, "Player", false).await;
    let ring = enter(&mut player).await;
    let first = player.client.receive_within(Duration::from_secs(10)).await;
    assert_eq!(&first.as_bytes()[..4], &[0xc1, 6, 0x2a, FIRST_RING]);
    let mut seen = i32::from(first.as_bytes()[4]);
    assert!(seen < 30);
    request(&mut player.client, FIRST_RING, BACKPACK, ring).await;
    loop {
        let packet = player.client.receive().await;
        match packet.code() {
            0x2a => seen = i32::from(packet.as_bytes()[4]),
            0x24 => break,
            _ => {}
        }
    }
    assert_eq!(persisted(&pool).await, (STARTING_ZEN, seen));
    player.client.expect_no_opcode(0x2a, Duration::from_secs(3)).await;
    assert_eq!(persisted(&pool).await, (STARTING_ZEN, seen));
}

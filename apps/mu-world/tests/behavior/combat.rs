//! What a player sees of their maximums and current values when their equipment changes.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::inventory::request;
use crate::login::start;
use crate::program::Running;
use crate::world::{OPEN_CELL, Player, seed};

pub(super) const SHIELD_HAND: u8 = 1;
pub(super) const BACKPACK: u8 = 12;

/// A level 11 knight with an excellent shield that adds 4% of life (130) and mana (25).
pub(super) async fn seed_shielded_knight(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "UPDATE characters SET level = 11, strength = 100, current_health = 135, current_mana = 26
         WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH shield AS (
             INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'equipment', 1, 'small_shield', 0, 22 FROM characters WHERE name = 'Knight'
             RETURNING id
         )
         INSERT INTO item_options (item_id, definition, rank) SELECT id, option, 1 FROM shield CROSS JOIN (VALUES ('excellent_maximum_mana'), ('excellent_maximum_life')) AS flags(option)",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// The life, mana and AG of the entry packet, each as current and maximum, and the item held.
pub(super) async fn enter(player: &mut Player) -> ([u16; 6], [u8; 7]) {
    player.select("Knight").await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[..4], &[0xc3, 52, 0xf3, 3]);
    let words = std::array::from_fn(|i| {
        let at = 26 + i * 2;
        u16::from_le_bytes([entry.as_bytes()[at], entry.as_bytes()[at + 1]])
    });
    let inventory = player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[3..5], &[0xf3, 0x10]);
    (words, inventory.as_bytes()[7..14].try_into().unwrap())
}

async fn shielded_player(pool: &PgPool, label: &str) -> (Running, Player, [u8; 7]) {
    seed_shielded_knight(pool).await;
    let running = start(pool, label, "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    let (_, shield) = enter(&mut player).await;
    (running, player, shield)
}

/// Moves the shield and returns the resource packets; the move result may arrive among them.
pub(super) async fn move_shield(
    player: &mut Player,
    (from, to): (u8, u8),
    shield: [u8; 7],
    changes: usize,
) -> Vec<Packet> {
    request(&mut player.client, from, to, shield).await;
    let mut packets = Vec::new();
    for _ in 0..=changes {
        packets.push(player.client.receive().await);
    }
    let results: Vec<_> = packets.iter().filter(|packet| packet.code() == 0x24).collect();
    assert_eq!(results.len(), 1);
    assert_eq!(&results[0].as_bytes()[..5], &[0xc3, 12, 0x24, 0, to]);
    packets.retain(|packet| packet.code() != 0x24);
    packets
}

pub(super) fn bytes(packets: &[Packet]) -> Vec<&[u8]> {
    packets.iter().map(Packet::as_bytes).collect()
}

#[sqlx::test]
async fn entry_shows_the_values_given_by_the_worn_equipment(pool: PgPool) {
    seed_shielded_knight(&pool).await;
    let running = start(&pool, "entry-with-shield", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    let (words, _) = enter(&mut player).await;
    assert_eq!(words, [135, 135, 26, 26, 18, 36]);
}

#[sqlx::test]
async fn removing_the_shield_lowers_the_maximums_and_trims_the_current_values(pool: PgPool) {
    let (_running, mut player, shield) = shielded_player(&pool, "remove-shield").await;
    let packets = move_shield(&mut player, (SHIELD_HAND, BACKPACK), shield, 4).await;
    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xff, 0, 130, 0][..],
            &[0xc1, 7, 0x26, 0xfe, 0, 130, 0][..],
            &[0xc1, 8, 0x27, 0xfe, 0, 25, 0, 36][..],
            &[0xc1, 8, 0x27, 0xff, 0, 25, 0, 18][..],
        ]
    );
}

#[sqlx::test]
async fn wearing_the_shield_again_raises_the_maximums_without_healing(pool: PgPool) {
    let (_running, mut player, shield) = shielded_player(&pool, "wear-shield-again").await;
    move_shield(&mut player, (SHIELD_HAND, BACKPACK), shield, 4).await;
    let packets = move_shield(&mut player, (BACKPACK, SHIELD_HAND), shield, 2).await;
    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xfe, 0, 135, 0][..],
            &[0xc1, 8, 0x27, 0xfe, 0, 26, 0, 36][..],
        ]
    );
}

#[sqlx::test]
async fn a_refused_move_changes_no_value(pool: PgPool) {
    let (_running, mut player, shield) = shielded_player(&pool, "refused-shield-move").await;
    sqlx::query("UPDATE characters SET has_items_locked = true WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    request(&mut player.client, SHIELD_HAND, BACKPACK, shield).await;
    assert_eq!(&player.client.receive().await.as_bytes()[..4], &[0xc3, 12, 0x24, 0xff]);
    player.client.expect_silence(Duration::from_millis(150)).await;
}

#[sqlx::test]
async fn returning_within_the_grace_keeps_the_trimmed_values(pool: PgPool) {
    let (running, mut player, shield) = shielded_player(&pool, "return-after-trim").await;
    move_shield(&mut player, (SHIELD_HAND, BACKPACK), shield, 4).await;
    move_shield(&mut player, (BACKPACK, SHIELD_HAND), shield, 2).await;
    drop(player);

    let mut returned = Player::login(&running, "Player", false).await;
    let (words, _) = enter(&mut returned).await;
    // The saved character still says 135 and 26: the world owns the current values.
    assert_eq!(words, [130, 135, 25, 26, 18, 36]);
}

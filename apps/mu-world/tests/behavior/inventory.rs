use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::support::Client;
use crate::world::{OPEN_CELL, Player, seed};

const AXE: [u8; 7] = [0, 0, 18, 0, 0, 0x10, 0];

async fn request(client: &mut Client, source: u8, target: u8, item: [u8; 7]) {
    let mut body = vec![0, source];
    body.extend(item);
    body.extend([0, target]);
    client.send(Packet::encrypted_short(0x24, &body).unwrap()).await;
}

async fn refused(client: &mut Client) {
    assert_eq!(&client.receive().await.as_bytes()[..4], &[0xc3, 12, 0x24, 0xff]);
}

#[sqlx::test]
async fn an_empty_source_cannot_create_an_item_from_the_cursor(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let running = start(&pool, "empty-source", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    request(&mut player.client, 0, 12, AXE).await;
    refused(&mut player.client).await;
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
}

async fn with_axe(pool: &PgPool, label: &str) -> (crate::program::Running, Player) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
    let world = start(pool, label, "[presence]\nleave_seconds = 1", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    expect_axe(&mut player, 0).await;
    (world, player)
}

async fn expect_axe(player: &mut Player, slot: u8) {
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    let packet = player.client.receive().await;
    assert_eq!(&packet.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, slot]);
    assert_eq!(&packet.as_bytes()[7..], &AXE);
}

async fn moved(client: &mut Client, target: u8) {
    let packet = client.receive().await;
    assert_eq!(&packet.as_bytes()[..5], &[0xc3, 12, 0x24, 0, target]);
    assert_eq!(&packet.as_bytes()[5..], &AXE);
}

async fn moves_committed(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE kind = 'moved'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_duplicate_drop_moves_one_item_once_and_survives_reconnection(pool: PgPool) {
    let (world, mut player) = with_axe(&pool, "move-duplicate").await;
    request(&mut player.client, 0, 12, AXE).await;
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
    refused(&mut player.client).await;
    assert_eq!(moves_committed(&pool).await, 1);
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    expect_axe(&mut returned, 12).await;
    request(&mut returned.client, 12, 0, AXE).await;
    moved(&mut returned.client, 0).await;
    assert_eq!(moves_committed(&pool).await, 2);
    returned
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    assert_eq!(returned.client.receive().await.code(), 0x0d);
    assert_eq!(returned.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    expect_axe(&mut returned, 0).await;
}

#[sqlx::test]
async fn an_invalid_destination_or_mismatched_cursor_preserves_the_equipped_item(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "invalid-drop").await;
    let mut sword = AXE;
    sword[0] = 1;
    for (item, slot) in [(AXE, 75), (AXE, 76), (AXE, 2), (sword, 12)] {
        request(&mut player.client, 0, slot, item).await;
        refused(&mut player.client).await;
    }
    assert_eq!(moves_committed(&pool).await, 0);
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
}

#[sqlx::test]
async fn a_lock_set_after_entry_denies_the_move_at_commit(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "item-lock").await;
    sqlx::query("UPDATE characters SET has_items_locked=true WHERE name='Knight'")
        .execute(&pool)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    refused(&mut player.client).await;
    assert_eq!(moves_committed(&pool).await, 0);
}

#[sqlx::test]
async fn nearby_players_see_the_piece_only_after_commit(pool: PgPool) {
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let (world, mut player) = with_axe(&pool, "move-watched").await;
    let mut watcher = Player::login(&world, "Second", false).await;
    watcher.enter("Watcher", [178, 117]).await;
    assert_eq!(player.client.receive().await.code(), 0x12);
    assert_eq!(watcher.client.receive().await.code(), 0x12);
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE items IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    watcher
        .client
        .expect_silence(std::time::Duration::from_millis(120))
        .await;
    lock.commit().await.unwrap();
    moved(&mut player.client, 12).await;
    let [high, low] = player.key;
    assert_eq!(
        watcher.client.receive().await.as_bytes(),
        [0xc1, 12, 0x25, high, low, 255, 0, 0, 255, 0, 255, 0]
    );
    request(&mut player.client, 12, 0, AXE).await;
    moved(&mut player.client, 0).await;
    let packet = watcher.client.receive().await;
    assert_eq!(&packet.as_bytes()[..5], &[0xc1, 12, 0x25, high, low]);
    assert_eq!(&packet.as_bytes()[5..], &AXE);
}

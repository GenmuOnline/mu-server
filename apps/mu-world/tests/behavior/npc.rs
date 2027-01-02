use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::world::{Player, seed};

const SHORT_WAIT: Duration = Duration::from_millis(200);

pub(super) async fn talk(player: &mut Player, key: u16) {
    player
        .client
        .send(Packet::encrypted_short(0x30, &key.to_be_bytes()).unwrap())
        .await;
}

pub(super) async fn shop_window(player: &mut Player) {
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 6, 0xb2, 0x1a, 2, 0]);
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 8, 0x30, 0, 0, 0, 0, 0]);
}

#[sqlx::test]
async fn shop_visibility_interaction_and_admitted_movement(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "npc-shop", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    let appearance = player.client.receive().await;
    assert_eq!(
        appearance.as_bytes(),
        [
            0xc2, 0, 37, 0x13, 2, 0, 1, 0, 251, 0, 0, 0, 0, 116, 141, 116, 141, 0x30, 0, 0, 0, 0, 7, 0, 255, 0, 0, 0,
            0, 123, 133, 123, 133, 0x10, 0, 0, 0
        ]
    );
    talk(&mut player, 2).await;
    talk(&mut player, 4799).await;
    player.client.send(Packet::short(0x82, &[]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 3, 0x82]);
    player.client.expect_silence(SHORT_WAIT).await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    let stock = player.client.receive().await;
    assert_eq!(
        stock.as_bytes(),
        [
            0xc2, 0, 22, 0x31, 0, 2, 0, 0, 0, 20, 0, 0, 0, 0, 1, 0, 0, 18, 0, 0, 0x10, 0
        ]
    );
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.client.send(Packet::short(0x82, &[]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 3, 0x82]);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.step_east([116, 141], false).await;
    let moved = player.client.receive().await;
    assert_eq!(moved.code(), 0xd3);
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes()[3], 255);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balance, 1000);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_shop_accepts_the_inclusive_distance_boundary(pool: PgPool) {
    seed(&pool, "Player", "Knight", [121, 141]).await;
    let world = start(&pool, "npc-boundary", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [121, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_refused_walk_keeps_the_shop_open(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-refused-walk", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    player
        .client
        .send(Packet::short(0xd3, &[116, 141, 0x72, 0x77]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn reconnecting_clears_the_open_shop_and_reintroduces_the_npc(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-reconnect", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", [116, 141]).await;
    assert_eq!(returned.client.receive().await.code(), 0x13);
    talk(&mut returned, 1).await;
    shop_window(&mut returned).await;
    assert_eq!(returned.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_visible_shop_outside_interaction_range_is_silent(pool: PgPool) {
    seed(&pool, "Player", "Knight", [122, 141]).await;
    let world = start(&pool, "npc-out-of-range", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [122, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
}

#[sqlx::test]
async fn a_standing_d3_turn_keeps_the_shop_open(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let world = start(&pool, "npc-standing-turn", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    player
        .client
        .send(Packet::short(0xd3, &[116, 141, 0x70]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    player.client.expect_silence(SHORT_WAIT).await;
}

#[sqlx::test]
async fn a_shop_opened_during_a_walk_closes_when_range_is_lost(pool: PgPool) {
    seed(&pool, "Player", "Knight", [121, 141]).await;
    let world = start(&pool, "npc-walk-range", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [121, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    player
        .client
        .send(Packet::short(0xd3, &[121, 141, 0x32, 0x37]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0xd3);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes()[3], 255);
    talk(&mut player, 4799).await;
    tokio::time::sleep(Duration::from_millis(900)).await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
}

#[sqlx::test]
async fn a_shop_purchase_debits_zen_and_creates_the_displayed_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-purchase", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    let zen = player.client.receive().await;
    assert_eq!(zen.as_bytes(), [0xc3, 9, 0x22, 0xfe, 0, 0, 2, 0xf8, 0]);
    let result = player.client.receive().await;
    assert_eq!(result.as_bytes(), [0xc1, 11, 0x32, 12, 0, 0, 20, 0, 0, 0, 0]);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balance, 760);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'kris'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    let (history, receipts): (i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM item_history_entries WHERE kind = 'created'), (SELECT count(*) FROM applied_operations WHERE kind = 'inventory')").fetch_one(&pool).await.unwrap();
    assert_eq!((history, receipts), (1, 1));
}

#[sqlx::test]
async fn repeated_orders_create_distinct_items_and_sale_destroys_only_the_selected_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-repeat-sale", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player
        .client
        .send_sequence([
            Packet::encrypted_short(0x32, &[0]).unwrap(),
            Packet::encrypted_short(0x32, &[0]).unwrap(),
        ])
        .await;
    for slot in [12, 13] {
        assert_eq!(player.client.receive().await.code(), 0x22);
        assert_eq!(player.client.receive().await.as_bytes()[3], slot);
    }
    let ids: Vec<String> = sqlx::query_scalar("SELECT id::text FROM items ORDER BY slot")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
    player.client.send(Packet::encrypted_short(0x33, &[12]).unwrap()).await;
    assert_eq!(
        player.client.receive().await.as_bytes(),
        [0xc1, 8, 0x33, 1, 0x59, 0x02, 0, 0]
    );
    let remaining: Vec<String> = sqlx::query_scalar("SELECT id::text FROM items ORDER BY slot")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, [ids[1].clone()]);
}

#[sqlx::test]
async fn a_closed_shop_and_insufficient_zen_leave_inventory_unchanged(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-refusal", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(
        player.client.receive().await.as_bytes(),
        [0xc1, 11, 0x32, 255, 0, 0, 0, 0, 0, 0, 0]
    );
    player.client.send(Packet::short(0x31, &[]).unwrap()).await;
    player.client.send(Packet::encrypted_short(0x32, &[1]).unwrap()).await;
    assert_eq!(
        player.client.receive().await.as_bytes(),
        [0xc1, 11, 0x32, 255, 0, 0, 0, 0, 0, 0, 0]
    );
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((balance, count), (100, 0));
}

#[sqlx::test]
async fn a_full_backpack_refuses_the_purchase_without_spending(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', cell, 'box_of_luck', 0, 1 FROM characters CROSS JOIN generate_series(0,63) AS cells(cell) WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "shop-full", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes()[3], 255);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((balance, count), (1000, 64));
}

#[sqlx::test]
async fn a_sale_above_the_zen_cap_keeps_the_original_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 2000000000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let world = start(&pool, "shop-cap", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x33, &[12]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes()[3], 0);
    let remaining: String = sqlx::query_scalar("SELECT id::text FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, id);
}

#[sqlx::test]
async fn reconnect_after_purchase_commit_restores_the_item_and_zen(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-disconnect", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'kris'")
                .fetch_one(&pool)
                .await
                .unwrap();
            if count == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.select("Knight").await;
    returned.client.receive().await;
    let inventory = returned.client.receive().await;
    returned.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, 12]);
    assert_eq!(&inventory.as_bytes()[7..], &[0, 0, 20, 0, 0, 0, 0]);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balance, 760);
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn a_shop_purchase_succeeds_with_the_obfuscated_client(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-protected-client", "", |config| {
        config.replace("obfuscation = false", "obfuscation = true")
    })
    .await;
    let mut player = Player::login(&world, "Player", true).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(player.client.receive().await.code(), 0x22);
    assert_eq!(player.client.receive().await.as_bytes()[3], 12);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balance, 760);
}

#[sqlx::test]
async fn an_uncertain_purchase_waits_for_its_receipt_before_replying(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-uncertain", "", crate::support::delay_resources).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE database = (SELECT oid FROM pg_database WHERE datname = current_database()) AND relation = 'applied_operations'::regclass AND NOT granted)").fetch_one(&pool).await.unwrap();
            if blocked { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("purchase reaches the receipt lock");
    player.client.expect_silence(Duration::from_millis(5300)).await;
    lock.commit().await.unwrap();
    let reply = player.client.receive().await;
    let applied = reply.code() == 0x22;
    if applied {
        assert_eq!(player.client.receive().await.as_bytes()[3], 12);
    } else {
        assert_eq!(reply.code(), 0x32);
        assert_eq!(reply.as_bytes()[3], 255);
    }
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'kris'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((balance, count), if applied { (760, 1) } else { (1000, 0) });
}

#[sqlx::test]
async fn competing_orders_cannot_spend_the_same_zen_twice(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 240 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-competing", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player
        .client
        .send_sequence([
            Packet::encrypted_short(0x32, &[0]).unwrap(),
            Packet::encrypted_short(0x32, &[0]).unwrap(),
        ])
        .await;
    assert_eq!(player.client.receive().await.code(), 0x22);
    assert_eq!(player.client.receive().await.as_bytes()[3], 12);
    assert_eq!(player.client.receive().await.as_bytes()[3], 255);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'kris'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!((balance, count), (0, 1));
}

#[sqlx::test]
async fn worn_gear_is_not_sold_without_a_supported_durability_policy(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 10 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let world = start(&pool, "shop-worn", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x33, &[12]).unwrap()).await;
    assert_eq!(player.client.receive().await.as_bytes()[3], 0);
    let remaining: String = sqlx::query_scalar("SELECT id::text FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(remaining, id);
}

#[sqlx::test]
async fn a_large_balance_is_saturated_in_the_purchase_reply(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 5000000000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "shop-large-zen", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    player.client.receive().await;
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    player.client.receive().await;
    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(
        player.client.receive().await.as_bytes(),
        [0xc3, 9, 0x22, 0xfe, 255, 255, 255, 255, 0]
    );
    assert_eq!(player.client.receive().await.as_bytes()[3], 12);
    let balance: i64 = sqlx::query_scalar("SELECT zen FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(balance, 4_999_999_760);
}
#[sqlx::test]
async fn purchased_potions_keep_the_displayed_level_and_count_after_reentry(pool: PgPool) {
    seed(&pool, "Player", "Knight", [127, 86]).await;
    sqlx::query("UPDATE characters SET zen = 200000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let world = start(&pool, "potion-reentry", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [127, 86]).await;
    let visible = player.client.receive().await;
    assert_eq!(visible.code(), 0x13);
    let vendor = visible.as_bytes()[5..]
        .chunks_exact(16)
        .find(|npc| npc[2..4] == [0, 253])
        .expect("Potion Girl at her shop in Lorencia");
    talk(&mut player, u16::from_be_bytes([vendor[0], vendor[1]])).await;
    shop_window(&mut player).await;
    let stock = player.client.receive().await;
    assert_eq!(stock.code(), 0x31);
    let potion = [3, 11 << 3, 255, 0, 0, 14 << 4, 0];
    assert!(
        stock.as_bytes()[6..]
            .chunks_exact(8)
            .any(|row| row[0] == 12 && row[1..] == potion)
    );
    player.client.send(Packet::encrypted_short(0x32, &[12]).unwrap()).await;
    assert_eq!(player.client.receive().await.code(), 0x22);
    let purchase = player.client.receive().await;
    assert_eq!(&purchase.as_bytes()[..4], &[0xc1, 11, 0x32, 12]);
    assert_eq!(&purchase.as_bytes()[4..], &potion);
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.select("Knight").await;
    assert_eq!(returned.client.receive().await.code(), 0xf3);
    let inventory = returned.client.receive().await;
    returned.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, 12]);
    assert_eq!(&inventory.as_bytes()[7..], &potion);
    let saved: (i64, i32) = sqlx::query_as(
        "SELECT c.zen, i.durability FROM characters c JOIN items i ON i.character_id = c.id WHERE c.name = 'Knight'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(saved, (8800, 255));
}

#[sqlx::test]
async fn buying_wings_with_an_ungraded_selector_saves_the_selector_only(pool: PgPool) {
    seed(&pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let generation = crate::characters::Generation::copy("shop-wing-selector");
    let stock = include_str!("../../../../generations/season-1/content/shops.toml").replace(
        r#"{ slot = 0, item = "kris", raw_price = 245 }"#,
        r#"{ slot = 0, item = "wings_of_dragon", raw_price = 245, durability = 20, options = { wing_special = 32 } }"#,
    ).replace("{ slot = 1, item = \"small_axe\"", "{ slot = 3, item = \"small_axe\"");
    generation.write("content/shops.toml", &stock);
    generation.write(
        "content/npcs.toml",
        include_str!("../../../../generations/season-1/content/npcs.toml"),
    );
    let world = start(&pool, "shop-wing-selector", "", |config| generation.apply(config)).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.enter("Knight", [116, 141]).await;
    assert_eq!(player.client.receive().await.code(), 0x13);
    talk(&mut player, 1).await;
    shop_window(&mut player).await;
    assert_eq!(player.client.receive().await.code(), 0x31);

    player.client.send(Packet::encrypted_short(0x32, &[0]).unwrap()).await;
    assert_eq!(player.client.receive().await.code(), 0x22);
    let purchase = player.client.receive().await;
    assert_eq!(purchase.as_bytes(), [0xc1, 11, 0x32, 12, 5, 0, 20, 0x20, 0, 0xc0, 0]);
    let options: Vec<(String, i16)> = sqlx::query_as(
        "SELECT o.definition, o.rank FROM item_options o JOIN items i ON i.id = o.item_id
         WHERE i.definition = 'wings_of_dragon'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(options, [("wing_additional_damage_selected".into(), 1)]);
}

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::world::{OPEN_CELL, neighbors, neighbors_with_mode};

#[sqlx::test]
async fn nearby_players_open_and_cancel_a_trade(pool: PgPool) {
    let (_running, mut first, mut second) = neighbors(&pool, "trade-open-cancel", OPEN_CELL).await;
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    let invitation = second.client.receive().await;
    assert_eq!(invitation.code(), 0x36);
    assert_eq!(&invitation.as_bytes()[3..9], b"Knight");
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    first.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
}

#[sqlx::test]
async fn item_and_zen_trade_settles_once_with_the_original_item_id(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};

    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let original: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability) \
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "trade-item-zen", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.select("Knight").await;
    assert_eq!(first.client.receive().await.code(), 0xf3);
    let inventory = first.client.receive().await;
    first.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, 12]);
    second.enter("Watcher", [178, 117]).await;
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    let item = [0, 0, 20, 0, 0, 0, 0];
    let mut movement = vec![0, 12];
    movement.extend(item);
    movement.extend([1, 0]);
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    let mut returned = vec![1, 0];
    returned.extend(item);
    returned.extend([0, 12]);
    first
        .client
        .send(Packet::encrypted_short(0x24, &returned).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[0, 12]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x38, 0]);
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    first.client.send(Packet::short(0x3a, &[0, 10, 0, 0, 0]).unwrap()).await;
    assert_eq!(first.client.receive().await.code(), 0x22);
    assert_eq!(first.client.receive().await.code(), 0x3a);
    assert_eq!(second.client.receive().await.code(), 0x3b);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    let mut reposition = vec![1, 0];
    reposition.extend(item);
    reposition.extend([1, 1]);
    first
        .client
        .send(Packet::encrypted_short(0x24, &reposition).unwrap())
        .await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 2]);
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 1]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 0]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x38, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    for (player, expected_zen, expected_inventory) in [
        (&mut first, 90, vec![0xc4, 0, 6, 0xf3, 0x10, 0]),
        (
            &mut second,
            10,
            vec![0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, 20, 0, 0, 0, 0],
        ),
    ] {
        let mut saw_zen = false;
        loop {
            let packet = player.client.receive().await;
            if packet.code() == 0x22 {
                assert_eq!(packet.as_bytes(), [0xc3, 9, 0x22, 0xfe, 0, 0, 0, expected_zen, 0]);
                saw_zen = true;
            }
            if packet.code() == 0x3d {
                assert_eq!(packet.as_bytes()[3], 1);
                assert!(saw_zen);
                assert_eq!(player.client.receive().await.as_bytes(), expected_inventory);
                break;
            }
        }
    }
    let (owner, item_id): (String, String) = sqlx::query_as(
        "SELECT characters.name, items.id::text FROM items JOIN characters ON characters.id = items.character_id WHERE items.id::text = $1",
    ).bind(&original).fetch_one(&pool).await.unwrap();
    assert_eq!((owner.as_str(), item_id.as_str()), ("Watcher", original.as_str()));
    let balances: Vec<(String, i64)> = sqlx::query_as("SELECT name, zen FROM characters ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(balances, [("Knight".into(), 90), ("Watcher".into(), 10)]);
    drop(second);
    let mut returned = Player::login(&running, "Second", false).await;
    returned.select("Watcher").await;
    let entry = returned.client.receive().await;
    assert_eq!(&entry.as_bytes()[40..44], &10_u32.to_le_bytes());
    assert_eq!(
        returned.client.receive().await.as_bytes(),
        [0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, 20, 0, 0, 0, 0]
    );
    returned.client.expect_empty_skill_list().await;
}

#[sqlx::test]
async fn cancelling_staged_items_and_zen_restores_both_clients_and_database(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};

    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let ids: Vec<String> = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability) \
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters RETURNING id::text",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE characters SET zen = 100")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "trade-cancel-staged", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.select("Knight").await;
    assert_eq!(first.client.receive().await.code(), 0xf3);
    assert_eq!(first.client.receive().await.code(), 0xf3);
    first.client.expect_empty_skill_list().await;
    second.select("Watcher").await;
    assert_eq!(second.client.receive().await.code(), 0xf3);
    assert_eq!(second.client.receive().await.code(), 0xf3);
    second.client.expect_empty_skill_list().await;
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    let item = [0, 0, 20, 0, 0, 0, 0];
    let mut movement = vec![0, 12];
    movement.extend(item);
    movement.extend([1, 0]);
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    second
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&second.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(first.client.receive().await.code(), 0x39);
    first.client.send(Packet::short(0x3a, &[0, 10, 0, 0, 0]).unwrap()).await;
    assert_eq!(first.client.receive().await.code(), 0x22);
    assert_eq!(first.client.receive().await.code(), 0x3a);
    assert_eq!(second.client.receive().await.code(), 0x3b);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    first.client.send(Packet::encrypted_short(0x3c, &[0]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 0]);
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    first.client.expect_silence(std::time::Duration::from_millis(100)).await;
    let mut held = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: i64 =
                sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))")
                    .bind(pid)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            if waiting > 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("settlement waits for the held character row");
    second.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    for player in [&mut first, &mut second] {
        assert_eq!(player.client.receive().await.code(), 0xf3);
        assert_eq!(player.client.receive().await.code(), 0x22);
        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    }
    held.commit().await.unwrap();
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let outcomes: Vec<String> =
                sqlx::query_scalar("SELECT outcome FROM applied_operations WHERE kind = 'inventory'")
                    .fetch_all(&pool)
                    .await
                    .unwrap();
            if !outcomes.is_empty() {
                assert_eq!(outcomes, ["state_changed"]);
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("cancelled settlement records a rejection");
    let after: Vec<String> = sqlx::query_scalar("SELECT id::text FROM items ORDER BY id::text")
        .fetch_all(&pool)
        .await
        .unwrap();
    let mut ids = ids;
    ids.sort();
    assert_eq!(after, ids);
    let balances: Vec<i64> = sqlx::query_scalar("SELECT zen FROM characters ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(balances, [100, 100]);
}

#[sqlx::test]
async fn a_full_receiving_backpack_rejects_trade_without_moving_items(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let original: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', cell, 'box_of_luck', 0, 1 FROM characters CROSS JOIN generate_series(0,63) AS cells(cell) WHERE name = 'Watcher'").execute(&pool).await.unwrap();
    let running = start(&pool, "trade-no-room", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.select("Knight").await;
    assert_eq!(first.client.receive().await.code(), 0xf3);
    assert_eq!(first.client.receive().await.code(), 0xf3);
    first.client.expect_empty_skill_list().await;
    second.select("Watcher").await;
    assert_eq!(second.client.receive().await.code(), 0xf3);
    assert_eq!(second.client.receive().await.code(), 0xf3);
    second.client.expect_empty_skill_list().await;
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    let movement = [0, 12, 0, 0, 20, 0, 0, 0, 0, 1, 0];
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    for player in [&mut first, &mut second] {
        loop {
            let packet = player.client.receive().await;
            if packet.code() == 0x3d {
                assert_eq!(packet.as_bytes()[3], 2);
                break;
            }
        }
    }
    let owner: String = sqlx::query_scalar("SELECT characters.name FROM items JOIN characters ON characters.id = items.character_id WHERE items.id::text = $1").bind(original).fetch_one(&pool).await.unwrap();
    assert_eq!(owner, "Knight");
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items WHERE definition = 'box_of_luck'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 64);
}

async fn accept_trade_invitation(first: &mut crate::world::Player, second: &mut crate::world::Player) {
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
}

async fn offer_the_kris(first: &mut crate::world::Player, second: &mut crate::world::Player) {
    let movement = [0, 12, 0, 0, 20, 0, 0, 0, 0, 1, 0];
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
}

async fn wait_for_settlement(pool: &PgPool, pid: i32) {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: i64 =
                sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))")
                    .bind(pid)
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if waiting > 0 {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("settlement waits for item mutation");
}

async fn accept_the_kris(first: &mut crate::world::Player, second: &mut crate::world::Player) {
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
}

/// Both confirm an offer of the kris while storage changes under them.
async fn confirm_over_a_stored_change(
    pool: &PgPool,
    first: &mut crate::world::Player,
    second: &mut crate::world::Player,
    change: &'static str,
) {
    accept_trade_invitation(first, second).await;
    offer_the_kris(first, second).await;
    let mut held = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query(change).execute(&mut *held).await.unwrap();
    accept_the_kris(first, second).await;
    wait_for_settlement(pool, pid).await;
    held.commit().await.unwrap();
}

#[sqlx::test]
async fn durable_item_rejection_restores_both_inventories_before_result(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let original: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let running = start(&pool, "trade-durable-rejection", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.select("Knight").await;
    assert_eq!(first.client.receive().await.code(), 0xf3);
    assert_eq!(first.client.receive().await.code(), 0xf3);
    first.client.expect_empty_skill_list().await;
    second.enter("Watcher", [178, 117]).await;
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    confirm_over_a_stored_change(&pool, &mut first, &mut second, "UPDATE items SET durability = 19").await;
    for (player, inventory) in [
        (&mut first, vec![0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, 19, 0, 0, 0, 0]),
        (&mut second, vec![0xc4, 0, 6, 0xf3, 0x10, 0]),
    ] {
        assert_eq!(player.client.receive().await.as_bytes(), inventory);
        assert_eq!(
            player.client.receive().await.as_bytes(),
            [0xc3, 9, 0x22, 0xfe, 0, 0, 0, 0, 0]
        );
        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    }
    let (owner, durability): (String, i32) = sqlx::query_as("SELECT characters.name, items.durability FROM items JOIN characters ON characters.id = items.character_id WHERE items.id::text = $1").bind(original).fetch_one(&pool).await.unwrap();
    assert_eq!((owner.as_str(), durability), ("Knight", 19));
    let outcome: String = sqlx::query_scalar("SELECT outcome FROM applied_operations WHERE kind = 'inventory'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(outcome, "state_changed");
}

/// An excellent small shield, with 4% more life and mana, on both knights.
async fn seed_two_shielded_traders(pool: &PgPool) {
    crate::world::seed(pool, "Player", "Knight", OPEN_CELL).await;
    crate::world::seed(pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET level = 11, strength = 100, current_health = 135, current_mana = 26")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH shields AS (
             INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'equipment', 1, 'small_shield', 0, 22 FROM characters
             RETURNING id
         )
         INSERT INTO item_options (item_id, definition, rank) SELECT id, option, 1 FROM shields CROSS JOIN (VALUES ('excellent_maximum_mana'), ('excellent_maximum_life')) AS flags(option)",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
}

/// Selects the character and returns its current and maximum life, mana and AG, and its inventory.
async fn values_and_inventory(player: &mut crate::world::Player, name: &str) -> ([u16; 6], Vec<u8>) {
    player.select(name).await;
    let entry = player.client.receive().await;
    assert_eq!(entry.as_bytes()[..4], [0xc3, 52, 0xf3, 3]);
    let words = std::array::from_fn(|i| {
        let at = 26 + i * 2;
        u16::from_le_bytes([entry.as_bytes()[at], entry.as_bytes()[at + 1]])
    });
    let inventory = player.client.receive().await.as_bytes().to_vec();
    player.client.expect_empty_skill_list().await;
    (words, inventory)
}

/// Reads the refit of the own shield and the sight of the other's, in either order.
async fn expect_broken_shields(player: &mut crate::world::Player, other_key: [u8; 2], other_shield: &[u8]) {
    let mut own = Vec::new();
    let mut seen = Vec::new();
    for _ in 0..5 {
        let packet = player.client.receive().await;
        let bytes = packet.as_bytes().to_vec();
        if packet.code() == 0x25 {
            seen.push(bytes);
        } else {
            own.push(bytes);
        }
    }
    assert_eq!(
        own,
        [
            vec![0xc1, 7, 0x26, 0xff, 0, 130, 0],
            vec![0xc1, 7, 0x26, 0xfe, 0, 130, 0],
            vec![0xc1, 8, 0x27, 0xfe, 0, 25, 0, 36],
            vec![0xc1, 8, 0x27, 0xff, 0, 25, 0, 18],
        ]
    );
    let mut shown = vec![0xc1, 12, 0x25, other_key[0], other_key[1]];
    shown.extend_from_slice(other_shield);
    // The piece worn in slot 1, now without durability.
    shown[6] = 0x10;
    shown[7] = 0;
    assert_eq!(seen, [shown]);
}

/// A generation where no resource pulse ever falls due, so saved values do not move with time.
fn generation_without_resource_recovery(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let profile = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    let mut rules = profile.parse::<toml::Table>().unwrap();
    rules["recovery"]["resources"]["every_pulses"] = i64::from(u32::MAX).into();
    generation.write("profiles/repack-1.02i.toml", &toml::to_string(&rules).unwrap());
    generation
}

#[sqlx::test]
async fn a_rejected_trade_that_reloads_broken_shields_lowers_both_players_values(pool: PgPool) {
    use crate::login::start;
    use crate::world::Player;

    seed_two_shielded_traders(&pool).await;
    let generation = generation_without_resource_recovery("trade-rejection-refit");
    let running = start(&pool, "trade-rejection-refit", "", |config| generation.apply(config)).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    let (words, mut first_inventory) = values_and_inventory(&mut first, "Knight").await;
    assert_eq!(words, [135, 135, 26, 26, 18, 36]);
    let (words, mut second_inventory) = values_and_inventory(&mut second, "Watcher").await;
    assert_eq!(words, [135, 135, 26, 26, 18, 36]);
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    // Both inventories list the shield first: slot at byte 6, item from byte 7, its durability at 9.
    let first_shield = first_inventory[7..14].to_vec();
    let second_shield = second_inventory[7..14].to_vec();

    let change = "UPDATE items SET durability = CASE definition WHEN 'kris' THEN 19 ELSE 0 END";
    confirm_over_a_stored_change(&pool, &mut first, &mut second, change).await;

    first_inventory[9] = 0;
    // The kris follows the shield: its durability is the third byte after slot 12.
    first_inventory[17] = 19;
    second_inventory[9] = 0;
    let (first_key, second_key) = (first.key, second.key);
    for (player, other_key, other_shield, inventory) in [
        (&mut first, second_key, &second_shield, &first_inventory),
        (&mut second, first_key, &first_shield, &second_inventory),
    ] {
        expect_broken_shields(player, other_key, other_shield).await;
        assert_eq!(player.client.receive().await.as_bytes(), inventory);
        assert_eq!(
            player.client.receive().await.as_bytes(),
            [0xc3, 9, 0x22, 0xfe, 0, 0, 0, 0, 0]
        );
        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
        player
            .client
            .expect_silence(std::time::Duration::from_millis(150))
            .await;
    }

    drop(first);
    drop(second);
    for (account, name, inventory) in [
        ("Player", "Knight", first_inventory),
        ("Second", "Watcher", second_inventory),
    ] {
        let mut returned = Player::login(&running, account, false).await;
        let (words, reloaded) = values_and_inventory(&mut returned, name).await;
        assert_eq!(words, [130, 130, 25, 25, 18, 36]);
        assert_eq!(reloaded, inventory);
    }
}

async fn next_code(client: &mut crate::support::Client, code: u8) -> Packet {
    loop {
        let packet = client.receive().await;
        if packet.code() == code {
            return packet;
        }
    }
}

#[sqlx::test]
async fn a_leaving_player_can_withdraw_a_trade_confirmation(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};

    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "trade-withdraw-leaving", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.enter("Knight", OPEN_CELL).await;
    second.enter("Watcher", [178, 117]).await;
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    first.client.send(Packet::short(0x3a, &[0, 10, 0, 0, 0]).unwrap()).await;
    assert_eq!(first.client.receive().await.code(), 0x22);
    assert_eq!(first.client.receive().await.code(), 0x3a);
    assert_eq!(second.client.receive().await.code(), 0x3b);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    first.client.send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap()).await;
    assert_eq!(first.client.receive().await.code(), 0x0d);

    first.client.send(Packet::encrypted_short(0x3c, &[0]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 0]);
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(next_code(&mut first.client, 0x3c).await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    // The countdown still prevents a new approval. The next reply must be the cancellation.
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    first.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    let operations: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'inventory'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(operations, 0);
    let balances: Vec<i64> = sqlx::query_scalar("SELECT zen FROM characters ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(balances, [100, 0]);
}

#[sqlx::test]
async fn open_vault_and_accepted_trade_are_exclusive(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    use std::time::Duration;

    seed(&pool, "Player", "Knight", [147, 145]).await;
    seed(&pool, "Second", "Watcher", [148, 145]).await;
    let running = start(&pool, "trade-vault-exclusivity", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.enter("Knight", [147, 145]).await;
    second.enter("Watcher", [148, 145]).await;
    first
        .client
        .send(Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap())
        .await;
    assert_eq!(
        next_code(&mut first.client, 0x30).await.as_bytes(),
        [0xc3, 8, 0x30, 2, 0, 0, 0, 0]
    );
    assert_eq!(first.client.receive().await.code(), 0x31);
    assert_eq!(first.client.receive().await.code(), 0x81);
    assert_eq!(first.client.receive().await.code(), 0x83);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), next_code(&mut second.client, 0x36))
            .await
            .is_err()
    );
    first.client.send(Packet::short(0x82, &[]).unwrap()).await;
    assert_eq!(next_code(&mut first.client, 0x82).await.as_bytes(), [0xc1, 3, 0x82]);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    next_code(&mut second.client, 0x36).await;
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(next_code(&mut first.client, 0x37).await.as_bytes()[3], 1);
    assert_eq!(next_code(&mut second.client, 0x37).await.as_bytes()[3], 1);
    first
        .client
        .send(Packet::short(0x00, b"Knight\0\0\0\0/vault 1\0").unwrap())
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), next_code(&mut first.client, 0x0d))
            .await
            .is_err()
    );
    let selected: i16 = sqlx::query_scalar("SELECT accounts.selected_vault_position FROM accounts JOIN characters ON characters.account_id = accounts.id WHERE characters.name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(selected, 0);
    first
        .client
        .send(Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap())
        .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), next_code(&mut first.client, 0x30))
            .await
            .is_err()
    );
    first.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(next_code(&mut first.client, 0x3d).await.as_bytes()[3], 0);
    assert_eq!(next_code(&mut second.client, 0x3d).await.as_bytes()[3], 0);
    first
        .client
        .send(Packet::short(0x00, b"Knight\0\0\0\0/vault 1\0").unwrap())
        .await;
    next_code(&mut first.client, 0x0d).await;
    let selected: i16 = sqlx::query_scalar("SELECT accounts.selected_vault_position FROM accounts JOIN characters ON characters.account_id = accounts.id WHERE characters.name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(selected, 1);
    first
        .client
        .send(Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap())
        .await;
    assert_eq!(
        next_code(&mut first.client, 0x30).await.as_bytes(),
        [0xc3, 8, 0x30, 2, 0, 0, 0, 0]
    );
}

#[sqlx::test]
async fn busy_trade_replies_identify_the_target_and_which_side_is_busy(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    seed(&pool, "Third", "Visitor", [179, 116]).await;
    let running = start(&pool, "trade-busy-results", "", |config| config).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    let mut third = Player::login(&running, "Third", false).await;
    first.enter("Knight", OPEN_CELL).await;
    second.enter("Watcher", [178, 117]).await;
    third.enter("Visitor", [179, 116]).await;
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    next_code(&mut second.client, 0x36).await;
    third
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    let busy_target = next_code(&mut third.client, 0x37).await;
    assert_eq!(
        busy_target.as_bytes(),
        [
            0xc1, 20, 0x37, 2, b'W', b'a', b't', b'c', b'h', b'e', b'r', 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]
    );
    first
        .client
        .send(Packet::encrypted_short(0x36, &third.key).unwrap())
        .await;
    let busy_self = next_code(&mut first.client, 0x37).await;
    assert_eq!(
        busy_self.as_bytes(),
        [
            0xc1, 20, 0x37, 3, b'V', b'i', b's', b'i', b't', b'o', b'r', 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]
    );
    second.client.send(Packet::short(0x37, &[0]).unwrap()).await;
    assert_eq!(next_code(&mut first.client, 0x37).await.as_bytes()[3], 0);
}

#[sqlx::test]
async fn invitation_stops_a_walker_at_the_same_cell_seen_by_the_neighbor(pool: PgPool) {
    use crate::characters::Generation;
    use crate::login::start;
    use crate::world::{Player, seed};
    use std::time::Duration;

    let generation = Generation::copy("trade-stops-walk");
    let maps = include_str!("../../../../generations/season-1/content/maps.toml");
    generation.write(
        "content/maps.toml",
        &maps.replace("step_milliseconds = 333", "step_milliseconds = 5000"),
    );
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let running = start(&pool, "trade-stops-walk", "", |config| generation.apply(config)).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.enter("Knight", OPEN_CELL).await;
    second.enter("Watcher", [178, 117]).await;
    next_code(&mut first.client, 0x12).await;
    next_code(&mut second.client, 0x12).await;
    first
        .client
        .send(Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x72, 0x33]).unwrap())
        .await;
    let own_path = next_code(&mut first.client, 0xd3).await;
    let peer_path = next_code(&mut second.client, 0xd3).await;
    assert_eq!(&own_path.as_bytes()[5..7], &[180, 116]);
    assert_eq!(&peer_path.as_bytes()[5..7], &[180, 116]);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    let own_stop = tokio::time::timeout(Duration::from_secs(2), next_code(&mut first.client, 0xd3))
        .await
        .expect("the moving player receives the stopped position");
    let peer_stop = next_code(&mut second.client, 0xd3).await;
    assert_eq!(&own_stop.as_bytes()[5..7], &OPEN_CELL);
    assert_eq!(&peer_stop.as_bytes()[5..7], &OPEN_CELL);
    assert_eq!(&own_stop.as_bytes()[3..7], &peer_stop.as_bytes()[3..7]);
    assert_eq!(next_code(&mut second.client, 0x36).await.code(), 0x36);
}

async fn invitation_reaches_a_returning_player(pool: PgPool, obfuscated: bool) {
    use crate::world::Player;

    let (running, mut first, second) = neighbors_with_mode(&pool, "trade-reentry", OPEN_CELL, obfuscated).await;
    let shown_key = second.key;
    drop(second);
    let mut returned = Player::login(&running, "Second", obfuscated).await;
    assert_ne!(returned.key, shown_key);
    returned.enter("Watcher", [178, 117]).await;
    assert_eq!(returned.client.receive().await.code(), 0x12);
    first.client.expect_silence(std::time::Duration::from_millis(200)).await;
    invite_by_shown_key(&mut first, &mut returned, shown_key).await;
    accept_and_cancel_after_reentry(&mut first, &mut returned).await;
}

async fn invite_by_shown_key(
    first: &mut crate::world::Player,
    returned: &mut crate::world::Player,
    shown_key: [u8; 2],
) {
    first
        .client
        .send(Packet::encrypted_short(0x36, &shown_key).unwrap())
        .await;
    let invitation = returned.client.receive().await;
    assert_eq!(invitation.code(), 0x36);
    assert_eq!(&invitation.as_bytes()[3..9], b"Knight");
}

async fn accept_and_cancel_after_reentry(first: &mut crate::world::Player, returned: &mut crate::world::Player) {
    returned.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(returned.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    cancel_after_reentry(first, returned).await;
}

async fn cancel_after_reentry(first: &mut crate::world::Player, returned: &mut crate::world::Player) {
    returned.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    assert_eq!(returned.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
}

#[sqlx::test]
async fn trade_invitation_reaches_a_returning_player_by_the_shown_key(pool: PgPool) {
    invitation_reaches_a_returning_player(pool, false).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn trade_invitation_reaches_a_returning_player_by_the_shown_key_with_obfuscation(pool: PgPool) {
    invitation_reaches_a_returning_player(pool, true).await;
}

async fn seed_ring_trade(pool: &PgPool) {
    use crate::world::seed;
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'
         UNION ALL
         SELECT id, 'equipment', 10, 'wizard_ring', 0, 30 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
}

async fn accept_ring_trade(first: &mut crate::world::Player, second: &mut crate::world::Player) {
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    next_code(&mut second.client, 0x36).await;
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    next_code(&mut first.client, 0x37).await;
    next_code(&mut second.client, 0x37).await;
}

/// The knight carries a kris and wears a ring that loses a unit every second, in an accepted trade.
async fn trading_with_a_wearing_ring(
    pool: &PgPool,
    label: &str,
) -> (crate::program::Running, crate::world::Player, crate::world::Player) {
    use crate::login::start;
    use crate::world::Player;

    seed_ring_trade(pool).await;
    let generation = crate::potions::wearing_ring(label);
    let running = start(pool, label, "", |config| generation.apply(config)).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    first.select("Knight").await;
    second.enter("Watcher", [178, 117]).await;
    next_code(&mut first.client, 0x12).await;
    accept_ring_trade(&mut first, &mut second).await;
    (running, first, second)
}

#[sqlx::test]
async fn time_wear_goes_on_while_the_trade_window_is_open(pool: PgPool) {
    let (_running, mut first, _second) = trading_with_a_wearing_ring(&pool, "trade-wear-open").await;

    let seen = next_code(&mut first.client, 0x2a).await.as_bytes()[4];
    let later = next_code(&mut first.client, 0x2a).await.as_bytes()[4];

    assert_eq!(later, seen - 1);
}

#[sqlx::test]
async fn cancelling_a_trade_restores_the_inventory_as_worn_by_then(pool: PgPool) {
    let (_running, mut first, mut second) = trading_with_a_wearing_ring(&pool, "trade-wear-cancel").await;
    let movement = [0, 12, 0, 0, 20, 0, 0, 0, 0, 1, 0];
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    next_code(&mut second.client, 0x39).await;
    next_code(&mut first.client, 0x24).await;
    // Two steps, so that the ring is below what it was when the kris was offered.
    next_code(&mut first.client, 0x2a).await;
    let mut worn = next_code(&mut first.client, 0x2a).await.as_bytes()[4];
    first.client.send(Packet::encrypted_short(0x3d, &[]).unwrap()).await;

    let restored = loop {
        let packet = first.client.receive().await;
        match packet.code() {
            0x2a => worn = packet.as_bytes()[4],
            0xf3 => break packet,
            _ => {}
        }
    };

    // Entries of one slot and seven item bytes follow the count; durability is the third byte.
    let ring = restored.as_bytes()[6..].chunks_exact(8).find(|entry| entry[0] == 10);
    assert_eq!(ring.expect("the ring is listed")[3], worn);
}

#[sqlx::test]
async fn hiding_cancels_an_open_trade(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET staff_role = 'game_master' WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE characters SET zen = 100")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
        SELECT id, 'inventory', 0, 'kris', 0, CASE name WHEN 'Knight' THEN 20 ELSE 19 END FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();
    let running = start(&pool, "hide-cancels-trade", "", crate::support::delay_resources).await;
    let mut first = Player::login(&running, "Player", false).await;
    let mut second = Player::login(&running, "Second", false).await;
    for (player, name, durability) in [(&mut first, "Knight", 20), (&mut second, "Watcher", 19)] {
        player.select(name).await;
        assert_eq!(&player.client.receive().await.as_bytes()[..4], &[0xc3, 0x34, 0xf3, 3]);
        assert_eq!(
            player.client.receive().await.as_bytes(),
            [0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, durability, 0, 0, 0, 0]
        );
        player.client.expect_empty_skill_list().await;
    }
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
    first
        .client
        .send(Packet::encrypted_short(0x36, &second.key).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x36);
    second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(second.client.receive().await.as_bytes()[2..4], [0x37, 1]);

    offer_item(&mut first, &mut second, 20).await;
    offer_item(&mut second, &mut first, 19).await;

    first.client.send(Packet::short(0x3a, &[0, 10, 0, 0, 0]).unwrap()).await;
    assert_eq!(first.client.receive().await.code(), 0x22);
    assert_eq!(first.client.receive().await.code(), 0x3a);
    assert_eq!(second.client.receive().await.code(), 0x3b);
    second
        .client
        .send(Packet::short(0x3a, &[0, 15, 0, 0, 0]).unwrap())
        .await;
    assert_eq!(second.client.receive().await.code(), 0x22);
    assert_eq!(second.client.receive().await.code(), 0x3a);
    assert_eq!(first.client.receive().await.code(), 0x3b);

    first
        .client
        .send(Packet::short(0, b"Knight\0\0\0\0/hide\0").unwrap())
        .await;
    for (player, durability) in [(&mut first, 20), (&mut second, 19)] {
        assert_eq!(
            player.client.receive().await.as_bytes(),
            [0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, durability, 0, 0, 0, 0]
        );
        assert_eq!(
            player.client.receive().await.as_bytes(),
            [0xc3, 9, 0x22, 0xfe, 0, 0, 0, 100, 0]
        );
        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 4, 0x3d, 0]);
    }
    second
        .client
        .send(Packet::short(0x3a, &[0, 20, 0, 0, 0]).unwrap())
        .await;
    for player in [&mut first, &mut second] {
        player
            .client
            .expect_none_of(&[0x22, 0x39, 0x3a, 0x3b, 0x3d], std::time::Duration::from_millis(200))
            .await;
    }
    let balances: Vec<i64> = sqlx::query_scalar("SELECT zen FROM characters ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(balances, [100, 100]);
}

async fn offer_item(from: &mut crate::world::Player, to: &mut crate::world::Player, durability: u8) {
    let movement = [0, 12, 0, 0, durability, 0, 0, 0, 0, 1, 0];
    from.client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&from.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(to.client.receive().await.code(), 0x39);
}

#[sqlx::test]
async fn a_hide_asked_during_trade_submission_waits_for_the_trade_answer(pool: PgPool) {
    use crate::login::start;
    use crate::world::{Player, seed};
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET zen = 100, staff_role = 'game_master' WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "hide-during-trade", "", crate::support::delay_resources).await;
    let mut knight = Player::login(&running, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", [178, 117]).await;
    assert_eq!(knight.client.receive().await.code(), 0x12);
    assert_eq!(watcher.client.receive().await.code(), 0x12);
    accept_trade_invitation(&mut knight, &mut watcher).await;
    knight
        .client
        .send(Packet::short(0x3a, &[0, 10, 0, 0, 0]).unwrap())
        .await;
    assert_eq!(knight.client.receive().await.code(), 0x22);
    assert_eq!(knight.client.receive().await.code(), 0x3a);
    assert_eq!(watcher.client.receive().await.code(), 0x3b);
    knight.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(watcher.client.receive().await.code(), 0x3c);

    let mut held = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE name = 'Watcher' FOR UPDATE")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    accept_the_kris(&mut knight, &mut watcher).await;
    wait_for_settlement(&pool, pid).await;
    knight
        .client
        .send(Packet::short(0, b"Knight\0\0\0\0/hide\0").unwrap())
        .await;
    watcher
        .client
        .expect_none_of(&[0x14, 0x3d], std::time::Duration::from_millis(200))
        .await;
    held.rollback().await.unwrap();

    assert_eq!(
        next_code(&mut watcher.client, 0x3d).await.as_bytes(),
        [0xc1, 4, 0x3d, 1]
    );
    let mut notice = next_code(&mut knight.client, 0x0d).await;
    let settling = b"Your trade is being settled. Try again in a moment.";
    if notice.as_bytes().windows(settling.len()).any(|part| part == settling) {
        knight
            .client
            .send(Packet::short(0, b"Knight\0\0\0\0/hide\0").unwrap())
            .await;
        notice = next_code(&mut knight.client, 0x0d).await;
    }
    assert!(notice.as_bytes().windows(15).any(|part| part == b"You are hidden."));
    assert_eq!(next_code(&mut watcher.client, 0x14).await.as_bytes()[3], 1);
    let balances: Vec<i64> = sqlx::query_scalar("SELECT zen FROM characters ORDER BY name")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(balances, [90, 10]);
}

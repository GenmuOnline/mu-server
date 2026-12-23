use protocol::Packet;
use sqlx::PgPool;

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
    second.select("Watcher").await;
    assert_eq!(second.client.receive().await.code(), 0xf3);
    assert_eq!(second.client.receive().await.code(), 0xf3);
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
    second.select("Watcher").await;
    assert_eq!(second.client.receive().await.code(), 0xf3);
    assert_eq!(second.client.receive().await.code(), 0xf3);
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
    let movement = [0, 12, 0, 0, 20, 0, 0, 0, 0, 1, 0];
    first
        .client
        .send(Packet::encrypted_short(0x24, &movement).unwrap())
        .await;
    assert_eq!(&first.client.receive().await.as_bytes()[3..5], &[1, 0]);
    assert_eq!(second.client.receive().await.code(), 0x39);
    first.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(second.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
    let mut held = pool.begin().await.unwrap();
    let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("UPDATE items SET durability = 19 WHERE id::text = $1")
        .bind(&original)
        .execute(&mut *held)
        .await
        .unwrap();
    second.client.send(Packet::encrypted_short(0x3c, &[1]).unwrap()).await;
    assert_eq!(first.client.receive().await.as_bytes(), [0xc1, 4, 0x3c, 1]);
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
    .expect("settlement waits for item mutation");
    held.commit().await.unwrap();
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

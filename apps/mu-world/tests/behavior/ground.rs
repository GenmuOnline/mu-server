use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::world::{OPEN_CELL, Player, seed};

#[sqlx::test]
async fn a_player_drops_and_picks_up_the_same_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let id: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let world = start(&pool, "ground-roundtrip", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    assert_eq!(player.client.receive().await.code(), 0xf3);
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    let first = player.client.receive().await;
    let second = player.client.receive().await;
    let (appearance, result) = if first.code() == 0x20 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 1, 12]);
    assert_eq!(appearance.code(), 0x20);
    let bytes = appearance.as_bytes();
    let key = u16::from_be_bytes([bytes[5] & 0x7f, bytes[6]]);
    let stored: (String, String) = sqlx::query_as("SELECT id::text, location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, (id.clone(), "ground".into()));
    player
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    let first = player.client.receive().await;
    let second = player.client.receive().await;
    let (disappearance, result) = if first.code() == 0x21 {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(disappearance.code(), 0x21);
    assert_eq!(&result.as_bytes()[..4], &[0xc3, 11, 0x22, 12]);
    let stored: (String, String, i16) = sqlx::query_as("SELECT id::text, location, slot FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, (id, "inventory".into(), 0));
}

#[sqlx::test]
async fn disconnect_during_a_drop_keeps_the_confirmed_item_on_the_ground(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text")
        .fetch_one(&pool).await.unwrap();
    let world = start(&pool, "ground-disconnect", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    let mut watcher = Player::login(&world, "Watcher", false).await;
    watcher.enter("Observer", [178, 117]).await;
    assert_eq!(player.client.receive().await.code(), 0x12);
    assert_eq!(watcher.client.receive().await.code(), 0x12);
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE items IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE database = (SELECT oid FROM pg_database WHERE datname = current_database()) AND relation = 'items'::regclass AND NOT granted)").fetch_one(&pool).await.unwrap();
            if blocked { break; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("drop waits for the item lock");
    drop(player);
    lock.commit().await.unwrap();
    assert_eq!(watcher.client.receive().await.code(), 0x20);
    let stored: (String, String) = sqlx::query_as("SELECT id::text, location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, (id, "ground".into()));
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    let first = returned.client.receive().await;
    let second = returned.client.receive().await;
    assert!([first.code(), second.code()].contains(&0x20));
}

#[sqlx::test]
async fn two_players_cannot_pick_up_the_same_ground_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let world = start(&pool, "ground-contested", "", |config| config).await;
    let mut first = Player::login(&world, "Player", false).await;
    first.select("Knight").await;
    first.client.receive().await;
    first.client.receive().await;
    let mut second = Player::login(&world, "Watcher", false).await;
    second.enter("Observer", [178, 117]).await;
    first.client.receive().await;
    second.client.receive().await;
    first
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    let a = first.client.receive().await;
    let b = first.client.receive().await;
    let appearance = if a.code() == 0x20 { a } else { b };
    assert_eq!(second.client.receive().await.code(), 0x20);
    let key = u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]]);
    let packet = Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap();
    tokio::join!(first.client.send(packet.clone()), second.client.send(packet));
    let first_result = pickup_result(&mut first.client).await;
    let second_result = pickup_result(&mut second.client).await;
    assert_eq!(
        usize::from(first_result != 0xff) + usize::from(second_result != 0xff),
        1
    );
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT id::text, location FROM items")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows, [(id, "inventory".into())]);
    let moves: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE kind = 'moved'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(moves, 2);
}

async fn pickup_result(client: &mut crate::support::Client) -> u8 {
    loop {
        let packet = client.receive().await;
        if packet.code() == 0x22 {
            return packet.as_bytes()[3];
        }
        assert_eq!(packet.code(), 0x21);
    }
}

#[sqlx::test]
async fn opening_boxes_by_dropping_is_refused_without_consuming_them(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT characters.id, 'inventory', boxes.slot, boxes.definition, 0, 1 FROM characters CROSS JOIN (VALUES (0, 'box_of_luck'), (1, 'box_of_kundun_1')) AS boxes(slot, definition) WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let before: Vec<(String, i16)> = sqlx::query_as("SELECT id::text, slot FROM items ORDER BY slot")
        .fetch_all(&pool)
        .await
        .unwrap();
    let world = start(&pool, "ground-boxes", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    for slot in [12, 13] {
        player
            .client
            .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], slot]).unwrap())
            .await;
        assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 5, 0x23, 0, slot]);
    }
    let after: Vec<(String, i16)> = sqlx::query_as("SELECT id::text, slot FROM items ORDER BY slot")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(before, after);
}

#[sqlx::test]
async fn a_full_backpack_cannot_pick_up_an_item(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' UNION ALL SELECT id, 'inventory', cell, 'box_of_luck', 0, 1 FROM characters CROSS JOIN generate_series(0,63) AS cells(cell) WHERE name = 'Observer'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-full", "", |config| config).await;
    let mut owner = Player::login(&world, "Player", false).await;
    owner.select("Knight").await;
    owner.client.receive().await;
    owner.client.receive().await;
    let mut full = Player::login(&world, "Watcher", false).await;
    full.select("Observer").await;
    full.client.receive().await;
    full.client.receive().await;
    owner.client.receive().await;
    full.client.receive().await;
    owner
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    let a = owner.client.receive().await;
    let b = owner.client.receive().await;
    let appearance = if a.code() == 0x20 { a } else { b };
    assert_eq!(full.client.receive().await.code(), 0x20);
    let key = u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]]);
    full.client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    assert_eq!(pickup_result(&mut full.client).await, 0xff);
    let location: String = sqlx::query_scalar("SELECT location FROM items WHERE definition='kris'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "ground");
}

#[sqlx::test]
async fn another_player_can_immediately_pick_up_a_players_drop(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-no-owner-delay", "", |config| config).await;
    let mut owner = Player::login(&world, "Player", false).await;
    owner.select("Knight").await;
    owner.client.receive().await;
    owner.client.receive().await;
    let mut other = Player::login(&world, "Watcher", false).await;
    other.enter("Observer", [178, 117]).await;
    owner.client.receive().await;
    other.client.receive().await;
    owner
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    owner.client.receive().await;
    owner.client.receive().await;
    let appearance = other.client.receive().await;
    let key = u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]]);
    other
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    assert_eq!(pickup_result(&mut other.client).await, 12);
    let name: String = sqlx::query_scalar("SELECT characters.name FROM items JOIN characters ON characters.id=items.character_id WHERE items.definition='kris'").fetch_one(&pool).await.unwrap();
    assert_eq!(name, "Observer");
}

#[sqlx::test]
async fn an_unavailable_database_refuses_a_drop_and_leaves_walking_usable(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-outage", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    let mut outage = crate::support::cut_database_connections(&pool).await;
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 5, 0x23, 0, 12]);
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
    outage.reopen().await;
    let location: String = sqlx::query_scalar("SELECT location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "inventory");
}

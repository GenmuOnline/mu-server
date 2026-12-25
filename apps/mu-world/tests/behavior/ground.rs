use protocol::Packet;
use sqlx::PgPool;

use crate::login::start;
use crate::world::{OPEN_CELL, Player, seed};

#[sqlx::test]
async fn a_player_drops_and_picks_up_the_same_item(pool: PgPool) {
    ground_roundtrip(pool, false).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn an_obfuscated_player_drops_and_picks_up_the_same_item(pool: PgPool) {
    ground_roundtrip(pool, true).await;
}

async fn ground_roundtrip(pool: PgPool, obfuscated: bool) {
    let id = seed_roundtrip(&pool).await;
    let (_world, mut player) = roundtrip_player(&pool, obfuscated).await;
    let key = drop_from_slot(&mut player, 12).await;
    assert_ground_item(&pool, &id).await;
    player
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    assert_pickup_roundtrip(&pool, &mut player, id).await;
}

async fn roundtrip_player(pool: &PgPool, obfuscated: bool) -> (crate::program::Running, Player) {
    let world = start(pool, "ground-roundtrip", "", |config| {
        if obfuscated {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await;
    let mut player = Player::login(&world, "Player", obfuscated).await;
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    assert_eq!(player.client.receive().await.code(), 0xf3);
    player.client.expect_empty_skill_list().await;
    (world, player)
}

async fn seed_roundtrip(pool: &PgPool) -> String {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name='Knight' RETURNING id::text")
        .fetch_one(pool).await.unwrap()
}

async fn assert_ground_item(pool: &PgPool, id: &str) {
    let stored: (String, String) = sqlx::query_as("SELECT id::text, location FROM items")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(stored, (id.into(), "ground".into()));
}

async fn assert_pickup_roundtrip(pool: &PgPool, player: &mut Player, id: String) {
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let (disappearance, result) = if a.code() == 0x21 { (a, b) } else { (b, a) };
    assert_eq!(disappearance.code(), 0x21);
    assert_eq!(&result.as_bytes()[..4], &[0xc3, 11, 0x22, 12]);
    let stored: (String, String, i16) = sqlx::query_as("SELECT id::text, location, slot FROM items")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(stored, (id, "inventory".into(), 0));
}

#[sqlx::test]
async fn picked_up_items_survive_restart_while_confirmed_ground_is_cleaned(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let picked: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 2, 20 FROM characters WHERE name='Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let ground: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 1, 'kris', 0, 20 FROM characters WHERE name='Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO item_options (item_id, definition, rank) VALUES ($1::uuid, 'luck', 1)")
        .bind(&picked)
        .execute(&pool)
        .await
        .unwrap();
    let mut old_world = start(&pool, "ground-restart-before", "", |config| config).await;
    let mut player = Player::login(&old_world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let key = drop_from_slot(&mut player, 12).await;
    player
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let result = if a.code() == 0x22 { a } else { b };
    assert_eq!(result.as_bytes()[3], 12);
    drop_from_slot(&mut player, 13).await;
    crate::program::type_into(&mut old_world, "quit\n");
    assert!(crate::program::wait_for_exit(&mut old_world).success());
    let new_world = start(&pool, "ground-restart-after", "", |config| config).await;
    let mut returned = Player::login(&new_world, "Player", false).await;
    returned.select("Knight").await;
    returned.client.receive().await;
    let inventory = returned.client.receive().await;
    returned.client.expect_empty_skill_list().await;
    assert_eq!(&inventory.as_bytes()[5..7], &[1, 12]);
    let stored: (String, String, i16, i16, i32, String, i16) = sqlx::query_as("SELECT items.id::text, items.location, items.slot, items.level, items.durability, item_options.definition, item_options.rank FROM items JOIN item_options ON item_options.item_id=items.id").fetch_one(&pool).await.unwrap();
    assert_eq!(stored, (picked, "inventory".into(), 0, 2, 20, "luck".into(), 1));
    let remaining: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id=$1::uuid)")
        .bind(&ground)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!remaining);
    let cleaned: i64 =
        sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE item_id=$1::uuid AND kind='destroyed'")
            .bind(&ground)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(cleaned, 1);
}

async fn drop_from_slot(player: &mut Player, slot: u8) -> u16 {
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], slot]).unwrap())
        .await;
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let (appearance, result) = if a.code() == 0x20 { (a, b) } else { (b, a) };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 1, slot]);
    u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]])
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
    player.client.expect_empty_skill_list().await;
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
    first.client.expect_empty_skill_list().await;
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
    player.client.expect_empty_skill_list().await;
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
    owner.client.expect_empty_skill_list().await;
    let mut full = Player::login(&world, "Watcher", false).await;
    full.select("Observer").await;
    full.client.receive().await;
    full.client.receive().await;
    full.client.expect_empty_skill_list().await;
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
    owner.client.expect_empty_skill_list().await;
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
async fn dropping_equipment_updates_nearby_appearance_after_commit(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-equipment", "", |config| config).await;
    let mut owner = Player::login(&world, "Player", false).await;
    owner.select("Knight").await;
    owner.client.receive().await;
    owner.client.receive().await;
    owner.client.expect_empty_skill_list().await;
    let mut other = Player::login(&world, "Watcher", false).await;
    other.enter("Observer", [178, 117]).await;
    owner.client.receive().await;
    other.client.receive().await;
    owner
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 0]).unwrap())
        .await;
    let a = owner.client.receive().await;
    let b = owner.client.receive().await;
    let result = if a.code() == 0x23 { a } else { b };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 1, 0]);
    let a = other.client.receive().await;
    let b = other.client.receive().await;
    let equipment = if a.code() == 0x25 { a } else { b };
    assert_eq!(&equipment.as_bytes()[5..], &[255, 0, 0, 255, 0, 255, 0]);
    let location: String = sqlx::query_scalar("SELECT location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "ground");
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
    player.client.expect_empty_skill_list().await;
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

#[sqlx::test]
async fn a_timed_out_ground_write_releases_movement_while_the_item_is_unresolved(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-timeout-walk", "", crate::support::delay_resources).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE items IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 5, 0x23, 0, 12]);
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
    lock.commit().await.unwrap();
    let location: String = sqlx::query_scalar("SELECT location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "inventory");
}

#[sqlx::test]
async fn a_lost_socket_after_commit_restores_the_confirmed_ground_view(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(&pool).await.unwrap();
    let world = start(&pool, "ground-after-commit", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let mut watcher = Player::login(&world, "Watcher", false).await;
    watcher.enter("Observer", [178, 117]).await;
    player.client.receive().await;
    watcher.client.receive().await;
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    assert_eq!(watcher.client.receive().await.code(), 0x20);
    drop(player);
    let mut returned = Player::login(&world, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    let a = returned.client.receive().await;
    let b = returned.client.receive().await;
    assert!([a.code(), b.code()].contains(&0x20));
    let stored: (String, String) = sqlx::query_as("SELECT id::text, location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, (id, "ground".into()));
}

#[sqlx::test]
async fn a_committed_drop_waits_for_its_receipt_without_sending_failure(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET level=50, zen=5000 WHERE name='Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let script = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../generations/season-1/scripts/move.luau"
    );
    let settings = format!(
        "[commands.move]\nmodule='{script}'\nmemory_bytes=1048576\nexecution_milliseconds=1000\n[commands.move.travel]\nenabled=true\n[commands.move.travel.arrivals]\nnoria={{x=175,y=112}}\n"
    );
    let world = start(
        &pool,
        "ground-receipt-delay",
        &settings,
        crate::support::delay_resources,
    )
    .await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let second_lock = hold_drop_receipt(&pool, &mut player, 12).await;
    player.client.expect_silence(std::time::Duration::from_secs(6)).await;
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    player
        .client
        .expect_silence(std::time::Duration::from_millis(300))
        .await;
    player
        .client
        .send(Packet::encrypted_short(0x22, &[0, 0]).unwrap())
        .await;
    assert_eq!(&player.client.receive().await.as_bytes()[..4], &[0xc3, 11, 0x22, 0xff]);
    player
        .client
        .send(Packet::short(0x00, b"Knight\0\0\0\0/move noria\0").unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x0d);
    let saved: (i16, i64) = sqlx::query_as("SELECT map_number, zen FROM characters WHERE name='Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, (0, 5000));
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
    second_lock.commit().await.unwrap();
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let result = if a.code() == 0x23 { a } else { b };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 1, 12]);
    let moves: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE kind='moved'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(moves, 1);
    player
        .client
        .expect_silence(std::time::Duration::from_millis(300))
        .await;
}

#[sqlx::test]
async fn a_point_spent_while_an_equipped_drop_awaits_its_receipt_keeps_its_maximums(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET unspent_stat_points=1 WHERE name='Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(&pool, "ground-receipt-point", "", crate::support::delay_resources).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let second_lock = hold_drop_receipt(&pool, &mut player, 0).await;

    player.client.send(Packet::short(0xf3, &[6, 2]).unwrap()).await;
    let (mut max_life, mut max_ag) = (110, 25);
    loop {
        let packet = player.client.receive().await;
        note_maximums(packet.as_bytes(), &mut max_life, &mut max_ag);
        if packet.code() == 0xf3 {
            assert_eq!(packet.as_bytes(), [0xc1, 10, 0xf3, 6, 0x12, 0, 113, 0, 26, 0]);
            break;
        }
    }
    assert_eq!((max_life, max_ag), (113, 26));

    second_lock.commit().await.unwrap();
    // The world takes the new equipment before the drop is answered.
    loop {
        let packet = player.client.receive().await;
        note_maximums(packet.as_bytes(), &mut max_life, &mut max_ag);
        if packet.code() == 0x23 {
            assert_eq!(packet.as_bytes(), [0xc1, 5, 0x23, 1, 0]);
            break;
        }
    }
    assert_eq!((max_life, max_ag), (113, 26), "the drop must not undo the spent point");
}

/// Follows the maximum life and AG that the client was last told.
fn note_maximums(packet: &[u8], life: &mut u16, ag: &mut u16) {
    match *packet {
        [0xc1, _, 0x26, 0xfe, high, low, ..] => *life = u16::from_be_bytes([high, low]),
        [0xc1, _, 0x27, 0xfe, _, _, high, low] => *ag = u16::from_be_bytes([high, low]),
        _ => {}
    }
}

#[sqlx::test]
async fn a_dropped_item_disappears_when_its_lifetime_expires(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name='Knight' RETURNING id::text")
        .fetch_one(&pool).await.unwrap();
    let world = start_with_ground_lifetime(&pool, "ground-expiry", 1).await;
    let run_before: String = sqlx::query_scalar("SELECT run_id::text FROM worlds WHERE id=0")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let mut watcher = Player::login(&world, "Watcher", false).await;
    watcher.enter("Observer", [178, 117]).await;
    player.client.receive().await;
    watcher.client.receive().await;

    drop_from_slot(&mut player, 12).await;
    let appearance = watcher.client.receive().await;
    assert_eq!(appearance.code(), 0x20);
    wait_for_item_removal(&pool, &id).await;
    assert_eq!(watcher.client.receive().await.code(), 0x21);

    let (item_count, cleanup_count, destroyed_count): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM items WHERE id=$1::uuid),
                (SELECT count(*) FROM applied_operations WHERE kind='ground_cleanup'),
                (SELECT count(*) FROM item_history_entries WHERE item_id=$1::uuid AND kind='destroyed' AND operation_id IN (SELECT id FROM applied_operations WHERE kind='ground_cleanup'))",
    )
    .bind(&id).fetch_one(&pool).await.unwrap();
    assert_eq!((item_count, cleanup_count, destroyed_count), (0, 1, 1));
    let run_after: String = sqlx::query_scalar("SELECT run_id::text FROM worlds WHERE id=0")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(run_after, run_before);
}

#[sqlx::test]
async fn a_pickup_reserved_before_expiry_commits_after_the_deadline(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    seed(&pool, "Watcher", "Observer", [178, 117]).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name='Knight' RETURNING id::text")
        .fetch_one(&pool).await.unwrap();
    let world = start_with_ground_lifetime(&pool, "ground-pickup-expiry", 2).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let mut watcher = Player::login(&world, "Watcher", false).await;
    watcher.enter("Observer", [178, 117]).await;
    player.client.receive().await;
    watcher.client.receive().await;
    drop_from_slot(&mut player, 12).await;
    let appearance = watcher.client.receive().await;
    assert_eq!(appearance.code(), 0x20);
    let key = u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]]);

    let mut held = pool.begin().await.unwrap();
    let lock_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM items WHERE id=$1::uuid FOR UPDATE")
        .bind(&id)
        .execute(&mut *held)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    wait_for_pickup_waiter(&pool, lock_pid).await;
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let location: String = sqlx::query_scalar("SELECT location FROM items WHERE id=$1::uuid")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "ground");
    held.commit().await.unwrap();

    assert_eq!(pickup_result(&mut player.client).await, 12);
    let stored: (String, String) = sqlx::query_as("SELECT id::text, location FROM items WHERE id=$1::uuid")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, (id.clone(), "inventory".into()));
    let (moves, destroyed): (i64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE kind='moved'), count(*) FILTER (WHERE kind='destroyed') FROM item_history_entries WHERE item_id=$1::uuid",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((moves, destroyed), (2, 0));
}

#[sqlx::test]
async fn expiry_claimed_before_pickup_refuses_it_until_cleanup_commits(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name='Knight' RETURNING id::text")
        .fetch_one(&pool).await.unwrap();
    let world = start_with_ground_lifetime(&pool, "ground-expiry-first", 1).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let key = drop_from_slot(&mut player, 12).await;

    let mut held = pool.begin().await.unwrap();
    let lock_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *held)
        .await
        .unwrap();
    sqlx::query("SELECT id FROM items WHERE id=$1::uuid FOR UPDATE")
        .bind(&id)
        .execute(&mut *held)
        .await
        .unwrap();
    wait_for_cleanup_waiter(&pool, lock_pid).await;
    player
        .client
        .send(Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    assert_eq!(pickup_result(&mut player.client).await, 0xff);
    let location: String = sqlx::query_scalar("SELECT location FROM items WHERE id=$1::uuid")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "ground");

    held.commit().await.unwrap();
    wait_for_item_removal(&pool, &id).await;
    let (cleanup_count, destroyed_count): (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM applied_operations WHERE kind='ground_cleanup'),
                (SELECT count(*) FROM item_history_entries WHERE item_id=$1::uuid AND kind='destroyed' AND operation_id IN (SELECT id FROM applied_operations WHERE kind='ground_cleanup'))",
    )
    .bind(&id).fetch_one(&pool).await.unwrap();
    assert_eq!((cleanup_count, destroyed_count), (1, 1));
}

async fn start_with_ground_lifetime(pool: &PgPool, name: &str, seconds: u64) -> crate::program::Running {
    start(pool, name, "", |config| {
        crate::support::delay_resources(config).replace(
            "max_players = 100",
            &format!("max_players = 100\nground_item_lifetime_seconds = {seconds}"),
        )
    })
    .await
}

async fn wait_for_item_removal(pool: &PgPool, id: &str) {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let present: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM items WHERE id=$1::uuid)")
                .bind(id)
                .fetch_one(pool)
                .await
                .unwrap();
            if !present {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the expired item is removed");
}

async fn wait_for_pickup_waiter(pool: &PgPool, lock_pid: i32) {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND $1 = ANY(pg_blocking_pids(pid)))")
                .bind(lock_pid).fetch_one(pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("pickup is waiting on its durable item row");
}

async fn wait_for_cleanup_waiter(pool: &PgPool, lock_pid: i32) {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND $1 = ANY(pg_blocking_pids(pid)))")
                .bind(lock_pid).fetch_one(pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("expiry is waiting on the durable item row");
}

/// Commits a drop from `slot` and returns the lock that keeps its receipt unread.
async fn hold_drop_receipt(pool: &PgPool, player: &mut Player, slot: u8) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut first_lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM items FOR UPDATE")
        .execute(&mut *first_lock)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], slot]).unwrap())
        .await;
    wait_for_item_waiters(pool, 1).await;
    let other_pool = pool.clone();
    // Queued behind the transfer, so that it commits and its receipt cannot be read.
    let second_lock = tokio::spawn(async move {
        let mut transaction = other_pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM items FOR UPDATE /* receipt-delay */")
            .execute(&mut *transaction)
            .await
            .unwrap();
        transaction
    });
    wait_for_item_waiters(pool, 2).await;
    first_lock.commit().await.unwrap();
    let second_lock = tokio::time::timeout(crate::support::WAIT, second_lock)
        .await
        .unwrap()
        .unwrap();
    let location: String = sqlx::query_scalar("SELECT location FROM items")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(location, "ground");
    second_lock
}

async fn wait_for_item_waiters(pool: &PgPool, count: i64) {
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event_type='Lock' AND query LIKE 'SELECT id FROM items%FOR UPDATE%'").fetch_one(pool).await.unwrap();
            if waiting >= count { break; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("item requests become blocked");
}

#[sqlx::test]
async fn a_drop_waiting_on_a_lock_is_refused_when_the_economy_closes(pool: PgPool) {
    seed_roundtrip(&pool).await;
    let (mut world, mut player) = roundtrip_player(&pool, false).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM items FOR UPDATE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    wait_for_item_waiters(&pool, 1).await;
    crate::program::type_into(&mut world, "shutdown 30\n");
    assert_eq!(player.client.receive().await.code(), 0x0d);
    lock.commit().await.unwrap();
    let first = player.client.receive().await;
    let result = if first.code() == 0x20 {
        player.client.receive().await
    } else {
        first
    };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 0, 12]);
    let location: String = sqlx::query_scalar("SELECT location FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(location, "inventory");
}

#[sqlx::test]
async fn a_late_ground_result_does_not_close_a_new_character_selection(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("INSERT INTO characters (account_id, slot, name, class, strength, agility, vitality, energy, current_health, current_mana, map_number, position_x, position_y) SELECT account_id, 1, 'Second', class, strength, agility, vitality, energy, current_health, current_mana, map_number, position_x, position_y FROM characters WHERE name='Knight'").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let world = start(
        &pool,
        "ground-selection-change",
        "[presence]\nleave_seconds=1",
        crate::support::delay_resources,
    )
    .await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    let mut first_lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM items FOR UPDATE")
        .execute(&mut *first_lock)
        .await
        .unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    wait_for_item_waiters(&pool, 1).await;
    let other_pool = pool.clone();
    let second_lock = tokio::spawn(async move {
        let mut transaction = other_pool.begin().await.unwrap();
        sqlx::query("SELECT id FROM items FOR UPDATE /* selection-change */")
            .execute(&mut *transaction)
            .await
            .unwrap();
        transaction
    });
    wait_for_item_waiters(&pool, 2).await;
    first_lock.commit().await.unwrap();
    let second_lock = tokio::time::timeout(crate::support::WAIT, second_lock)
        .await
        .unwrap()
        .unwrap();
    player.client.expect_silence(std::time::Duration::from_secs(6)).await;
    player
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x0d);
    assert_eq!(player.client.receive().await.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
    player.enter("Second", OPEN_CELL).await;
    second_lock.commit().await.unwrap();
    assert_eq!(player.client.receive().await.code(), 0x20);
    player
        .client
        .expect_silence(std::time::Duration::from_millis(500))
        .await;
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
}

#[sqlx::test]
async fn a_changed_inventory_forces_a_fresh_view_after_a_rejected_drop(pool: PgPool) {
    let generation = crate::characters::Generation::copy("ground-stale-inventory");
    let maps = include_str!("../../../../generations/season-1/content/maps.toml");
    let mut rules = maps.parse::<toml::Table>().unwrap();
    rules["step_milliseconds"] = 0.into();
    generation.write("content/maps.toml", &toml::to_string(&rules).unwrap());
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    let mut world = start(&pool, "ground-stale-inventory", "", |config| generation.apply(config)).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    sqlx::query("UPDATE items SET slot=1").execute(&pool).await.unwrap();
    player
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
    player.client.expect_closed(crate::support::WAIT).await;
    let mut returned = Player::login(&world, "Player", false).await;
    returned.select("Knight").await;
    returned.client.receive().await;
    let inventory = returned.client.receive().await;
    returned.client.expect_empty_skill_list().await;
    assert_eq!(inventory.as_bytes()[6], 13);
    returned
        .client
        .send(Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 13]).unwrap())
        .await;
    let a = returned.client.receive().await;
    let b = returned.client.receive().await;
    let response = if a.code() == 0x23 { a } else { b };
    assert_eq!(response.as_bytes(), [0xc1, 5, 0x23, 1, 13]);
    returned.step_east(OPEN_CELL, false).await;
    returned.sees_move(returned.key, [179, 116], 0x70).await;
    crate::program::type_into(&mut world, "quit\n");
    assert!(crate::program::wait_for_exit(&mut world).success());
    let position: (i16, i16) = sqlx::query_as("SELECT position_x, position_y FROM characters WHERE name='Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(position, (179, 116));
}

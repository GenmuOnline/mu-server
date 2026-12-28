use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::login::start;
use crate::program::{read_stderr, type_into, wait_for_exit};
use crate::support::Client;
use crate::world::{OPEN_CELL, Player, seed};

const AXE: [u8; 7] = [0, 0, 18, 0, 0, 0x10, 0];
const KRIS: [u8; 7] = [0, 0, 20, 0, 0, 0, 0];

pub(super) async fn request(client: &mut Client, source: u8, target: u8, item: [u8; 7]) {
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
    player.client.expect_empty_skill_list().await;
    assert_eq!(&packet.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, slot]);
    assert_eq!(&packet.as_bytes()[7..], &AXE);
}

async fn moved(client: &mut Client, target: u8) {
    expect_item_move(client, target, AXE).await;
}

async fn expect_item_move(client: &mut Client, target: u8, item: [u8; 7]) {
    let packet = client.receive().await;
    assert_eq!(&packet.as_bytes()[..5], &[0xc3, 12, 0x24, 0, target]);
    assert_eq!(&packet.as_bytes()[5..], &item);
}

async fn moves_committed(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE kind = 'moved'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_raised_agility_requirement_applies_when_the_kris_is_equipped_again(pool: PgPool) {
    keeps_kris_until_unequipped(&pool, "raise-kris-agility", "strength_factor = 39, agility_factor = 39").await;
}

#[sqlx::test]
async fn a_raised_level_requirement_applies_when_the_kris_is_equipped_again(pool: PgPool) {
    keeps_kris_until_unequipped(&pool, "raise-kris-level", "strength_factor = 39, level = 2").await;
}

async fn keeps_kris_until_unequipped(pool: &PgPool, label: &str, raised_requirements: &str) {
    let id = seed_kris(pool).await;
    let generation = Generation::copy(label);
    equip_kris_before_restart(pool, label, &generation).await;

    set_kris_requirements(&generation, raised_requirements);
    let new_world = start(pool, &format!("{label}-after"), "", |config| generation.apply(config)).await;
    let mut returned = Player::login(&new_world, "Player", false).await;
    expect_kris(&mut returned, 0).await;
    unequip_kris_and_retry(&mut returned.client).await;
    assert_kris_in_backpack(pool, id).await;
}

async fn seed_kris(pool: &PgPool) -> String {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters RETURNING id::text",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

fn set_kris_requirements(generation: &Generation, requirements: &str) {
    let items = include_str!("../../../../generations/season-1/content/items.toml");
    generation.write(
        "content/items.toml",
        &items.replacen(
            "requires = { strength_factor = 39, agility_factor = 39 }",
            &format!("requires = {{ {requirements} }}"),
            1,
        ),
    );
}

async fn equip_kris_before_restart(pool: &PgPool, label: &str, generation: &Generation) {
    set_kris_requirements(generation, "strength_factor = 39");
    let mut old_world = start(pool, &format!("{label}-before"), "", |config| generation.apply(config)).await;
    let mut player = Player::login(&old_world, "Player", false).await;
    expect_kris(&mut player, 12).await;
    request(&mut player.client, 12, 0, KRIS).await;
    expect_item_move(&mut player.client, 0, KRIS).await;
    type_into(&mut old_world, "quit\n");
    assert!(
        wait_for_exit(&mut old_world).success(),
        "{}",
        read_stderr(&mut old_world)
    );
}

async fn unequip_kris_and_retry(client: &mut Client) {
    request(client, 0, 12, KRIS).await;
    expect_item_move(client, 12, KRIS).await;
    request(client, 12, 0, KRIS).await;
    refused(client).await;
}

async fn assert_kris_in_backpack(pool: &PgPool, id: String) {
    assert_eq!(moves_committed(pool).await, 2);
    let stored =
        sqlx::query_as::<_, (String, String, i16, i32)>("SELECT id::text, location, slot, durability FROM items")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(stored, (id, "inventory".into(), 0, 20));
}

async fn expect_kris(player: &mut Player, slot: u8) {
    player.select("Knight").await;
    assert_eq!(&player.client.receive().await.as_bytes()[..4], &[0xc3, 52, 0xf3, 3]);
    let packet = player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    assert_eq!(&packet.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, slot]);
    assert_eq!(&packet.as_bytes()[7..], &KRIS);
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
async fn a_move_waiting_on_its_owner_is_refused_when_the_economy_closes(pool: PgPool) {
    let (mut world, mut player) = with_axe(&pool, "move-economy-closed").await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *lock)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    tokio::time::timeout(crate::support::WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE 'SELECT id FROM characters WHERE id = ANY%')")
                .fetch_one(&pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }).await.expect("inventory move waits for the owner lock");
    type_into(&mut world, "shutdown 30\n");
    assert_eq!(player.client.receive().await.code(), 0x0d);
    lock.commit().await.unwrap();
    refused(&mut player.client).await;
    let position: (String, i16) = sqlx::query_as("SELECT location, slot FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(position, ("equipment".into(), 0));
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

#[sqlx::test]
async fn an_occupied_destination_preserves_both_identical_axes(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, place, 0, 'small_axe', 0, 18 FROM characters
         CROSS JOIN (VALUES ('equipment'), ('inventory')) AS places(place) WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let identities =
        || sqlx::query_scalar::<_, String>("SELECT id::text FROM items ORDER BY location").fetch_all(&pool);
    let before = identities().await.unwrap();
    let world = start(&pool, "occupied-drop", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    let packet = player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    assert_eq!(packet.as_bytes()[5], 2);
    for _ in 0..2 {
        request(&mut player.client, 0, 12, AXE).await;
        refused(&mut player.client).await;
    }
    assert_eq!(moves_committed(&pool).await, 0);
    assert_eq!(identities().await.unwrap(), before);
    request(&mut player.client, 0, 13, AXE).await;
    moved(&mut player.client, 13).await;
}

#[sqlx::test]
async fn dropping_the_transport_during_a_write_does_not_revert_the_move(pool: PgPool) {
    let (world, mut player) = with_axe(&pool, "move-disconnect").await;
    let (lock, _) = block_move(&pool, &mut player).await;
    drop(player);
    lock.commit().await.unwrap();
    let mut returned = Player::login(&world, "Player", false).await;
    expect_axe(&mut returned, 12).await;
    assert_eq!(moves_committed(&pool).await, 1);
}

#[sqlx::test]
async fn a_database_outage_refuses_the_drop_but_still_allows_walking(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "move-outage").await;
    let mut outage = crate::support::cut_database_connections(&pool).await;
    request(&mut player.client, 0, 12, AXE).await;
    refused(&mut player.client).await;
    player.step_east(OPEN_CELL, false).await;
    player.sees_move(player.key, [179, 116], 0x70).await;
    outage.reopen().await;
    assert_eq!(moves_committed(&pool).await, 0);
}

#[sqlx::test]
async fn a_lock_on_the_account_applies_to_an_already_playing_character(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "account-item-lock").await;
    sqlx::query("UPDATE accounts SET has_items_locked = true")
        .execute(&pool)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    refused(&mut player.client).await;
    assert_eq!(moves_committed(&pool).await, 0);
}

#[sqlx::test]
async fn a_full_backpack_keeps_the_weapon_equipped(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'
         UNION ALL SELECT id, 'inventory', cell, 'box_of_luck', 0, 1 FROM characters
         CROSS JOIN generate_series(0,63) AS cells(cell) WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let world = start(&pool, "full-backpack", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    player.select("Knight").await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    let packet = player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    assert_eq!(packet.as_bytes()[5], 65);
    for slot in [12, 67, 75] {
        request(&mut player.client, 0, slot, AXE).await;
        refused(&mut player.client).await;
    }
    assert_eq!(moves_committed(&pool).await, 0);
    let equipped = sqlx::query_scalar::<_, String>("SELECT definition FROM items WHERE location = 'equipment'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(equipped, "small_axe");
}

#[sqlx::test]
async fn the_cursor_does_not_override_the_stored_durability_or_options(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "cursor-attributes").await;
    let mut cursor = AXE;
    cursor[2] = 0xff;
    cursor[3] = 0x3f;
    request(&mut player.client, 0, 12, cursor).await;
    moved(&mut player.client, 12).await;
}

#[sqlx::test]
async fn late_arrivals_see_the_current_equipment(pool: PgPool) {
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let (world, mut player) = with_axe(&pool, "move-before-neighbor").await;
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
    let mut watcher = Player::login(&world, "Second", false).await;
    watcher.enter("Watcher", [178, 117]).await;
    let appeared = watcher.client.receive().await;
    assert_eq!(appeared.code(), 0x12);
    assert_eq!(appeared.as_bytes()[10], 0xff);
}

#[sqlx::test]
async fn unlocking_a_character_who_entered_locked_allows_moving_the_weapon(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET has_items_locked = true")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();
    let world = start(&pool, "unlock-items", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    expect_axe(&mut player, 0).await;
    request(&mut player.client, 0, 12, AXE).await;
    refused(&mut player.client).await;
    sqlx::query("UPDATE characters SET has_items_locked = false")
        .execute(&pool)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
}

#[sqlx::test]
async fn a_conflicting_external_move_resumes_from_the_confirmed_inventory(pool: PgPool) {
    let (world, mut player) = with_axe(&pool, "move-state-changed").await;
    sqlx::query("UPDATE items SET location = 'inventory', slot = 1")
        .execute(&pool)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    player.client.expect_closed(crate::support::WAIT).await;
    let mut returned = Player::login(&world, "Player", false).await;
    expect_axe(&mut returned, 13).await;
    request(&mut returned.client, 13, 0, AXE).await;
    moved(&mut returned.client, 0).await;
    assert_eq!(moves_committed(&pool).await, 1);
}

#[sqlx::test]
async fn a_new_item_inside_the_proposed_footprint_prevents_overlap(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "stale-backpack").await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 8, 'box_of_luck', 0, 1 FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    player.client.expect_closed(crate::support::WAIT).await;
    assert_eq!(moves_committed(&pool).await, 0);
}

async fn block_move(pool: &PgPool, player: &mut Player) -> (sqlx::Transaction<'static, sqlx::Postgres>, i32) {
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE items IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    request(&mut player.client, 0, 12, AXE).await;
    let writer = tokio::time::timeout(crate::support::WAIT, async {
        let query = "SELECT pid FROM pg_locks WHERE database = (SELECT oid FROM pg_database
            WHERE datname = current_database()) AND relation = 'items'::regclass AND NOT granted";
        loop {
            if let Some(pid) = sqlx::query_scalar(query).fetch_optional(pool).await.unwrap() {
                break pid;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("item update should be waiting for the lock");
    (lock, writer)
}

#[sqlx::test]
async fn losing_the_database_connection_during_an_update_keeps_the_weapon_equipped(pool: PgPool) {
    let (_world, mut player) = with_axe(&pool, "move-rollback").await;
    let (lock, writer) = block_move(&pool, &mut player).await;
    let terminated: bool = sqlx::query_scalar(
        "SELECT pg_terminate_backend(pid, 1000) FROM pg_stat_activity WHERE pid = $1 AND datname = current_database()",
    )
    .bind(writer)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(terminated);
    lock.commit().await.unwrap();
    refused(&mut player.client).await;
    assert_eq!(moves_committed(&pool).await, 0);
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
    assert_eq!(moves_committed(&pool).await, 1);
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn obfuscation_keeps_the_encrypted_move_result_and_slot(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();
    let world = start(&pool, "move-obfuscated", "", |config| {
        config.replace("obfuscation = false", "obfuscation = true")
    })
    .await;
    let mut player = Player::login(&world, "Player", true).await;
    expect_axe(&mut player, 0).await;
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
}

#[sqlx::test]
async fn only_players_who_see_the_wearer_receive_equipment_changes(pool: PgPool) {
    seed(&pool, "Player", "Knight", [193, 116]).await;
    seed(&pool, "Second", "Watcher", [194, 116]).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();
    crate::monsters::at_boundary(&pool, 75).await;
    let world = start(&pool, "equipment-crowd", "", |config| config).await;
    let mut player = Player::login(&world, "Player", false).await;
    expect_axe(&mut player, 0).await;
    assert_eq!(
        &player.client.receive().await.as_bytes()[..5],
        &[0xc2, 4, 0xb5, 0x13, 75]
    );
    let mut watcher = Player::login(&world, "Second", false).await;
    watcher.select("Watcher").await;
    assert_eq!(watcher.client.receive().await.code(), 0xf3);
    assert_eq!(
        &watcher.client.receive().await.as_bytes()[..7],
        &[0xc4, 0, 14, 0xf3, 0x10, 1, 0]
    );
    watcher.client.expect_empty_skill_list().await;
    assert_eq!(watcher.client.receive().await.code(), 0x12);
    request(&mut watcher.client, 0, 12, AXE).await;
    moved(&mut watcher.client, 12).await;
    player
        .client
        .expect_silence(std::time::Duration::from_millis(120))
        .await;
    request(&mut player.client, 0, 12, AXE).await;
    moved(&mut player.client, 12).await;
    let [high, low] = player.key;
    assert_eq!(
        &watcher.client.receive().await.as_bytes()[..5],
        &[0xc1, 12, 0x25, high, low]
    );
}

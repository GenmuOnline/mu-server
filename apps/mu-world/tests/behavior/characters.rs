use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::login::{VERSION, greet, start};
use crate::program::Running;
use crate::support::{Client, PASSWORD, account, database_of};
use crate::world::Player;

const EMPTY_EQUIPMENT: [u8; 17] = [
    0xff, 0xf0, 0xff, 0xff, 0xff, 0, 0, 0, 0xf8, 0, 0, 0xf0, 0xff, 0xff, 0xff, 0xf0, 0,
];
const SMALL_AXE_EQUIPMENT: [u8; 17] = [
    0, 0xf0, 0xff, 0xff, 0xff, 0, 0, 0, 0xf8, 0, 0, 0x20, 0xff, 0xff, 0xff, 0xf0, 0,
];

fn name_field(name: &[u8]) -> [u8; 10] {
    let mut field = [0; 10];
    field[..name.len()].copy_from_slice(name);
    field
}

pub(super) async fn signed_in(running: &Running) -> Client {
    let mut client = greet(running).await;
    client.login("Player", PASSWORD, VERSION, true).await;
    client.expect_login_result(1).await;
    client
}

async fn list(client: &mut Client) -> Packet {
    client.send(Packet::short(0xf3, &[0]).unwrap()).await;
    let reply = client.receive().await;
    assert_eq!(&reply.as_bytes()[2..4], &[0xf3, 0]);
    reply
}

pub(super) async fn create_character(client: &mut Client, name: &[u8], class: u8) {
    let mut body = vec![1];
    body.extend(name_field(name));
    body.push(class << 4);
    client.send(Packet::short(0xf3, &body).unwrap()).await;
}

pub(super) async fn creation_result(client: &mut Client, result: u8) -> Packet {
    let reply = client.receive().await;
    assert_eq!(&reply.as_bytes()[..5], &[0xc1, 0x2c, 0xf3, 1, result]);
    if result != 1 {
        assert_eq!(&reply.as_bytes()[19..43], &[0xff; 24]);
    }
    if result == 2 {
        assert_eq!(reply.as_bytes()[15], 0xff);
    }
    reply
}

pub(super) async fn create(client: &mut Client, name: &[u8], class: u8, result: u8) {
    create_character(client, name, class).await;
    let reply = creation_result(client, result).await;
    if result == 1 {
        let mut equipment = [0xff; 24];
        let items: &[u8] = match class {
            1 => &[32, 0],
            2 => &[143, 0, 128, 0],
            3 | 4 => &[1, 0, 192, 0],
            _ => &[],
        };
        equipment[..items.len()].copy_from_slice(items);
        assert_eq!(reply.as_bytes()[19..43], equipment);
    }
}

async fn delete_character(client: &mut Client, name: &[u8], code: &[u8]) {
    let mut body = vec![2];
    body.extend(name_field(name));
    body.extend(name_field(code));
    client.send(Packet::short(0xf3, &body).unwrap()).await;
}

async fn delete(client: &mut Client, name: &[u8], code: &[u8], result: u8) {
    delete_character(client, name, code).await;
    assert_eq!(client.receive().await.as_bytes(), &[0xc1, 5, 0xf3, 2, result]);
}

fn expect_record(record: &[u8], slot: u8, name: &[u8], level: u16, (class, equipment): (u8, [u8; 17])) {
    assert_eq!(record.len(), 0x22);
    assert_eq!(record[0], slot);
    assert_eq!(record[1..11], name_field(name));
    assert_eq!(record[11], 0);
    assert_eq!(record[12..14], level.to_le_bytes());
    assert_eq!(record[14..16], [0, class]);
    assert_eq!(record[16..33], equipment);
    assert_eq!(record[33], 0xff);
}

async fn set_level(pool: &PgPool, name: &str, level: i32) {
    assert_eq!(
        sqlx::query("UPDATE characters SET level = $1 WHERE name = $2")
            .bind(level)
            .bind(name)
            .execute(pool)
            .await
            .unwrap()
            .rows_affected(),
        1
    );
}

#[sqlx::test]
async fn an_account_without_characters_gets_an_empty_list(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "empty-character-list", "", |config| config).await;
    let mut client = signed_in(&running).await;
    assert_eq!(list(&mut client).await.as_bytes(), &[0xc1, 7, 0xf3, 0, 4, 0, 0]);
}

#[sqlx::test]
async fn the_list_has_one_record_per_character_in_the_order_of_their_places(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "ordered-character-list", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Zorro", 1, 1).await;
    create(&mut client, b"Alba", 2, 1).await;
    set_level(&pool, "Zorro", 387).await;

    let reply = list(&mut client).await;
    let bytes = reply.as_bytes();
    assert_eq!(&bytes[..7], &[0xc1, 75, 0xf3, 0, 4, 0, 2]);
    expect_record(&bytes[7..41], 0, b"Zorro", 387, (0x20, SMALL_AXE_EQUIPMENT));
    let elf_equipment = [
        15, 0, 0xff, 0xff, 0xff, 0, 0, 0, 0xf8, 0, 0, 0x80, 0x8f, 0xff, 0xff, 0, 0,
    ];
    expect_record(&bytes[41..75], 1, b"Alba", 1, (0x40, elf_equipment));
}

#[sqlx::test]
async fn the_list_keeps_the_character_and_equipment_when_a_backpack_item_is_unknown(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "list-unknown-backpack-item", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'unknown_blade', 0, 18 FROM characters WHERE name = 'Tester'",
    )
    .execute(&pool)
    .await
    .unwrap();

    let reply = list(&mut knight.client).await;
    assert_eq!(reply.as_bytes()[6], 1);
    expect_record(&reply.as_bytes()[7..], 0, b"Tester", 1, (0x20, SMALL_AXE_EQUIPMENT));
}

#[sqlx::test]
async fn the_list_keeps_the_character_when_equipment_is_unknown(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "list-unknown-equipped-item", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Alba", 0, 1).await;
    create(&mut client, b"Tester", 1, 1).await;
    sqlx::query("UPDATE items SET definition = 'unknown_blade'")
        .execute(&pool)
        .await
        .unwrap();

    let reply = list(&mut client).await;
    assert_eq!(reply.as_bytes()[6], 2);
    expect_record(&reply.as_bytes()[7..41], 0, b"Alba", 1, (0, EMPTY_EQUIPMENT));
    expect_record(&reply.as_bytes()[41..], 1, b"Tester", 1, (0x20, EMPTY_EQUIPMENT));
}

#[sqlx::test]
async fn a_name_that_the_client_cannot_read_does_not_hide_other_characters(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "unencodable-list-entry", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Alba", 0, 1).await;
    create(&mut client, b"Hidden", 0, 1).await;
    sqlx::query("UPDATE characters SET name = '雪花' WHERE name = 'Hidden'")
        .execute(&pool)
        .await
        .unwrap();

    let reply = list(&mut client).await;
    assert_eq!(reply.as_bytes()[6], 1);
    expect_record(&reply.as_bytes()[7..], 0, b"Alba", 1, (0, EMPTY_EQUIPMENT));
}

#[sqlx::test]
async fn a_created_character_is_in_the_next_list(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "character-creation", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create_character(&mut client, b"Tester", 1).await;
    let reply = creation_result(&mut client, 1).await;
    assert_eq!(reply.as_bytes()[5..15], name_field(b"Tester"));
    assert_eq!(reply.as_bytes()[15..19], [0, 1, 0, 0x20]);
    assert_eq!(reply.as_bytes()[19..21], [32, 0]);
    assert_eq!(reply.as_bytes()[21..43], [0xff; 22]);

    let listed = list(&mut client).await;
    assert_eq!(listed.as_bytes()[6], 1);
    expect_record(&listed.as_bytes()[7..], 0, b"Tester", 1, (0x20, SMALL_AXE_EQUIPMENT));
}

#[sqlx::test]
async fn a_server_kit_can_start_a_knight_with_the_axe_in_the_backpack(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::copy("starter-axe-in-backpack");
    generation.write(
        "starter-kit.toml",
        &format!(
            "[[class]]\nkey = 'dark_knight'\nstarter_items = [{{ slot = 24, item = 'small_axe' }}]\n{}",
            crate::support::DELAYED_RESOURCES
        ),
    );
    let settings = generation.0.join("starter-kit.toml");
    let running = start(&pool, "starter-axe-in-backpack", "", |config| {
        config.replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", settings.display()),
        )
    })
    .await;
    let mut knight = Player::login(&running, "Player", false).await;
    create_character(&mut knight.client, b"Tester", 1).await;
    assert_eq!(
        creation_result(&mut knight.client, 1).await.as_bytes()[19..43],
        [0xff; 24]
    );

    knight.select("Tester").await;
    assert_eq!(&knight.client.receive().await.as_bytes()[..4], &[0xc3, 52, 0xf3, 3]);
    assert_eq!(
        knight.client.receive().await.as_bytes(),
        [0xc4, 0, 14, 0xf3, 0x10, 1, 24, 0, 0, 18, 0, 0, 0x10, 0]
    );
    knight.client.expect_empty_skill_list().await;
}

#[sqlx::test]
async fn a_knight_keeps_both_warrior_rings_on_reentry(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::copy("warrior-rings");
    generation.write(
        "rings.toml",
        &format!(
            "[[starter_grant]]\nenabled = true\nclasses = ['dark_knight']\n\
             items = [{{ item = 'ring_of_warrior_40' }}, {{ item = 'ring_of_warrior_80' }}]\n{}",
            crate::support::DELAYED_RESOURCES
        ),
    );
    let settings = generation.0.join("rings.toml");
    let running = start(&pool, "warrior-rings", "", |config| {
        config.replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", settings.display()),
        )
    })
    .await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    let initial = item_ids(&pool).await;
    assert_eq!(initial.len(), 3);
    enter_with_rings(&mut knight).await;
    drop(knight);
    let mut returning = Player::login(&running, "Player", false).await;
    enter_with_rings(&mut returning).await;
    assert_eq!(item_ids(&pool).await, initial);
}

async fn enter_with_rings(knight: &mut Player) {
    knight.select("Tester").await;
    assert_eq!(&knight.client.receive().await.as_bytes()[..4], &[0xc3, 52, 0xf3, 3]);
    let packet = knight.client.receive().await;
    knight.client.expect_empty_skill_list().await;
    let inventory = packet.as_bytes();
    assert_eq!(inventory[..6], [0xc4, 0, 30, 0xf3, 0x10, 3]);
    assert_eq!(inventory[6..14], [0, 0, 0, 18, 0, 0, 0x10, 0]);
    assert_eq!(inventory[14..22], [12, 20, 8, 31, 0, 0, 0xd0, 0]);
    assert_eq!(inventory[22..], [13, 20, 16, 32, 0, 0, 0xd0, 0]);
}

const WARRIOR_RINGS: &str = "[[starter_grant]]\nenabled = true\nclasses = ['dark_lord']\n\
    items = [{ item = 'ring_of_warrior_40' }, { item = 'ring_of_warrior_80' }]\n";

// The second world takes the number of the killed one, so the wait for it must be short.
const QUICK_TAKEOVER: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 2\n";

async fn start_with_settings(pool: &PgPool, generation: &Generation, label: &str, settings: &str) -> Running {
    generation.write(&format!("{label}.toml"), settings);
    let path = generation.0.join(format!("{label}.toml"));
    let source = generation.0.display().to_string();
    start(pool, label, QUICK_TAKEOVER, |config| {
        let bundled = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
        config.replace(bundled, &source).replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", path.display()),
        )
    })
    .await
}

/// Returns the player and everything in the creation reply that does not depend on the name.
async fn create_dark_lord(running: &Running, account_name: &str) -> (Player, Vec<u8>) {
    let mut lord = Player::login(running, account_name, false).await;
    create_character(&mut lord.client, account_name.as_bytes(), 4).await;
    let reply = creation_result(&mut lord.client, 1).await;
    let unnamed = reply.as_bytes()[15..].to_vec();
    (lord, unnamed)
}

async fn enter_as(player: &mut Player, character: &str) -> Vec<u8> {
    player.select(character).await;
    assert_eq!(&player.client.receive().await.as_bytes()[..4], &[0xc3, 52, 0xf3, 3]);
    let inventory = player.client.receive().await.as_bytes().to_vec();
    player.client.expect_empty_skill_list().await;
    inventory
}

/// Everything persisted for one item but its identity and owner.
type Stored = (String, i16, String, i16, i32, String);

type ItemRow = (String, String, i16, String, i16, i32, String, i64, i64);

/// A character's items, each with its identity and the number of times it was created, in all and for its owner.
async fn items_of(pool: &PgPool, character: &str) -> Vec<(String, Stored, (i64, i64))> {
    let rows: Vec<ItemRow> = sqlx::query_as(
        "SELECT i.id::text, i.location, i.slot, i.definition, i.level, i.durability, \
         coalesce((SELECT string_agg(o.definition || ':' || o.rank, ',' ORDER BY o.definition) \
                   FROM item_options o WHERE o.item_id = i.id), ''), \
         (SELECT count(*) FROM item_history_entries h WHERE h.item_id = i.id AND h.kind = 'created'), \
         (SELECT count(*) FROM item_history_entries h WHERE h.item_id = i.id AND h.kind = 'created' \
          AND h.to_character_id = i.character_id) \
         FROM items i JOIN characters c ON c.id = i.character_id WHERE c.name = $1 ORDER BY i.location, i.slot",
    )
    .bind(character)
    .fetch_all(pool)
    .await
    .unwrap();
    rows.into_iter()
        .map(|row| (row.0, (row.1, row.2, row.3, row.4, row.5, row.6), (row.7, row.8)))
        .collect()
}

fn stored(items: &[(String, Stored, (i64, i64))]) -> Vec<Stored> {
    items.iter().map(|item| item.1.clone()).collect()
}

#[sqlx::test]
async fn muna_only_grants_rings_on_creation(pool: PgPool) {
    account(&pool, "Plain").await;
    account(&pool, "Scripted").await;
    let generation = Generation::copy("muna-rings");
    let welcome = include_str!("../../../../generations/season-1/scripts/welcome.luau");
    generation.add_module("welcome", welcome);
    let plain = start_with_settings(&pool, &generation, "rings-toml", WARRIOR_RINGS).await;
    let (mut toml_lord, toml_reply) = create_dark_lord(&plain, "Plain").await;
    let toml_inventory = enter_as(&mut toml_lord, "Plain").await;
    let toml_items = items_of(&pool, "Plain").await;
    drop((toml_lord, plain));

    let muna = include_str!("../../../../config/muna.example.toml").replace("modules = []", "modules = ['welcome']");
    let scripted = start_with_settings(&pool, &generation, "rings-muna", &muna).await;
    let (mut lord, reply) = create_dark_lord(&scripted, "Scripted").await;
    let original = items_of(&pool, "Scripted").await;
    assert_eq!(original.len(), 4);
    assert!(original.iter().all(|item| item.2 == (1, 1)), "{original:?}");
    assert_eq!((reply, stored(&original)), (toml_reply, stored(&toml_items)));

    delete(&mut lord.client, b"Scripted", b"1234567", 1).await;
    let restored = database_of(&pool).await.restore_character("Scripted", 5).await.unwrap();
    assert!(matches!(restored, storage::Restoration::Restored(_)), "{restored:?}");
    assert_eq!(items_of(&pool, "Scripted").await, original);

    let inventory = enter_as(&mut lord, "Scripted").await;
    assert_eq!(inventory, toml_inventory);
    assert_eq!(inventory[22..30], [12, 20, 8, 31, 0, 0, 0xd0, 0]);
    assert_eq!(inventory[30..], [13, 20, 16, 32, 0, 0, 0xd0, 0]);
    drop(lord);
    let mut returning = Player::login(&scripted, "Scripted", false).await;
    assert_eq!(enter_as(&mut returning, "Scripted").await, inventory);
    assert_eq!(items_of(&pool, "Scripted").await, original);
    assert_eq!(items_of(&pool, "Plain").await, toml_items);
}

#[sqlx::test]
async fn a_new_knight_equips_the_same_axe_on_entry_and_reconnection(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "reenter-with-starter-axe", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;

    let initial = item_ids(&pool).await;
    assert_eq!(initial.len(), 1);
    enter_with_axe(&mut knight).await;
    drop(knight);
    let mut returning = Player::login(&running, "Player", false).await;
    enter_with_axe(&mut returning).await;
    assert_eq!(item_ids(&pool).await, initial);
}

async fn enter_with_axe(knight: &mut Player) {
    knight.select("Tester").await;
    assert_eq!(
        &knight.client.receive().await.as_bytes()[..7],
        &[0xc3, 52, 0xf3, 3, 133, 127, 0]
    );
    assert_eq!(
        knight.client.receive().await.as_bytes(),
        [0xc4, 0, 14, 0xf3, 0x10, 1, 0, 0, 0, 18, 0, 0, 0x10, 0]
    );
    knight.client.expect_empty_skill_list().await;
}

#[sqlx::test]
async fn a_restored_knight_keeps_the_same_equipped_axe(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "restore-starter-axe", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    let initial = item_ids(&pool).await;
    assert_eq!(initial.len(), 1);

    delete(&mut knight.client, b"Tester", b"1234567", 1).await;
    assert_eq!(list(&mut knight.client).await.as_bytes()[6], 0);
    let restored = database_of(&pool).await.restore_character("Tester", 5).await.unwrap();
    assert!(matches!(restored, storage::Restoration::Restored(_)), "{restored:?}");

    let listed = list(&mut knight.client).await;
    expect_record(&listed.as_bytes()[7..], 0, b"Tester", 1, (0x20, SMALL_AXE_EQUIPMENT));
    enter_with_axe(&mut knight).await;
    assert_eq!(item_ids(&pool).await, initial);
}

#[sqlx::test]
async fn an_unrecognized_stored_item_prevents_entry(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "refuse-unknown-stored-item", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    assert_eq!(
        sqlx::query("UPDATE items SET definition = 'unknown_blade'")
            .execute(&pool)
            .await
            .unwrap()
            .rows_affected(),
        1
    );

    knight.select("Tester").await;
    knight.client.expect_closed(crate::support::WAIT).await;
}

#[sqlx::test]
async fn a_worn_item_in_the_wrong_slot_prevents_entry(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "refuse-invalid-stored-equipment", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    assert_eq!(
        sqlx::query("UPDATE items SET slot = 2")
            .execute(&pool)
            .await
            .unwrap()
            .rows_affected(),
        1
    );

    knight.select("Tester").await;
    knight.client.expect_closed(crate::support::WAIT).await;
}

#[sqlx::test]
async fn a_failed_inventory_read_prevents_entry_until_it_can_be_retried(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "unavailable-starter-axe", "", |config| config).await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    sqlx::query("ALTER TABLE items RENAME TO unavailable_items")
        .execute(&pool)
        .await
        .unwrap();

    knight.select("Tester").await;
    assert_eq!(knight.client.receive().await.code(), 0x0d);
    knight.client.expect_silence(Duration::from_millis(100)).await;
    sqlx::query("ALTER TABLE unavailable_items RENAME TO items")
        .execute(&pool)
        .await
        .unwrap();
    enter_with_axe(&mut knight).await;
}

async fn item_ids(pool: &PgPool) -> Vec<String> {
    sqlx::query_scalar("SELECT id::text FROM items ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn other_players_see_the_knights_equipped_axe(pool: PgPool) {
    account(&pool, "Player").await;
    crate::world::seed(&pool, "Second", "Watcher", [134, 127]).await;
    let running = start(&pool, "starter-axe-appearance", "", crate::support::delay_resources).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    watcher.enter("Watcher", [134, 127]).await;
    watcher.expect_lumen().await;
    let mut knight = Player::login(&running, "Player", false).await;
    create(&mut knight.client, b"Tester", 1, 1).await;
    knight.select("Tester").await;
    assert_eq!(&knight.client.receive().await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&knight.client.receive().await.as_bytes()[3..6], &[0xf3, 0x10, 1]);
    knight.client.expect_empty_skill_list().await;

    let appears = watcher.client.receive().await;
    let bytes = appears.as_bytes();
    assert_eq!(bytes[..5], [0xc2, 0, 49, 0x12, 1]);
    assert_eq!([bytes[5] & 0x7f, bytes[6]], knight.key);
    assert_eq!(bytes[10..27], SMALL_AXE_EQUIPMENT);
    assert_eq!(bytes[33..43], name_field(b"Tester"));
}

#[sqlx::test]
async fn the_sixth_character_has_no_place(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "no-sixth-place", "", |config| config).await;
    let mut client = signed_in(&running).await;
    for name in ["One", "Two", "Three", "Four", "Five"] {
        create(&mut client, name.as_bytes(), 0, 1).await;
    }
    create(&mut client, b"Six", 1, 2).await;
    assert!(item_ids(&pool).await.is_empty());
    assert_eq!(list(&mut client).await.as_bytes()[6], 5);
}

#[sqlx::test]
async fn a_name_already_taken_or_outside_the_pattern_is_refused(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "invalid-character-names", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Tester", 0, 1).await;
    for name in ["tester", "AB", "A B"] {
        create(&mut client, name.as_bytes(), 1, 0).await;
    }
    assert!(item_ids(&pool).await.is_empty());
    assert_eq!(list(&mut client).await.as_bytes()[6], 1);
}

#[sqlx::test]
async fn a_name_the_client_would_discard_is_refused_by_default(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "default-name-parts", "", |config| config).await;
    let mut client = signed_in(&running).await;
    for name in ["Webzen", "webzen1", "xWeBzEn9"] {
        create(&mut client, name.as_bytes(), 0, 0).await;
    }
    create(&mut client, b"Webze", 0, 1).await;
    let reply = list(&mut client).await;
    assert_eq!(reply.as_bytes()[6], 1);
    expect_record(&reply.as_bytes()[7..], 0, b"Webze", 1, (0, EMPTY_EQUIPMENT));
}

#[sqlx::test]
async fn webzen_and_gm_are_common_names(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::with_two_letter_names("empty-name-parts");
    let running = start(&pool, "ordinary-names", "", |config| {
        generation
            .apply(config)
            .replace("[client]", "[client]\nrefused_name_parts = []")
    })
    .await;
    let mut client = signed_in(&running).await;
    for name in ["Webzen", "webzen1", "xWeBzEn9", "GM"] {
        create(&mut client, name.as_bytes(), 0, 1).await;
    }
    let reply = list(&mut client).await;
    for (slot, name) in [(0, "Webzen"), (1, "webzen1"), (2, "xWeBzEn9"), (3, "GM")] {
        let at = 7 + usize::from(slot) * 34;
        expect_record(
            &reply.as_bytes()[at..at + 34],
            slot,
            name.as_bytes(),
            1,
            (0, EMPTY_EQUIPMENT),
        );
    }
    let roles = sqlx::query_scalar::<_, Option<String>>("SELECT staff_role FROM characters")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(roles, [None, None, None, None]);
}

#[sqlx::test]
async fn configured_name_parts_replace_the_bundled_list_and_are_literal(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::copy("replacement-name-parts");
    generation.write(
        "content/characters.toml",
        "per_account = 5\nname_pattern = '^[A-Za-z0-9.]{3,10}$'\n",
    );
    let running = start(&pool, "replacement-name-parts", "", |config| {
        generation.apply(config).replace(
            "[client]",
            "[client]\nrefused_name_parts = ['A.b', 'MASK', '1234567890', 'MASK', 'MAS']",
        )
    })
    .await;
    let mut client = signed_in(&running).await;
    for name in ["XA.BZ", "gMaSkd", "1234567890"] {
        create(&mut client, name.as_bytes(), 0, 0).await;
    }
    for name in ["XAxBZ", "webzen1"] {
        create(&mut client, name.as_bytes(), 0, 1).await;
    }
}

#[sqlx::test]
async fn a_filtered_name_has_the_pattern_refusal_packet_even_without_database_access(pool: PgPool) {
    account(&pool, "Player").await;
    let mut running = start(&pool, "name-filter-outage", "[log]\ndirectory = 'logs'", |config| {
        config
    })
    .await;
    let mut client = signed_in(&running).await;
    let mut outage = crate::support::cut_database_connections(&pool).await;
    create_character(&mut client, b"webzen1", 0).await;
    let filtered = creation_result(&mut client, 0).await;
    create_character(&mut client, b"xWeBzEn9", 0).await;
    creation_result(&mut client, 0).await;
    client.expect_silence(Duration::from_millis(100)).await;
    outage.reopen().await;
    drop(client);
    crate::program::type_into(&mut running, "quit\n");
    assert!(crate::program::wait_for_exit(&mut running).success());

    let log = crate::login::log_text(&running);
    let events: Vec<_> = log
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .filter(|event| event["fields"]["message"] == "character creation refused by the client name filter")
        .collect();
    assert_eq!(events.len(), 2, "{log}");
    assert!(events.iter().all(|event| event["level"] == "INFO"), "{log}");

    let generation = Generation::copy("name-filter-pattern");
    generation.write(
        "content/characters.toml",
        "per_account = 5\nname_pattern = '^[A-Za-z]{3,10}$'\n",
    );
    let running = start(&pool, "name-filter-pattern", "", |config| {
        generation
            .apply(config)
            .replace("[client]", "[client]\nrefused_name_parts = []")
    })
    .await;
    let mut client = signed_in(&running).await;
    create_character(&mut client, b"webzen1", 0).await;
    assert_eq!(creation_result(&mut client, 0).await.as_bytes(), filtered.as_bytes());
}

#[sqlx::test]
async fn an_existing_webzen_character_can_still_enter_and_play(pool: PgPool) {
    let cell = crate::world::OPEN_CELL;
    let next_cell = [179, 116];
    crate::world::seed(&pool, "Player", "webzen1", cell).await;
    crate::world::seed(&pool, "Second", "Watcher", [178, 117]).await;
    crate::attack::still_monster(&pool).await;
    let running = start(&pool, "existing-webzen", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    player.enter("webzen1", cell).await;
    watcher.enter("Watcher", [178, 117]).await;
    let monster = crate::attack::arrivals(&mut player.client).await;
    crate::attack::arrivals(&mut watcher.client).await;
    player.client.send(crate::attack::attack(0xd7, monster, 0x78, 3)).await;
    let result = crate::attack::next(&mut player.client, 0xd7).await;
    assert_eq!(&result.as_bytes()[..5], &[0xc1, 8, 0xd7, monster[0], monster[1]]);
    let swing = crate::attack::next(&mut watcher.client, 0x18).await;
    assert_eq!(swing.as_bytes(), [0xc1, 7, 0x18, player.key[0], player.key[1], 3, 0x78]);

    player.step_east(cell, false).await;
    watcher.sees_move(player.key, next_cell, 0x70).await;
}

#[sqlx::test]
async fn a_name_allowed_in_one_world_can_enter_another_with_the_filter(pool: PgPool) {
    account(&pool, "Player").await;
    let mut first = start(&pool, "names-allowed", "", |config| {
        config.replace("[client]", "[client]\nrefused_name_parts = []")
    })
    .await;
    let mut client = signed_in(&first).await;
    create(&mut client, b"webzen1", 0, 1).await;
    drop(client);
    crate::program::type_into(&mut first, "quit\n");
    assert!(crate::program::wait_for_exit(&mut first).success());

    let second = crate::program::spawn("names-filtered", Some(&crate::support::url_of(&pool)), |address| {
        let config = crate::support::config_text(address)
            .replace("id = 0", "id = 1")
            .replace("Main", "Filtered");
        format!("{}\n[log]\ndirectory = 'logs'", crate::support::delay_resources(config))
    });
    tokio::time::timeout(crate::support::WAIT, async {
        while !second.scratch.join("logs").is_dir()
            || !crate::login::log_text(&second).contains("listening for game clients")
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the second world accepts clients");

    let mut player = Player::login(&second, "Player", false).await;
    create(&mut player.client, b"webzen2", 0, 0).await;
    player.select("webzen1").await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[..7], &[0xc3, 0x34, 0xf3, 3, 133, 127, 0]);
}

#[sqlx::test]
async fn an_existing_character_named_webzen_has_no_staff_move_permission(pool: PgPool) {
    let cell = [133, 127];
    crate::world::seed(&pool, "Player", "Webzen", cell).await;
    let settings = concat!(
        "[commands.move]\nmodule = '",
        env!("CARGO_MANIFEST_DIR"),
        "/../../generations/season-1/scripts/move.luau'\nmemory_bytes = 1048576\nexecution_milliseconds = 1000\n",
        "[commands.move.staff]\nenabled = true\nroles = '",
        env!("CARGO_MANIFEST_DIR"),
        "/../../config/roles.example.toml'\n"
    );
    let running = start(&pool, "webzen-no-staff", settings, |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    player.enter("Webzen", cell).await;
    for (command, text) in [
        (
            b"/gm on\0".as_slice(),
            b"Staff permissions follow your character's role.".as_slice(),
        ),
        (
            b"/move Webzen lorencia 134 127\0",
            b"The player.move permission is required.",
        ),
    ] {
        let mut body = name_field(b"Webzen").to_vec();
        body.extend_from_slice(command);
        player.client.send(Packet::short(0, &body).unwrap()).await;
        let reply = crate::attack::next(&mut player.client, 0x0d).await;
        assert!(
            reply.as_bytes().windows(text.len()).any(|part| part == text),
            "{reply:?}"
        );
    }
}

#[sqlx::test]
async fn a_name_with_an_accent_is_refused_by_the_pattern(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "accented-character-name", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Jos\xe9", 0, 0).await;
    assert_eq!(list(&mut client).await.as_bytes()[6], 0);
}

#[sqlx::test]
async fn a_magic_gladiator_needs_its_level_220_character(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::copy("locked-dark-lord");
    generation.require_dark_lord_level(300);
    let running = start(&pool, "gladiator-unlock", "", |config| generation.apply(config)).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Knight", 1, 1).await;

    set_level(&pool, "Knight", 219).await;
    assert_eq!(&list(&mut client).await.as_bytes()[4..6], &[2, 0]);
    create(&mut client, b"Gladiator", 3, 0).await;

    set_level(&pool, "Knight", 220).await;
    assert_eq!(&list(&mut client).await.as_bytes()[4..6], &[3, 0]);
    create(&mut client, b"Gladiator", 3, 1).await;
}

#[sqlx::test]
async fn a_dark_lord_is_born_with_25_of_command(pool: PgPool) {
    let player = account(&pool, "Player").await;
    let running = start(&pool, "dark-lord-command", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Darklord", 4, 1).await;

    let stored = database_of(&pool)
        .await
        .load_character(player, "Darklord")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((stored.class.as_str(), stored.command), ("dark_lord", 25));
}

#[sqlx::test]
async fn deleting_with_the_wrong_code_deletes_nothing(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "wrong-delete-code", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Tester", 0, 1).await;

    delete(&mut client, b"Tester", b"7654321", 2).await;
    assert_eq!(list(&mut client).await.as_bytes()[6], 1);
}

#[sqlx::test]
async fn too_many_wrong_personal_codes_block_deletion_while_login_still_works(pool: PgPool) {
    account(&pool, "Player").await;
    account(&pool, "Other").await;
    let rules = "[login]\nfailures_per_account = 2\nfailures_per_address = 2";
    let running = start(&pool, "personal-code-limit", rules, |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Tester", 0, 1).await;

    for code in [b"7654321", b"1234568", b"1234567"] {
        delete(&mut client, b"Tester", code, 2).await;
    }
    assert_eq!(list(&mut client).await.as_bytes()[6], 1);

    let mut other = greet(&running).await;
    other.login("Other", PASSWORD, VERSION, true).await;
    other.expect_login_result(1).await;
    create(&mut other, b"Sample", 0, 1).await;
    delete(&mut other, b"Sample", b"1234567", 2).await;
}

#[sqlx::test]
async fn a_deleted_character_leaves_the_list_and_its_name_stays_taken(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "soft-delete", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Tester", 0, 1).await;

    delete(&mut client, b"Tester", b"1234567", 1).await;
    assert_eq!(list(&mut client).await.as_bytes()[6], 0);
    create(&mut client, b"tester", 0, 0).await;
    create_character(&mut client, b"Another", 0).await;
    assert_eq!(creation_result(&mut client, 1).await.as_bytes()[15], 0);
}

#[sqlx::test]
async fn nothing_is_created_or_deleted_while_the_database_does_not_answer(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "character-outage", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Tester", 0, 1).await;

    let mut outage = crate::support::cut_database_connections(&pool).await;
    create_character(&mut client, b"Another", 0).await;
    assert_eq!(client.receive().await.code(), 0x0d);
    creation_result(&mut client, 0).await;
    delete_character(&mut client, b"Tester", b"1234567").await;
    assert_eq!(client.receive().await.code(), 0x0d);
    client.expect_silence(Duration::from_millis(100)).await;
    outage.reopen().await;

    let reply = list(&mut client).await;
    expect_record(&reply.as_bytes()[7..], 0, b"Tester", 1, (0, EMPTY_EQUIPMENT));
}

pub(super) struct Generation(PathBuf);

impl Generation {
    fn with_two_letter_names(label: &str) -> Self {
        let generation = Self::copy(label);
        let path = generation.0.join("content/characters.toml");
        let text = fs::read_to_string(&path).unwrap().replace("{3,10}", "{2,10}");
        fs::write(path, text).unwrap();
        generation
    }

    pub(super) fn copy(label: &str) -> Self {
        let generation = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1"));
        let scratch = std::env::temp_dir().join(format!("mu-world-{label}-{}", std::process::id()));
        fs::create_dir_all(scratch.join("content/maps")).unwrap();
        fs::create_dir_all(scratch.join("profiles")).expect("create profiles directory");
        fs::create_dir_all(scratch.join("scripts")).expect("create scripts directory");
        for file in [
            "generation.toml",
            "profiles/repack-1.02i.toml",
            "content/characters.toml",
            "content/classes.toml",
            "content/items.toml",
            "content/upgrades.toml",
            "content/maps.toml",
            "content/skills.toml",
            "content/wear.toml",
            "content/maps/lorencia.cells",
            "content/maps/noria.cells",
            "scripts/monster_experience.luau",
        ] {
            fs::copy(generation.join(file), scratch.join(file)).unwrap();
        }
        Self(scratch)
    }

    fn require_dark_lord_level(&self, level: u16) {
        let classes = self.0.join("content/classes.toml");
        let original = fs::read_to_string(&classes).unwrap();
        let key = r#"key = "dark_lord""#;
        let (before, after) = original.split_once(key).expect("the generation has a Dark Lord");
        let updated = format!("{before}{key}\nneeds_a_character_of_level = {level}{after}");
        fs::write(classes, updated).unwrap();
    }

    pub(super) fn add_module(&self, name: &str, source: &str) {
        fs::create_dir_all(self.0.join("scripts")).unwrap();
        self.write(&format!("scripts/{name}.luau"), source);
    }

    pub(super) fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    pub(super) fn write(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }

    pub(super) fn apply(&self, config: String) -> String {
        config.replace(
            concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1"),
            self.0.to_str().unwrap(),
        )
    }
}

impl Drop for Generation {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn replace_session_token(pool: &PgPool) {
    sqlx::query("UPDATE account_sessions SET token = gen_random_uuid()")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn a_replaced_session_cannot_create_or_get_a_database_notice(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "create-on-replaced-session", "", |config| config).await;
    let mut client = signed_in(&running).await;

    replace_session_token(&pool).await;
    create_character(&mut client, b"New", 0).await;
    client.expect_closed(crate::support::WAIT).await;
}

#[sqlx::test]
async fn a_replaced_session_cannot_delete_or_get_a_database_notice(pool: PgPool) {
    account(&pool, "Player").await;
    let running = start(&pool, "delete-on-replaced-session", "", |config| config).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Knight", 0, 1).await;

    replace_session_token(&pool).await;
    delete_character(&mut client, b"Knight", b"1234567").await;
    client.expect_closed(crate::support::WAIT).await;
}

#[sqlx::test]
async fn the_name_pattern_cannot_allow_outer_spaces(pool: PgPool) {
    account(&pool, "Player").await;
    let generation = Generation::copy("names-with-spaces");
    fs::write(
        generation.0.join("content/characters.toml"),
        "per_account = 5\nname_pattern = \"^[A-Za-z ]{3,10}$\"\n",
    )
    .unwrap();
    let running = start(&pool, "names-with-spaces", "", |config| generation.apply(config)).await;
    let mut client = signed_in(&running).await;

    create(&mut client, b" Sir", 0, 0).await;
    create(&mut client, b"Sir ", 0, 0).await;
    create(&mut client, b"Sir Al", 0, 1).await;
}

async fn wait_for_table_lock(pool: &PgPool, table: &str) {
    tokio::time::timeout(crate::support::WAIT, async {
        let waiting = "SELECT EXISTS(
            SELECT FROM pg_locks WHERE relation = $1::text::regclass
            AND database = (SELECT oid FROM pg_database WHERE datname = current_database())
            AND NOT granted)";
        while !sqlx::query_scalar::<_, bool>(waiting)
            .bind(table)
            .fetch_one(pool)
            .await
            .unwrap_or_else(|error| panic!("read lock waiters for {table}: {error}"))
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no character request waiting for {table}"));
}

#[sqlx::test]
async fn a_pending_creation_finishes_even_when_shutdown_closes_the_client(pool: PgPool) {
    use crate::program::{assert_left_closed, wait_for_exit};
    use crate::support::WAIT;
    account(&pool, "Player").await;
    let mut running = start(&pool, "pending-creation", "", |c| c).await;
    let mut client = signed_in(&running).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE characters IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    create_character(&mut client, b"Knight", 0).await;
    wait_for_table_lock(&pool, "characters").await;
    crate::program::send_terminate(&running);
    client.expect_closed(WAIT).await;
    lock.commit().await.unwrap();
    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
    let saved: i64 = sqlx::query_scalar("SELECT count(*) FROM characters")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved, 1);
}

#[sqlx::test]
async fn shutdown_preserves_the_session_until_a_pending_deletion_can_lock_it(pool: PgPool) {
    use crate::program::{assert_left_closed, send_terminate, wait_for_exit};
    use crate::support::{WAIT, wait_for_listed};

    let player = account(&pool, "Player").await;
    let database = database_of(&pool).await;
    let mut running = start(&pool, "pending-deletion", "", |c| c).await;
    let mut client = signed_in(&running).await;
    create(&mut client, b"Knight", 0, 1).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE accounts IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    delete_character(&mut client, b"Knight", b"1234567").await;
    wait_for_table_lock(&pool, "accounts").await;
    send_terminate(&running);
    client.expect_closed(WAIT).await;
    wait_for_listed(&database, |world| !world.is_accepting_players).await;
    lock.commit().await.unwrap();
    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
    assert!(database.load_character(player, "Knight").await.unwrap().is_none());
}

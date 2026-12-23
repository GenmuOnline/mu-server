use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::create;
use crate::inventory::request;
use crate::login::start;
use crate::program::{Running, read_stderr, spawn, wait_for_exit};
use crate::support::{account, config_text, url_of};
use crate::world::{OPEN_CELL, Player, seed};

const DARK_WIZARD: u8 = 0;
const DARK_KNIGHT: u8 = 1;
const FAIRY_ELF: u8 = 2;

const ENERGY_BALL_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 17, 1];
const EMPTY_LIST: [u8; 5] = [0xc1, 5, 0xf3, 0x11, 0];
const TRIPLE_SHOT_ADDED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xfe, 0, 24, 0];
const TRIPLE_SHOT_REMOVED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xff, 0, 24, 0];
const TRIPLE_SHOT_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 24, 0];

/// The packets of one entry up to the skill list, and the list.
struct Entry {
    before_inventory: Vec<Packet>,
    inventory: Packet,
    list: Packet,
}

async fn enter(player: &mut Player, name: &str) -> Entry {
    player.select(name).await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[2..4], &[0xf3, 3]);
    let mut before_inventory = Vec::new();
    let inventory = loop {
        let packet = player.client.receive().await;
        if packet.as_bytes()[0] == 0xc4 {
            break packet;
        }
        before_inventory.push(packet);
    };
    let list = player.client.receive().await;
    Entry {
        before_inventory,
        inventory,
        list,
    }
}

async fn created(pool: &PgPool, label: &str, class: u8) -> (Running, Player) {
    account(pool, "Player").await;
    let running = start(pool, label, "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    create(&mut player.client, b"Tester", class, 1).await;
    (running, player)
}

async fn saved_skills(pool: &PgPool) -> Vec<(i16, i16)> {
    sqlx::query_as("SELECT position, skill_number FROM character_skills ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_new_dark_wizard_knows_energy_ball(pool: PgPool) {
    let (_running, mut player) = created(&pool, "new-wizard-skill", DARK_WIZARD).await;
    assert_eq!(saved_skills(&pool).await, [(0, 17)]);

    let entry = enter(&mut player, "Tester").await;

    assert!(entry.before_inventory.is_empty());
    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
}

#[sqlx::test]
async fn a_new_dark_knight_has_an_empty_list(pool: PgPool) {
    let (_running, mut player) = created(&pool, "new-knight-skill", DARK_KNIGHT).await;

    let entry = enter(&mut player, "Tester").await;

    assert!(entry.before_inventory.is_empty());
    assert_eq!(entry.list.as_bytes(), EMPTY_LIST);
    assert_eq!(saved_skills(&pool).await, []);
}

#[sqlx::test]
async fn an_old_dark_wizard_recovers_energy_ball(pool: PgPool) {
    let (_running, mut player) = created(&pool, "old-wizard-skill", DARK_WIZARD).await;
    sqlx::query("DELETE FROM character_skills")
        .execute(&pool)
        .await
        .unwrap();

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
    assert_eq!(saved_skills(&pool).await, [(0, 17)]);
}

/// A new elf whose Short Bow has the skill option.
async fn elf_with_triple_shot(pool: &PgPool, label: &str) -> (Running, Player) {
    let (running, player) = created(pool, label, FAIRY_ELF).await;
    sqlx::query(
        "INSERT INTO item_options (item_id, definition, rank)
         SELECT id, 'skill', 1 FROM items WHERE definition = 'short_bow'",
    )
    .execute(pool)
    .await
    .unwrap();
    (running, player)
}

#[sqlx::test]
async fn a_weapon_skill_is_announced_before_the_inventory_and_listed_after_it(pool: PgPool) {
    let (running, mut player) = elf_with_triple_shot(&pool, "bow-skill-entry").await;

    let entry = enter(&mut player, "Tester").await;
    assert_eq!(entry.before_inventory.len(), 1);
    assert_eq!(entry.before_inventory[0].as_bytes(), TRIPLE_SHOT_ADDED);
    assert_eq!(entry.list.as_bytes(), TRIPLE_SHOT_LIST);
    assert_eq!(saved_skills(&pool).await, []);

    drop(player);
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;
    assert_eq!(entry.before_inventory[0].as_bytes(), TRIPLE_SHOT_ADDED);
    assert_eq!(entry.list.as_bytes(), TRIPLE_SHOT_LIST);
}

async fn next_skill_packet(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive_within(Duration::from_secs(5)).await;
        if packet.as_bytes()[2..4] == [0xf3, 0x11] {
            return packet.as_bytes().to_vec();
        }
    }
}

#[sqlx::test]
async fn taking_off_a_weapon_removes_its_skill_and_putting_it_on_gives_it_back(pool: PgPool) {
    let (_running, mut player) = elf_with_triple_shot(&pool, "bow-skill-swap").await;
    let entry = enter(&mut player, "Tester").await;
    // Entries are a slot byte and seven item bytes; the bow is the second.
    let bow: [u8; 7] = entry.inventory.as_bytes()[15..22].try_into().unwrap();

    request(&mut player.client, 1, 12, bow).await;
    assert_eq!(next_skill_packet(&mut player).await, TRIPLE_SHOT_REMOVED);

    request(&mut player.client, 12, 1, bow).await;
    assert_eq!(next_skill_packet(&mut player).await, TRIPLE_SHOT_ADDED);
    assert_eq!(saved_skills(&pool).await, []);
}

#[sqlx::test]
async fn an_unknown_saved_skill_stops_the_start(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "INSERT INTO character_skills (character_id, skill_number, position) SELECT id, 200, 0 FROM characters",
    )
    .execute(&pool)
    .await
    .unwrap();

    let mut world = spawn("unknown-saved-skill", Some(&url_of(&pool)), config_text);

    assert!(!wait_for_exit(&mut world).success());
    let error = read_stderr(&mut world);
    assert!(error.contains("skill") && error.contains("200"), "{error}");
}

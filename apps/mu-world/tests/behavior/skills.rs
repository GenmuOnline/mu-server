use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;

use crate::attack::still_monster;
use crate::characters::{Generation, create};
use crate::inventory::request;
use crate::login::{log_text, start};
use crate::monsters::quiet_population;
use crate::program::{Running, read_stderr, spawn, type_into, wait_for_exit};
use crate::support::{account, config_text, database_of, url_of};
use crate::world::{OPEN_CELL, Player, seed};

const DARK_WIZARD: u8 = 0;
const DARK_KNIGHT: u8 = 1;
const FAIRY_ELF: u8 = 2;
const MAGIC_GLADIATOR: u8 = 3;
const DARK_LORD: u8 = 4;

const SKILLS: &str = include_str!("../../../../generations/season-1/content/skills.toml");
const ITEMS: &str = include_str!("../../../../generations/season-1/content/items.toml");

const ENERGY_BALL_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 17, 1];
const EMPTY_LIST: [u8; 5] = [0xc1, 5, 0xf3, 0x11, 0];
const TRIPLE_SHOT_ADDED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xfe, 0, 24, 0];
const TRIPLE_SHOT_REMOVED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xff, 0, 24, 0];
const TRIPLE_SHOT_LIST: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 1, 0, 24, 0];

/// The packets of one entry up to the skill list, and the list.
struct Entry {
    before_entry: Vec<Packet>,
    world: Packet,
    inventory: Packet,
    list: Packet,
}

async fn enter(player: &mut Player, name: &str) -> Entry {
    player.select(name).await;
    let mut before_entry = Vec::new();
    let world = loop {
        let packet = player.client.receive().await;
        if packet.as_bytes()[2..4] == [0xf3, 3] {
            break packet;
        }
        before_entry.push(packet);
    };
    let inventory = player.client.receive().await;
    assert_eq!(&inventory.as_bytes()[3..5], &[0xf3, 0x10]);
    let list = player.client.receive().await;
    Entry {
        before_entry,
        world,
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

// A killed world keeps its number taken until its row goes quiet.
fn stop(running: &mut Running) {
    type_into(running, "quit\n");
    assert!(wait_for_exit(running).success());
}

async fn saved_skills(pool: &PgPool) -> Vec<(i16, String)> {
    sqlx::query_as("SELECT position, skill_key FROM character_skills ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_new_dark_wizard_knows_energy_ball(pool: PgPool) {
    let (_running, mut player) = created(&pool, "new-wizard-skill", DARK_WIZARD).await;
    assert_eq!(saved_skills(&pool).await, [(0, "energy_ball".to_owned())]);

    let entry = enter(&mut player, "Tester").await;

    assert!(entry.before_entry.is_empty());
    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
}

#[sqlx::test]
async fn a_new_dark_knight_has_an_empty_list(pool: PgPool) {
    let (_running, mut player) = created(&pool, "new-knight-skill", DARK_KNIGHT).await;

    let entry = enter(&mut player, "Tester").await;

    assert!(entry.before_entry.is_empty());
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
    assert_eq!(saved_skills(&pool).await, [(0, "energy_ball".to_owned())]);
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
async fn a_weapon_skill_is_announced_before_the_entry_and_listed_after_the_inventory(pool: PgPool) {
    let (running, mut player) = elf_with_triple_shot(&pool, "bow-skill-entry").await;

    let entry = enter(&mut player, "Tester").await;
    assert_eq!(entry.before_entry.len(), 1);
    assert_eq!(entry.before_entry[0].as_bytes(), TRIPLE_SHOT_ADDED);
    assert_eq!(entry.list.as_bytes(), TRIPLE_SHOT_LIST);
    assert_eq!(saved_skills(&pool).await, []);

    drop(player);
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;
    assert_eq!(entry.before_entry.len(), 1);
    assert_eq!(entry.before_entry[0].as_bytes(), TRIPLE_SHOT_ADDED);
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

async fn save_skill(pool: &PgPool, key: &str, position: i16, level: i16) {
    sqlx::query(
        "INSERT INTO character_skills (character_id, skill_key, position, level)
         SELECT id, $1, $2, $3 FROM characters",
    )
    .bind(key)
    .bind(position)
    .bind(level)
    .execute(pool)
    .await
    .unwrap();
}

/// The diagnostic of a start refused over one saved skill, which must register nothing.
async fn refused_start(pool: &PgPool, label: &str, key: &str, position: i16) -> String {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    save_skill(pool, key, position, 0).await;

    let mut world = spawn(label, Some(&url_of(pool)), config_text);

    assert!(!wait_for_exit(&mut world).success());
    let layouts: i64 = sqlx::query_scalar("SELECT count(*) FROM inventory_catalog_layouts")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(layouts, 0, "a refused start registered items");
    read_stderr(&mut world)
}

async fn row_of(pool: &PgPool, key: &str, position: i16) -> String {
    let id: i64 = sqlx::query_scalar("SELECT id FROM characters")
        .fetch_one(pool)
        .await
        .unwrap();
    format!("character {id} holds skill {key} in place {position}")
}

#[sqlx::test]
async fn an_unknown_saved_skill_stops_the_start(pool: PgPool) {
    let error = refused_start(&pool, "unknown-saved-skill", "no_such_skill", 0).await;
    let row = row_of(&pool, "no_such_skill", 0).await;
    assert!(error.contains("character_skills") && error.contains(&row), "{error}");
}

#[sqlx::test]
async fn a_saved_skill_beyond_the_places_stops_the_start(pool: PgPool) {
    let error = refused_start(&pool, "misplaced-saved-skill", "energy_ball", 20).await;
    let row = row_of(&pool, "energy_ball", 20).await;
    assert!(error.contains("character_skills") && error.contains(&row), "{error}");
}

// Retiring the scroll of a skill must not stop the worlds where someone already learned it.
#[sqlx::test]
async fn a_saved_skill_that_only_equipment_gives_now_is_kept_and_listed(pool: PgPool) {
    let (mut running, player) = created(&pool, "before-equipment-saved", FAIRY_ELF).await;
    drop(player);
    stop(&mut running);
    save_skill(&pool, "triple_shot", 0, 0).await;

    let running = start(&pool, "after-equipment-saved", "", |config| config).await;
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;

    assert!(entry.before_entry.is_empty());
    assert_eq!(entry.list.as_bytes(), TRIPLE_SHOT_LIST);
    assert_eq!(saved_skills(&pool).await, [(0, "triple_shot".to_owned())]);
}

#[sqlx::test]
async fn an_unknown_skill_saved_after_the_start_is_hidden_and_keeps_its_row(pool: PgPool) {
    let (_running, mut player) = created(&pool, "late-unknown-skill", DARK_WIZARD).await;
    // Another world with a newer catalog taught it while this one runs.
    save_skill(&pool, "no_such_skill", 1, 0).await;

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
    assert_eq!(
        saved_skills(&pool).await,
        [(0, "energy_ball".to_owned()), (1, "no_such_skill".to_owned())]
    );
}

#[sqlx::test]
async fn a_skill_taken_from_a_class_keeps_its_place_and_returns_with_the_class(pool: PgPool) {
    let without_lords = Generation::copy("fire-ball-without-lords");
    without_lords.write(
        "content/skills.toml",
        &SKILLS.replace(
            r#"["dark_wizard", "magic_gladiator", "dark_lord"]"#,
            r#"["dark_wizard", "magic_gladiator"]"#,
        ),
    );
    account(&pool, "Player").await;
    let mut running = start(&pool, "class-without-skill", "", |config| without_lords.apply(config)).await;
    let mut player = Player::login(&running, "Player", false).await;
    create(&mut player.client, b"Tester", DARK_KNIGHT, 1).await;
    sqlx::query("UPDATE characters SET class = 'dark_lord'")
        .execute(&pool)
        .await
        .unwrap();
    save_skill(&pool, "fire_ball", 0, 0).await;

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), EMPTY_LIST);
    assert_eq!(saved_skills(&pool).await, [(0, "fire_ball".to_owned())]);

    drop(player);
    stop(&mut running);
    let running = start(&pool, "class-with-skill-again", "", |config| config).await;
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;

    assert_eq!(entry.list.as_bytes(), [0xc1, 8, 0xf3, 0x11, 1, 0, 4, 4]);
}

// MG may use Energy Ball, but only the Dark Wizard is born with it.
#[sqlx::test]
async fn a_magic_gladiator_sees_a_saved_energy_ball(pool: PgPool) {
    let (_running, mut player) = created(&pool, "gladiator-energy-ball", DARK_KNIGHT).await;
    sqlx::query("UPDATE characters SET class = 'magic_gladiator'")
        .execute(&pool)
        .await
        .unwrap();
    save_skill(&pool, "energy_ball", 0, 0).await;

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
}

#[sqlx::test]
async fn a_row_the_book_cannot_hold_does_not_keep_its_owner_out(pool: PgPool) {
    let (_running, mut player) = created(&pool, "late-misplaced-skill", DARK_WIZARD).await;
    // Written while the world runs, after the start checked the table.
    sqlx::query("UPDATE character_skills SET position = 20, level = 1")
        .execute(&pool)
        .await
        .unwrap();

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), EMPTY_LIST);
    assert_eq!(saved_skills(&pool).await, [(20, "energy_ball".to_owned())]);
}

#[sqlx::test]
async fn a_returning_wizard_gets_the_same_list(pool: PgPool) {
    let (running, mut player) = created(&pool, "returning-wizard", DARK_WIZARD).await;
    enter(&mut player, "Tester").await;
    drop(player);

    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;

    assert!(entry.before_entry.is_empty());
    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
}

/// Strong enough for one blow, beside the monster and with something in the backpack.
async fn place_with_a_kris(pool: &PgPool) {
    let [x, y] = OPEN_CELL;
    sqlx::query(
        "UPDATE characters SET strength = 2000, agility = 2000, map_number = 0, position_x = $1, position_y = $2",
    )
    .bind(i16::from(x))
    .bind(i16::from(y))
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// A world with one still Budge Dragon and a new Dark Wizard placed beside it.
async fn world_with_a_wizard_and_a_monster(pool: &PgPool) -> (Running, Player) {
    account(pool, "Player").await;
    quiet_population(&database_of(pool).await).await;
    still_monster(pool).await;
    let running = start(pool, "wizard-level", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    create(&mut player.client, b"Tester", DARK_WIZARD, 1).await;
    place_with_a_kris(pool).await;
    (running, player)
}

/// The same wizard, already entered.
async fn wizard_beside_a_monster(pool: &PgPool) -> (Running, Player, Entry) {
    let (running, mut player) = world_with_a_wizard_and_a_monster(pool).await;
    let entry = enter(&mut player, "Tester").await;
    // One carried item, so that an inventory lost on return cannot look the same.
    assert_eq!(entry.inventory.as_bytes()[5], 1);
    (running, player, entry)
}

/// Swings at the first monster in view until its experience arrives.
async fn kill_the_monster(player: &mut Player) {
    let [high, low] = loop {
        let packet = player.client.receive().await;
        if packet.code() == 0x13 {
            break [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    };
    let swing = || Packet::short(0xd7, &[high, low, 0x78, 3]).unwrap();
    player
        .client
        .send_sequence([swing(), swing(), swing(), swing(), swing()])
        .await;
    while player.client.receive_within(Duration::from_secs(5)).await.code() != 0x16 {}
}

fn expect_risen_wizard(entry: &Entry, inventory: &Packet) {
    let world = EnterWorld::read(&entry.world).unwrap().unwrap();
    assert_eq!(
        (world.experience, world.next_level_experience, world.points_to_assign),
        (100, 440, 5)
    );
    assert!(entry.before_entry.is_empty(), "{:?}", entry.before_entry);
    assert_eq!(entry.inventory.as_bytes(), inventory.as_bytes());
    assert_eq!(entry.list.as_bytes(), ENERGY_BALL_LIST);
}

#[sqlx::test]
async fn a_wizard_who_rose_a_level_returns_with_the_progress_the_inventory_and_the_list(pool: PgPool) {
    let (mut running, mut player, first) = wizard_beside_a_monster(&pool).await;
    kill_the_monster(&mut player).await;
    drop(player);

    // The first return finds the character still in the world.
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;
    expect_risen_wizard(&entry, &first.inventory);
    drop(returning);

    // After a restart everything comes from the database.
    stop(&mut running);
    let running = start(&pool, "wizard-level-restart", "", |config| config).await;
    let mut restarted = Player::login(&running, "Player", false).await;
    let entry = enter(&mut restarted, "Tester").await;
    expect_risen_wizard(&entry, &first.inventory);
    assert_eq!(saved_skills(&pool).await, [(0, "energy_ball".to_owned())]);
}

#[sqlx::test]
async fn new_elves_gladiators_and_lords_are_born_without_skills(pool: PgPool) {
    let (_running, mut player) = created(&pool, "born-without-skills", FAIRY_ELF).await;
    sqlx::query("UPDATE characters SET level = 400")
        .execute(&pool)
        .await
        .unwrap();
    create(&mut player.client, b"Gladiator", MAGIC_GLADIATOR, 1).await;
    create(&mut player.client, b"Lord", DARK_LORD, 1).await;
    assert_eq!(saved_skills(&pool).await, []);

    let entry = enter(&mut player, "Tester").await;

    assert!(entry.before_entry.is_empty());
    assert_eq!(entry.list.as_bytes(), EMPTY_LIST);
}

// MyDll lets a Dark Lord keep Fire Ball, though no scroll teaches it to that class.
#[sqlx::test]
async fn a_dark_lord_sees_a_saved_fire_ball(pool: PgPool) {
    let (_running, mut player) = created(&pool, "lord-fire-ball", DARK_KNIGHT).await;
    sqlx::query("UPDATE characters SET class = 'dark_lord'")
        .execute(&pool)
        .await
        .unwrap();
    save_skill(&pool, "fire_ball", 0, 0).await;

    let entry = enter(&mut player, "Tester").await;

    assert_eq!(entry.list.as_bytes(), [0xc1, 8, 0xf3, 0x11, 1, 0, 4, 4]);
}

#[sqlx::test]
async fn a_saved_skill_survives_a_new_client_number(pool: PgPool) {
    let (mut running, mut player) = created(&pool, "before-renumbering", DARK_WIZARD).await;
    enter(&mut player, "Tester").await;
    drop(player);
    stop(&mut running);
    // A place and level no recovery would pick, so a row written again cannot pass.
    let moved = sqlx::query("UPDATE character_skills SET position = 7, level = 13 WHERE skill_key = 'energy_ball'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(moved.rows_affected(), 1);

    let generation = Generation::copy("renumbered-skill");
    generation.write("content/skills.toml", &SKILLS.replace("number = 17 ", "number = 90 "));
    let running = start(&pool, "after-renumbering", "", |config| generation.apply(config)).await;
    let mut returning = Player::login(&running, "Player", false).await;
    let entry = enter(&mut returning, "Tester").await;

    // The last byte carries the level above the number's low three bits.
    assert_eq!(entry.list.as_bytes(), [0xc1, 8, 0xf3, 0x11, 1, 7, 90, 0x6a]);
    let saved: Vec<(i16, String, i16)> = sqlx::query_as("SELECT position, skill_key, level FROM character_skills")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(saved, [(7, "energy_ball".to_owned(), 13)]);
}

pub(crate) fn items_without_the_scroll() -> String {
    let start = ITEMS.find("[[item]]\nkey = \"scroll_of_fire_ball\"").unwrap();
    let rest = &ITEMS[start + 1..];
    let end = rest.find("[[item]]").map_or(ITEMS.len(), |next| start + 1 + next);
    format!("{}{}", &ITEMS[..start], &ITEMS[end..])
}

// No item of season 1 gives these yet: the weapons and the orb of the client table are not in the catalog.
const WAITING_FOR_THEIR_ITEM: [&str; 38] = [
    "aqua_beam",
    "cometfall",
    "cyclone",
    "death_stab",
    "decay",
    "defense",
    "electric_spike",
    "evil_spirit",
    "falling_slash",
    "fire_slash",
    "flame",
    "greater_damage",
    "greater_defense",
    "greater_fortitude",
    "heal",
    "hellfire",
    "ice_arrow",
    "ice_storm",
    "increase_critical_damage",
    "inferno",
    "lunge",
    "nova",
    "penetration",
    "power_slash",
    "rageful_blow",
    "slash",
    "soul_barrier",
    "summon_assassin",
    "summon_bali",
    "summon_dark_knight",
    "summon_elite_yeti",
    "summon_goblin",
    "summon_soldier",
    "summon_stone_golem",
    "teleport",
    "twister",
    "twisting_slash",
    "uppercut",
];

/// The skills that are still waiting for their item, and these besides, in key order.
fn waiting_and(others: &[&str]) -> Vec<String> {
    let mut keys: Vec<String> = WAITING_FOR_THEIR_ITEM
        .iter()
        .chain(others)
        .map(|&key| key.to_owned())
        .collect();
    keys.sort_unstable();
    keys
}

/// The skills a world that loads these files warns about having no source, in key order.
async fn unobtainable_warnings(pool: &PgPool, label: &str, (skills, items): (&str, &str)) -> Vec<String> {
    let generation = Generation::copy(label);
    generation.write("content/skills.toml", skills);
    generation.write("content/items.toml", items);
    let mut running = start(pool, label, "[log]\ndirectory = \"logs\"", |config| {
        generation.apply(config)
    })
    .await;
    stop(&mut running);
    let mut keys: Vec<String> = log_text(&running)
        .lines()
        .filter(|line| line.contains("WARN") && line.contains("nothing gives"))
        .filter_map(|line| line.split_once(r#""skill":""#)?.1.split('"').next())
        .map(str::to_owned)
        .collect();
    keys.sort_unstable();
    keys
}

// Fire Ball comes from its scroll, Energy Ball from the class and Triple Shot from the bows.
#[sqlx::test]
async fn the_start_does_not_warn_about_a_skill_an_item_teaches(pool: PgPool) {
    let warnings = unobtainable_warnings(&pool, "every-skill-has-a-source", (SKILLS, ITEMS)).await;

    assert_eq!(warnings, waiting_and(&[]));
}

#[sqlx::test]
async fn the_start_warns_about_a_skill_nothing_gives(pool: PgPool) {
    let items = items_without_the_scroll();

    let warnings = unobtainable_warnings(&pool, "unobtainable-skill", (SKILLS, &items)).await;

    assert_eq!(warnings, waiting_and(&["fire_ball"]));
}

#[sqlx::test]
async fn the_start_warns_about_a_skill_no_wearer_of_its_item_can_hold(pool: PgPool) {
    let skills = SKILLS.replace(r#"["fairy_elf"]"#, r#"["dark_knight"]"#);

    let warnings = unobtainable_warnings(&pool, "bow-for-another-class", (&skills, ITEMS)).await;

    assert_eq!(warnings, waiting_and(&["triple_shot"]));
}

// Nobody is promoted yet, but the bow's class is the one that will be.
#[sqlx::test]
async fn the_start_does_not_warn_about_an_evolution_of_its_items_class(pool: PgPool) {
    let skills = SKILLS.replace(r#"["fairy_elf"]"#, r#"["muse_elf"]"#);

    let warnings = unobtainable_warnings(&pool, "bow-for-the-evolution", (&skills, ITEMS)).await;

    assert_eq!(warnings, waiting_and(&[]));
}

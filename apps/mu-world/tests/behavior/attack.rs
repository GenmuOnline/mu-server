//! A basic attack from the client's packet to what the attacker and the others receive.

use std::time::Duration;

use protocol::Packet;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::inventory::request;
use crate::login::{greet, start};
use crate::program::Running;
use crate::support::{Client, WAIT, database_of};
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
const ACTION: u8 = 0x78;
const EAST: u8 = 3;

/// One Budge Dragon that never wanders, one cell east of the knight.
pub(crate) async fn still_monster(pool: &PgPool) {
    still_monsters(pool, 1).await;
}

/// Budge Dragons that never wander, all on the same cell.
pub(crate) async fn still_monsters(pool: &PgPool, count: u32) {
    let database = database_of(pool).await;
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    let monsters = regex::Regex::new(r#""move_range": ?\d+"#)
        .unwrap()
        .replace_all(&catalog.monsters, r#""move_range": 0"#)
        .into_owned();
    let monsters = regex::Regex::new(r#""attribute": ?\d+"#)
        .unwrap()
        .replace_all(&monsters, r#""attribute": 0"#);
    let rows = r#"[{"id":"still","monster":"budge_dragon","map":0,"distance":5,"start":[179,116],"end":[179,116],"facing":254,"count":COUNT}]"#.replace("COUNT", &count.to_string());
    let published = database
        .publish_population("season-1", catalog.revision, &monsters, &rows)
        .await
        .unwrap();
    assert_eq!(published, Some(catalog.revision + 1));
}

struct Fight {
    running: Running,
    knight: Player,
    watcher: Player,
    monster: [u8; 2],
}

/// Skips what entering shows until a packet with `code` arrives.
pub(crate) async fn next(client: &mut Client, code: u8) -> Packet {
    loop {
        let packet = client.receive().await;
        if packet.code() == code {
            return packet;
        }
    }
}

/// Reads the appearance of the monster and of the other player, in either order.
pub(crate) async fn arrivals(client: &mut Client) -> [u8; 2] {
    let mut monster = None;
    let mut player = false;
    while monster.is_none() || !player {
        let packet = client.receive().await;
        match packet.code() {
            0x13 => monster = Some([packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]]),
            0x12 => player = true,
            _ => {}
        }
    }
    monster.unwrap()
}

async fn fight(pool: &PgPool, label: &str, obfuscated: bool) -> Fight {
    fight_in(pool, label, obfuscated, |config| {
        if obfuscated {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await
}

async fn seed_fight(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    still_monster(pool).await;
}

async fn fight_in(pool: &PgPool, label: &str, obfuscated: bool, amend: impl FnOnce(String) -> String) -> Fight {
    seed_fight(pool).await;
    let running = start(pool, label, "", amend).await;
    let mut knight = Player::login(&running, "Player", obfuscated).await;
    let mut watcher = Player::login(&running, "Second", obfuscated).await;
    knight.enter("Knight", OPEN_CELL).await;
    watcher.enter("Watcher", WATCHER_CELL).await;
    let monster = arrivals(&mut knight.client).await;
    arrivals(&mut watcher.client).await;
    Fight {
        running,
        knight,
        watcher,
        monster,
    }
}

pub(crate) fn attack(opcode: u8, [high, low]: [u8; 2], action: u8, facing: u8) -> Packet {
    Packet::short(opcode, &[high, low, action, facing]).unwrap()
}

/// The damage is rolled by the world, so only the addressee and the shape are fixed.
fn assert_result(packet: &Packet, [high, low]: [u8; 2]) {
    assert_eq!(packet.as_bytes().len(), 8);
    assert_eq!(&packet.as_bytes()[..5], &[0xc1, 8, 0xd7, high, low]);
}

fn swing_of([high, low]: [u8; 2]) -> [u8; 7] {
    [0xc1, 7, 0x18, high, low, EAST, ACTION]
}

#[sqlx::test]
async fn an_attack_answers_the_attacker_and_shows_the_swing_to_others(pool: PgPool) {
    let mut fight = fight(&pool, "attack", false).await;
    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;

    assert_result(&fight.knight.client.receive().await, fight.monster);
    assert_eq!(
        fight.watcher.client.receive().await.as_bytes(),
        swing_of(fight.knight.key)
    );
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn an_attack_of_the_original_client_arrives_as_a4(pool: PgPool) {
    let mut fight = fight(&pool, "attack-original-transport", true).await;
    fight
        .knight
        .client
        .send(attack(0xa4, fight.monster, ACTION, EAST))
        .await;

    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn another_player_takes_no_damage_when_pvp_is_off(pool: PgPool) {
    let mut fight = fight(&pool, "attack-a-player", false).await;
    fight
        .knight
        .client
        .send(attack(0xd7, fight.watcher.key, ACTION, EAST))
        .await;
    assert_eq!(
        fight.watcher.client.receive().await.as_bytes(),
        swing_of(fight.knight.key)
    );
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn a_number_naming_nothing_is_ignored(pool: PgPool) {
    let mut fight = fight(&pool, "attack-nothing", false).await;
    fight.knight.client.send(attack(0xd7, [0x0f, 0xff], ACTION, EAST)).await;
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn a_gate_or_teleport_request_that_moves_nobody_leaves_the_fight_going(pool: PgPool) {
    let mut fight = fight(&pool, "attack-after-teleport", false).await;
    // A gate, and a teleport of a knight who knows no such skill.
    for request in [[0x11, 0, 0], [0, 180, 116]] {
        let packet = Packet::encrypted_short(0x1c, &request).unwrap();
        fight.knight.client.send(packet).await;
    }
    assert_eq!(fight.knight.client.receive().await.code(), 0x1c);
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_result(&fight.knight.client.receive().await, fight.monster);
}

#[sqlx::test]
async fn a_teleport_request_of_the_wrong_length_closes_its_connection(pool: PgPool) {
    let mut fight = fight(&pool, "short-teleport", false).await;
    let packet = Packet::encrypted_short(0x1c, &[0x11]).unwrap();
    fight.knight.client.send(packet).await;

    fight.knight.client.expect_closed_after_traffic(WAIT).await;
}

#[sqlx::test]
async fn an_unsupported_attack_action_is_ignored(pool: PgPool) {
    let mut fight = fight(&pool, "attack-action", false).await;
    fight.knight.client.send(attack(0xd7, fight.monster, 0x93, EAST)).await;
    fight.watcher.client.expect_silence(Duration::from_millis(150)).await;

    fight
        .knight
        .client
        .send(attack(0xd7, fight.monster, ACTION, EAST))
        .await;
    assert_eq!(
        fight.watcher.client.receive().await.as_bytes(),
        swing_of(fight.knight.key)
    );
}

#[sqlx::test]
async fn an_invalid_attack_direction_closes_only_its_connection(pool: PgPool) {
    let mut fight = fight(&pool, "attack-direction", false).await;
    fight.knight.client.send(attack(0xd7, fight.monster, ACTION, 8)).await;

    fight.knight.client.expect_closed_after_traffic(WAIT).await;
    fight
        .watcher
        .client
        .expect_no_opcode(0x18, Duration::from_millis(150))
        .await;
}

#[sqlx::test]
async fn an_attack_after_walking_in_the_same_breath_follows_the_walk(pool: PgPool) {
    let mut fight = fight(&pool, "attack-after-walk", false).await;
    fight
        .knight
        .client
        .send_sequence([
            Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x71, 0x30]).unwrap(),
            attack(0xd7, fight.monster, ACTION, EAST),
        ])
        .await;

    // Skipping to the walk would lose a swing shown before it.
    next(&mut fight.watcher.client, 0xd3).await;
    assert_eq!(
        next(&mut fight.watcher.client, 0x18).await.as_bytes(),
        swing_of(fight.knight.key)
    );
}

#[sqlx::test]
async fn a_returning_player_attacks_with_the_retained_character(pool: PgPool) {
    let fight = fight(&pool, "attack-after-return", false).await;
    let monster = fight.monster;
    drop(fight.knight);

    let mut returned = Player::login(&fight.running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    arrivals(&mut returned.client).await;
    returned.client.send(attack(0xd7, monster, ACTION, EAST)).await;

    assert_result(&returned.client.receive().await, monster);
}

#[sqlx::test]
async fn an_attack_before_choosing_a_character_closes_the_connection(pool: PgPool) {
    let running = start(&pool, "attack-before-login", "", |config| config).await;
    let mut client = greet(&running).await;
    client.send(attack(0xd7, [0, 5], ACTION, EAST)).await;
    client.expect_closed(WAIT).await;
}

#[sqlx::test]
async fn a_limiting_world_drops_the_third_swing_even_after_returning(pool: PgPool) {
    // A minute per swing, so that nothing is earned while the test runs.
    let settings = std::env::temp_dir().join(format!("mu-attack-limit-{}.toml", std::process::id()));
    std::fs::write(
        &settings,
        format!(
            "[attack_speed]\nmode = 'limit'\nbase_interval_milliseconds = 60000\n{}",
            crate::support::DELAYED_RESOURCES
        ),
    )
    .unwrap();
    let mut fight = fight_in(&pool, "attack-limit", false, |config| {
        config.replace(
            "[world]\n",
            &format!("[world]\ncontent_settings = '{}'\n", settings.display()),
        )
    })
    .await;
    for _ in 0..3 {
        let swing = attack(0xd7, fight.monster, ACTION, EAST);
        fight.knight.client.send(swing).await;
    }
    for _ in 0..2 {
        assert_result(&fight.knight.client.receive().await, fight.monster);
    }
    fight.knight.client.expect_silence(Duration::from_millis(150)).await;

    drop(fight.knight);
    let mut returned = Player::login(&fight.running, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
    arrivals(&mut returned.client).await;
    returned.client.send(attack(0xd7, fight.monster, ACTION, EAST)).await;
    returned.client.expect_silence(Duration::from_millis(150)).await;
}

/// A generation where any damaging blow costs the weapon one unit of durability.
fn brittle_weapons(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/content/wear.toml");
    let brittle = shipped.replacen("normal_weapon_limit = 564", "normal_weapon_limit = 0", 1);
    generation.write("content/wear.toml", &brittle);
    generation
}

#[sqlx::test]
async fn a_damaging_blow_wears_the_axe_and_moving_it_saves_the_wear(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    still_monster(&pool).await;
    let generation = brittle_weapons("weapon-wear");
    let running = start(&pool, "weapon-wear", "", |config| generation.apply(config)).await;
    let mut knight = Player::login(&running, "Player", false).await;
    knight.select("Knight").await;
    assert_eq!(knight.client.receive().await.code(), 0xf3);
    let inventory = knight.client.receive().await;
    knight.client.expect_empty_skill_list().await;
    let axe: [u8; 7] = inventory.as_bytes()[7..14].try_into().unwrap();
    let monster = loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0x13 {
            break [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    };

    // Several swings, so that at least one connects.
    let swing = || attack(0xd7, monster, ACTION, EAST);
    knight
        .client
        .send_sequence([swing(), swing(), swing(), swing(), swing()])
        .await;
    let first = next(&mut knight.client, 0x2a).await;
    assert_eq!(first.as_bytes(), [0xc1, 6, 0x2a, 0, 17, 0]);

    request(&mut knight.client, 0, 12, axe).await;
    let mut seen = 17;
    loop {
        let packet = knight.client.receive().await;
        match packet.code() {
            0x2a => seen = i32::from(packet.as_bytes()[4]),
            0x24 => break,
            _ => {}
        }
    }
    let stored: i32 = sqlx::query_scalar("SELECT durability::int4 FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(stored, seen);
}

/// A Budge Dragon beside the knight that strikes often, rarely misses and always rolls ten.
async fn tireless_monster(pool: &PgPool) {
    still_monster(pool).await;
    let database = database_of(pool).await;
    let catalog = database.population("season-1", None).await.unwrap().unwrap();
    let mut monsters = catalog.monsters.clone();
    for (field, value) in [
        (r#""attribute": ?\d+"#, r#""attribute":2"#),
        (r#""damage": ?\[[^\]]*\]"#, r#""damage":[10,10]"#),
        (r#""accuracy": ?\d+"#, r#""accuracy":1000"#),
        (r#""attack_milliseconds": ?\d+"#, r#""attack_milliseconds":200"#),
    ] {
        let field = regex::Regex::new(field).unwrap();
        monsters = field.replace_all(&monsters, value).into_owned();
    }
    let published = database
        .publish_population("season-1", catalog.revision, &monsters, &catalog.rows)
        .await
        .unwrap();
    assert_eq!(published, Some(catalog.revision + 1));
}

#[sqlx::test]
async fn blows_that_take_no_life_leave_the_armor_alone(pool: PgPool) {
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    // Sixty agility and the small shield give ten defense, exactly the monster's roll.
    sqlx::query("UPDATE characters SET strength = 100, agility = 60 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 1, 'small_shield', 0, 22 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    tireless_monster(&pool).await;
    let generation = Generation::copy("harmless-blows");
    let shipped = include_str!("../../../../generations/season-1/content/wear.toml");
    generation.write(
        "content/wear.toml",
        &shipped.replacen("armor_limit = 69", "armor_limit = 0", 1),
    );
    let running = start(&pool, "harmless-blows", "", |config| generation.apply(config)).await;
    let mut knight = Player::login(&running, "Player", false).await;
    knight.select("Knight").await;

    // Count only connected blows followed by the unchanged life notice.
    let mut blows = 0;
    let mut connected = false;
    while blows < 30 {
        let packet = knight.client.receive().await;
        assert_ne!(packet.code(), 0x2a, "a harmless blow wore the shield");
        if packet.code() == 0xd7 {
            assert_eq!(&packet.as_bytes()[3..7], &[knight.key[0], knight.key[1], 0, 0]);
            connected = packet.as_bytes()[7] == 0;
        }
        if packet.code() == 0x26 && packet.as_bytes()[3] == 0xff {
            assert_eq!(packet.as_bytes(), [0xc1, 7, 0x26, 0xff, 0, 110, 0]);
            blows += u8::from(connected);
            connected = false;
        }
    }
    knight.client.expect_no_opcode(0x2a, Duration::from_millis(550)).await;
}

#[sqlx::test]
async fn a_positive_player_blow_can_wear_the_victims_shield(pool: PgPool) {
    let generation = Generation::copy("pvp-shield-wear");
    pvp_shield(&pool, &generation).await;
    let running = start(&pool, "pvp-shield-wear", "", |config| {
        generation.apply(config.replace("pvp = false", "pvp = true"))
    })
    .await;
    let mut attacker = Player::login(&running, "Player", false).await;
    let mut victim = Player::login(&running, "Second", false).await;
    attacker.enter("Knight", OPEN_CELL).await;
    victim.select("Watcher").await;
    arrivals(&mut attacker.client).await;
    arrivals(&mut victim.client).await;

    for _ in 0..64 {
        attacker.client.send(attack(0xd7, victim.key, ACTION, EAST)).await;
        loop {
            let packet = victim.client.receive().await;
            match packet.code() {
                0x2a => {
                    assert_eq!(packet.as_bytes(), [0xc1, 6, 0x2a, 1, 21, 0]);
                    return;
                }
                0x26 if packet.as_bytes()[3] == 0xff => break,
                _ => {}
            }
        }
    }
    panic!("64 damaging blows left the shield unworn");
}

async fn pvp_shield(pool: &PgPool, generation: &Generation) {
    seed_fight(pool).await;
    sqlx::query("UPDATE characters SET level = 6, agility = 0, strength = 140, vitality = 1000, current_health = 3000")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', 1, 'small_shield', 0, 22 FROM characters WHERE name = 'Watcher'",
    )
    .execute(pool)
    .await
    .unwrap();
    let items = include_str!("../../../../generations/season-1/content/items.toml");
    let (before, shield) = items.split_once("key = \"small_shield\"").unwrap();
    let shield = shield.replacen("blocking = 3", "blocking = 0", 1);
    generation.write("content/items.toml", &format!("{before}key = \"small_shield\"{shield}"));
    let wear = include_str!("../../../../generations/season-1/content/wear.toml");
    generation.write(
        "content/wear.toml",
        &wear.replacen("armor_limit = 69", "armor_limit = 0", 1),
    );
}

#[sqlx::test]
async fn a_pvp_death_respawns_with_its_balances_while_the_same_item_waits_for_the_floor(pool: PgPool) {
    use protocol::profiles::custom_1_02_09::game::{ObjectDied, Respawn};

    let generation = Generation::copy("pvp-death-item");
    let items = prepare_pvp_death(&pool, &generation).await;
    let running = start(&pool, "pvp-death-item", "", |config| {
        generation.apply(config.replace("pvp = false", "pvp = true"))
    })
    .await;
    let mut attacker = Player::login(&running, "Player", false).await;
    let mut victim = Player::login(&running, "Second", false).await;
    attacker.enter("Knight", OPEN_CELL).await;
    victim.select("Watcher").await;
    next(&mut attacker.client, 0x12).await;
    let mut floor_block = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM items WHERE id::text = ANY($1) FOR UPDATE")
        .bind(&items)
        .execute(&mut *floor_block)
        .await
        .unwrap();

    attacker.client.send(attack(0xd7, victim.key, ACTION, EAST)).await;
    let death = next(&mut victim.client, 0x17).await;
    assert!(ObjectDied::read(&death).unwrap().is_some());
    let respawn = tokio::time::timeout(WAIT, async {
        loop {
            if let Some(respawn) = Respawn::read(&victim.client.receive().await).unwrap() {
                break respawn;
            }
        }
    })
    .await
    .expect("the pending item does not delay respawn");

    assert_eq!((respawn.experience, respawn.zen), (9_000, 1_000));
    floor_block.commit().await.unwrap();
    assert_pvp_death_transfer(&pool, &items).await;
}

async fn prepare_pvp_death(pool: &PgPool, generation: &Generation) -> Vec<String> {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    sqlx::query("UPDATE characters SET level = 6, experience = 9000, agility = 0, strength = 140, current_health = CASE WHEN name = 'Watcher' THEN 1 ELSE 100 END, zen = 1000")
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO vaults (account_id, position, zen) SELECT account_id, 0, 50000 FROM characters WHERE name = 'Watcher'")
        .execute(pool).await.unwrap();
    let items = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT characters.id, 'inventory', backpack.position, 'apple', 0, 1
         FROM characters CROSS JOIN generate_series(0, 63) AS backpack(position)
         WHERE name = 'Watcher' RETURNING id::text",
    )
    .fetch_all(pool)
    .await
    .unwrap();
    let profile = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml")
        .replace("item_one_in = 32", "item_one_in = 1")
        .replace("respawn_milliseconds = 5000", "respawn_milliseconds = 200")
        .replace("respawn_pulse_milliseconds = 1000", "respawn_pulse_milliseconds = 100")
        .replace(
            "[death.ranks.hero]",
            "[death.ranks.hero]\nmain_vault_zen = [{ from_level = 1, percent = 10 }]",
        );
    generation.write("profiles/repack-1.02i.toml", &profile);
    assert_eq!(items.len(), 64);
    items
}

async fn assert_pvp_death_transfer(pool: &PgPool, items: &[String]) {
    let landed = tokio::time::timeout(WAIT, async {
        loop {
            let floor: Vec<String> = sqlx::query_scalar("SELECT id::text FROM items WHERE location = 'ground'")
                .fetch_all(pool)
                .await
                .unwrap();
            if !floor.is_empty() {
                break floor;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the original item reaches the floor");
    assert_eq!(landed.len(), 1);
    assert!(items.contains(&landed[0]));
    let (moves, xp, carried, vault): (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM item_history_entries WHERE item_id::text = ANY($1) AND kind = 'moved'),
                c.experience, c.zen, v.zen
         FROM characters c JOIN vaults v ON v.account_id = c.account_id WHERE c.name = 'Watcher'",
    )
    .bind(items)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!((moves, xp, carried, vault), (1, 9_000, 1_000, 50_000));
}

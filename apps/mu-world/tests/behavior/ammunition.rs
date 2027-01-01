//! What an elf spends by shooting, and what happens without ammunition.

use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{EnterWorld, Mana};
use sqlx::PgPool;

use crate::attack::{arrivals, next, still_monster};
use crate::characters::Generation;
use crate::login::start;
use crate::program::Running;
use crate::support::delay_resources;
use crate::world::{OPEN_CELL, Player, seed};

const ARROW_HAND: u8 = 0;
const ICE_ARROW: u8 = 51;
/// An object number that names no monster.
const NOBODY: [u8; 2] = [0x70, 0];

/// An elf holding a short bow in the left hand.
async fn seed_archer(pool: &PgPool, arrows: Option<i32>) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET class = 'fairy_elf', strength = 30, agility = 80 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    hold(pool, 1, "short_bow", 20).await;
    if let Some(units) = arrows {
        hold(pool, i16::from(ARROW_HAND), "arrow_plus_4", units).await;
    }
}

async fn hold(pool: &PgPool, slot: i16, definition: &str, durability: i32) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'equipment', $1, $2, 0, $3 FROM characters WHERE name = 'Knight'",
    )
    .bind(slot)
    .bind(definition)
    .bind(durability)
    .execute(pool)
    .await
    .unwrap();
}

/// An archer with one monster beside them, whose object number is returned.
async fn archer(pool: &PgPool, label: &str) -> (Running, Player, [u8; 2]) {
    archer_in(pool, label, |config| config).await
}

async fn archer_in(pool: &PgPool, label: &str, configure: impl FnOnce(String) -> String) -> (Running, Player, [u8; 2]) {
    still_monster(pool).await;
    let running = start(pool, label, "", configure).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter_archer(&mut player).await;
    let monster = appearance(&mut player).await;
    (running, player, monster)
}

async fn enter_archer(player: &mut Player) {
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
}

async fn appearance(player: &mut Player) -> [u8; 2] {
    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0x13 {
            return [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    }
}

async fn attack(player: &mut Player, [high, low]: [u8; 2]) {
    player
        .client
        .send(Packet::short(0xd7, &[high, low, 0x78, 3]).unwrap())
        .await;
}

/// The next packet about an item, skipping what recovers or is recalculated.
async fn next_item(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        if matches!(packet.code(), 0x2a | 0x28) {
            return packet.as_bytes().to_vec();
        }
    }
}

async fn stored_arrows(pool: &PgPool) -> Option<i32> {
    stored_ammunition(pool, "arrow_plus_4").await
}

async fn stored_ammunition(pool: &PgPool, definition: &str) -> Option<i32> {
    sqlx::query_scalar("SELECT durability FROM items WHERE definition = $1")
        .bind(definition)
        .fetch_optional(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn every_shot_spends_one_stored_arrow(pool: PgPool) {
    seed_archer(&pool, Some(255)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-one").await;

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 254, 0]);
    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 253, 0]);

    assert_eq!(stored_arrows(&pool).await, Some(253));
}

#[sqlx::test]
async fn catalog_bow_twenty_shoots_an_arrow(pool: PgPool) {
    catalog_shot(&pool, "catalog-bow-twenty", (20, "bow", 1), (15, "arrow", 0)).await;
}

#[sqlx::test]
async fn catalog_bow_twenty_one_shoots_an_arrow(pool: PgPool) {
    catalog_shot(&pool, "catalog-bow-twenty-one", (21, "bow", 1), (15, "arrow", 0)).await;
}

#[sqlx::test]
async fn catalog_crossbow_twenty_two_shoots_a_bolt(pool: PgPool) {
    catalog_shot(
        &pool,
        "catalog-crossbow-twenty-two",
        (22, "crossbow", 0),
        (7, "bolt", 1),
    )
    .await;
}

#[sqlx::test]
async fn catalog_crossbow_twenty_three_shoots_a_bolt(pool: PgPool) {
    catalog_shot(
        &pool,
        "catalog-crossbow-twenty-three",
        (23, "crossbow", 0),
        (7, "bolt", 1),
    )
    .await;
}

async fn catalog_shot(pool: &PgPool, label: &str, weapon: (u8, &str, i16), projectile: (u8, &str, u8)) {
    let (number, _, slot) = projectile;
    let projectile_key = if number == 15 { "arrow" } else { "test_bolts" };
    let generation = ranged_catalog(label, weapon, projectile, projectile_key);
    seed_catalog_archer(pool, weapon.2, (slot, projectile_key)).await;
    let (_running, mut player, monster) = archer_in(pool, label, |config| generation.apply(config)).await;

    expect_loaded_shot(&mut player, monster, slot).await;
    assert_eq!(stored_ammunition(pool, projectile_key).await, Some(1));
}

async fn expect_loaded_shot(player: &mut Player, monster: [u8; 2], slot: u8) {
    attack(player, monster).await;
    assert_eq!(next_item(player).await, [0xc1, 6, 0x2a, slot, 1, 0]);
    assert_eq!(&next(&mut player.client, 0xd7).await.as_bytes()[3..5], &monster);
}

async fn seed_catalog_archer(pool: &PgPool, weapon_slot: i16, (slot, projectile): (u8, &str)) {
    seed_archer(pool, None).await;
    sqlx::query("DELETE FROM items WHERE definition = 'short_bow'")
        .execute(pool)
        .await
        .unwrap();
    hold(pool, weapon_slot, "test_ranged_weapon", 20).await;
    hold(pool, i16::from(slot), projectile, 2).await;
}

fn ranged_catalog(
    label: &str,
    (weapon, family, weapon_slot): (u8, &str, i16),
    (projectile, ammunition, _): (u8, &str, u8),
    projectile_key: &str,
) -> Generation {
    let generation = Generation::copy(label);
    let path = "content/items.toml";
    let items = std::fs::read_to_string(generation.path(path)).unwrap();
    let hand = if weapon_slot == 0 { "right_hand" } else { "left_hand" };
    let weapon_row = format!(
        r#"

[items.test_ranged_weapon]
client = {{ group = 4, number = {weapon} }}
size = [1, 1]
durability = 20
base_level = 1
equip = "{hand}"
classes = ["fairy_elf"]
weapon = {{ family = "{family}", two_handed = true, damage = [3, 5], attack_speed = 30 }}
"#
    );
    let ammunition_row = if projectile == 7 {
        format!(
            r#"

[items.{projectile_key}]
client = {{ group = 4, number = {projectile} }}
size = [1, 1]
quantity = 255
equip = "left_hand"
classes = ["fairy_elf"]
ammunition = "{ammunition}"
"#
        )
    } else {
        String::new()
    };
    generation.write(path, &format!("{items}{weapon_row}{ammunition_row}"));
    generation
}

#[sqlx::test]
async fn a_shot_at_no_monster_spends_no_arrow(pool: PgPool) {
    seed_archer(&pool, Some(255)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-nobody").await;

    attack(&mut player, NOBODY).await;
    player.client.expect_silence(Duration::from_millis(300)).await;
    assert_eq!(stored_arrows(&pool).await, Some(255));

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 254, 0]);
    assert_eq!(stored_arrows(&pool).await, Some(254));
}

#[sqlx::test]
async fn the_last_arrow_leaves_the_hand_and_nothing_more_can_be_shot(pool: PgPool) {
    seed_archer(&pool, Some(1)).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-last").await;

    attack(&mut player, monster).await;
    assert_eq!(next_item(&mut player).await, [0xc1, 6, 0x2a, ARROW_HAND, 0, 0]);
    assert_eq!(next_item(&mut player).await, [0xc1, 5, 0x28, ARROW_HAND, 0]);
    let outcome = next(&mut player.client, 0xd7).await;
    assert_eq!(&outcome.as_bytes()[3..5], &monster);
    attack(&mut player, monster).await;
    player.client.expect_silence(Duration::from_millis(300)).await;
    assert_eq!(stored_arrows(&pool).await, None);
}

#[sqlx::test]
async fn a_bow_without_arrows_does_nothing(pool: PgPool) {
    seed_archer(&pool, None).await;
    let (_running, mut player, monster) = archer(&pool, "shoot-nothing").await;

    attack(&mut player, monster).await;

    player.client.expect_silence(Duration::from_millis(300)).await;
}

async fn seed_versus_archer(pool: &PgPool, beside: [u8; 2], (level, life): (i16, f32)) {
    seed_archer(pool, Some(2)).await;
    seed(pool, "Second", "Watcher", beside).await;
    sqlx::query(
        "UPDATE characters SET level = CASE WHEN name = 'Watcher' THEN $1 ELSE 6 END,
         agility = CASE WHEN name = 'Watcher' THEN 0 ELSE agility END,
         current_health = CASE WHEN name = 'Watcher' THEN $2 ELSE current_health END",
    )
    .bind(level)
    .bind(life)
    .execute(pool)
    .await
    .unwrap();
    still_monster(pool).await;
}

async fn versus_archer(pool: &PgPool, pvp: bool, victim: (i16, f32)) -> (Running, Player, Player) {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_versus_archer(pool, beside, victim).await;
    let running = start(pool, "shoot-player", "", |config| {
        config.replace("pvp = false", &format!("pvp = {pvp}"))
    })
    .await;
    let mut archer = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    enter_archer(&mut archer).await;
    watcher.enter("Watcher", beside).await;
    arrivals(&mut archer.client).await;
    arrivals(&mut watcher.client).await;
    (running, archer, watcher)
}

#[sqlx::test]
async fn an_arrow_refused_by_the_pvp_rule_stays_in_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, false, (6, 110.0)).await;

    attack(&mut archer, watcher.key).await;

    let shown = next(&mut watcher.client, 0x18).await;
    assert_eq!(&shown.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_admitted_against_a_player_is_spent_once(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (6, 110.0)).await;

    attack(&mut archer, watcher.key).await;

    assert_eq!(next_item(&mut archer).await, [0xc1, 6, 0x2a, ARROW_HAND, 1, 0]);
    let result = next(&mut archer.client, 0xd7).await;
    assert_eq!(&result.as_bytes()[3..5], &watcher.key);
    let received = next(&mut watcher.client, 0xd7).await;
    assert_eq!(&received.as_bytes()[3..], &result.as_bytes()[3..]);
    let damage = u16::from_be_bytes(result.as_bytes()[5..7].try_into().unwrap());
    assert!(damage > 0);
    let life = next(&mut watcher.client, 0x26).await;
    assert_eq!(
        u16::from_be_bytes(life.as_bytes()[4..6].try_into().unwrap()),
        110 - damage
    );
    assert_eq!(stored_arrows(&pool).await, Some(1));
}

#[sqlx::test]
async fn an_arrow_cannot_hurt_a_level_five_target_or_leave_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (5, 110.0)).await;
    attack(&mut archer, watcher.key).await;
    assert_eq!(&next(&mut watcher.client, 0x18).await.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_cannot_hurt_a_party_member_or_leave_the_quiver(pool: PgPool) {
    let (_running, mut archer, mut watcher) = versus_archer(&pool, true, (6, 110.0)).await;
    join_party(&mut archer, &mut watcher).await;
    attack(&mut archer, watcher.key).await;
    assert_eq!(&next(&mut watcher.client, 0x18).await.as_bytes()[3..5], &archer.key);
    archer.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn an_arrow_can_kill_a_disconnected_player_during_grace(pool: PgPool) {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_versus_archer(&pool, beside, (6, 1.0)).await;
    seed_goblin_owner(&pool).await;
    let running = start(&pool, "shoot-detached", "", |config| {
        delay_resources(config.replace("pvp = false", "pvp = true"))
    })
    .await;
    let mut archer = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    enter_archer(&mut archer).await;
    watcher
        .enter_listing("Watcher", beside, &crate::summons::GOBLIN_ONLY)
        .await;
    seen_monster(&mut archer, &mut watcher).await;
    crate::summons::cast_summon(&mut watcher).await;
    let summon = next(&mut archer.client, 0x1f).await;
    let target = watcher.key;
    drop(watcher);
    // Detaching removes the goblin while the archer can still hit its owner.
    crate::summons::sees_withdrawn(&mut archer, crate::summons::key_of(&summon)).await;

    attack(&mut archer, target).await;

    assert_eq!(next_item(&mut archer).await, [0xc1, 6, 0x2a, ARROW_HAND, 1, 0]);
    let death = next(&mut archer.client, 0x17).await;
    assert_eq!(&death.as_bytes()[3..], &target);
}

async fn seed_goblin_owner(pool: &PgPool) {
    for statement in [
        "UPDATE characters SET class = 'fairy_elf', energy = 200, current_mana = 100 WHERE name = 'Watcher'",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'summon_goblin', 0 FROM characters WHERE name = 'Watcher'",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

async fn join_party(archer: &mut Player, watcher: &mut Player) {
    archer
        .client
        .send(Packet::encrypted_short(0x40, &watcher.key).unwrap())
        .await;
    let invited = next(&mut watcher.client, 0x40).await;
    assert_eq!(&invited.as_bytes()[3..5], &archer.key);
    let [high, low] = archer.key;
    watcher
        .client
        .send(Packet::encrypted_short(0x41, &[1, high, low]).unwrap())
        .await;
    next(&mut archer.client, 0x42).await;
}

#[sqlx::test]
async fn a_level_five_target_costs_neither_resources_nor_arrows(pool: PgPool) {
    let mut scene = ice_arrow_scene(&pool, "pvp-skill-level", 5).await;
    assert_refused_costs(&pool, &mut scene).await;
}

#[sqlx::test]
async fn a_party_member_costs_neither_resources_nor_arrows(pool: PgPool) {
    let mut scene = ice_arrow_scene(&pool, "pvp-skill-party", 6).await;
    join_party(&mut scene.archer, &mut scene.watcher).await;
    assert_refused_costs(&pool, &mut scene).await;
}

struct IceArrowScene {
    _running: Running,
    archer: Player,
    watcher: Player,
    entry: EnterWorld,
    monster: [u8; 2],
}

async fn ice_arrow_scene(pool: &PgPool, label: &str, level: i16) -> IceArrowScene {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_versus_archer(pool, beside, (level, 110.0)).await;
    sqlx::query(
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'ice_arrow', 0 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
    let generation = accessible_ice_arrow(label);
    let running = start(pool, label, "", |config| {
        generation.apply(delay_resources(config.replace("pvp = false", "pvp = true")))
    })
    .await;
    enter_ice_arrow_scene(running, beside).await
}

async fn enter_ice_arrow_scene(running: Running, beside: [u8; 2]) -> IceArrowScene {
    let mut archer = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    let entry = read_ice_arrow_entry(&mut archer).await;
    watcher.enter("Watcher", beside).await;
    let monster = seen_monster(&mut archer, &mut watcher).await;
    IceArrowScene {
        _running: running,
        archer,
        watcher,
        entry,
        monster,
    }
}

async fn seen_monster(archer: &mut Player, watcher: &mut Player) -> [u8; 2] {
    let monster = arrivals(&mut archer.client).await;
    arrivals(&mut watcher.client).await;
    monster
}

async fn assert_refused_costs(pool: &PgPool, scene: &mut IceArrowScene) {
    attack(&mut scene.archer, scene.watcher.key).await;
    assert_eq!(
        &next(&mut scene.watcher.client, 0x18).await.as_bytes()[3..5],
        &scene.archer.key
    );
    expect_refused_ice_arrow(&mut scene.archer, &mut scene.watcher).await;
    assert_eq!(stored_arrows(pool).await, Some(2));
    expect_one_ice_arrow_payment(pool, scene).await;
}

async fn expect_refused_ice_arrow(archer: &mut Player, watcher: &mut Player) {
    ice_arrow(archer, watcher.key).await;
    let echo = next(&mut watcher.client, 0x19).await;
    let [source_high, source_low] = archer.key;
    let [target_high, target_low] = watcher.key;
    assert_eq!(
        echo.as_bytes(),
        [
            0xc3,
            8,
            0x19,
            ICE_ARROW,
            source_high,
            source_low,
            target_high,
            target_low
        ]
    );
    loop {
        let packet = archer.client.receive().await;
        assert!(
            !matches!(packet.code(), 0x27 | 0x2a),
            "the refused attack spent resources"
        );
        if packet.code() == 0x19 {
            assert_eq!(packet.as_bytes(), echo.as_bytes());
            break;
        }
    }
}

async fn expect_one_ice_arrow_payment(pool: &PgPool, scene: &mut IceArrowScene) {
    // The next admitted cast must have both full initial balances available to spend once.
    ice_arrow(&mut scene.archer, scene.monster).await;
    let paid = next(&mut scene.archer.client, 0x27).await;
    let paid = Mana::read(&paid).unwrap().expect("a resource update");
    assert_eq!(
        (paid.kind, paid.mana, paid.ag),
        (0xff, scene.entry.mana - 10, scene.entry.bp - 12)
    );
    assert_eq!(stored_arrows(pool).await, Some(1));
}

async fn read_ice_arrow_entry(archer: &mut Player) -> EnterWorld {
    archer.select("Knight").await;
    let packet = archer.client.receive().await;
    let entry = EnterWorld::read(&packet).unwrap().expect("the archer entered");
    archer.client.receive().await;
    let skills = archer.client.receive().await;
    assert_eq!(&skills.as_bytes()[..7], &[0xc1, 8, 0xf3, 0x11, 1, 0, ICE_ARROW]);
    entry
}

fn accessible_ice_arrow(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    let (before, ice) = skills.split_once("[skills.ice_arrow]").unwrap();
    let ice = ice
        .replacen("classes = [\"muse_elf\"]", "classes = [\"fairy_elf\"]", 1)
        .replacen("requires = { agility = 646 }", "requires = { agility = 80 }", 1);
    generation.write("content/skills.toml", &format!("{before}[skills.ice_arrow]{ice}"));
    generation
}

async fn ice_arrow(archer: &mut Player, [high, low]: [u8; 2]) {
    archer
        .client
        .send(Packet::encrypted_short(0x19, &[ICE_ARROW, high, low]).unwrap())
        .await;
}

#[sqlx::test]
async fn a_refused_melee_blow_keeps_the_attackers_balances(pool: PgPool) {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_versus_archer(&pool, beside, (5, 110.0)).await;
    sqlx::query("DELETE FROM items WHERE definition = 'short_bow'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "melee-refused-costs", "", |config| {
        delay_resources(config.replace("pvp = false", "pvp = true"))
    })
    .await;
    let mut fighter = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    let before = enter_melee(&mut fighter).await;
    watcher.enter("Watcher", beside).await;
    seen_monster(&mut fighter, &mut watcher).await;

    attack(&mut fighter, watcher.key).await;
    assert_eq!(&next(&mut watcher.client, 0x18).await.as_bytes()[3..5], &fighter.key);
    fighter.client.expect_silence(Duration::from_millis(150)).await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
    drop(fighter);
    let mut returned = Player::login(&running, "Player", false).await;
    let after = enter_melee(&mut returned).await;
    assert_eq!(after, before);
}

async fn enter_melee(fighter: &mut Player) -> (u16, u16) {
    fighter.select("Knight").await;
    let entered = fighter.client.receive().await;
    let entered = EnterWorld::read(&entered).unwrap().expect("the fighter entered");
    fighter.client.receive().await;
    fighter.client.expect_empty_skill_list().await;
    (entered.mana, entered.bp)
}

async fn seed_summon_archer(pool: &PgPool, beside: [u8; 2]) {
    seed_archer(pool, Some(2)).await;
    seed(pool, "Second", "Watcher", beside).await;
    seed_goblin_owner(pool).await;
    sqlx::query("UPDATE characters SET level = 6")
        .execute(pool)
        .await
        .unwrap();
}

async fn archer_aiming_at_a_summon(pool: &PgPool, pvp: bool) -> (Running, Player, Player, [u8; 2]) {
    let beside = [OPEN_CELL[0], OPEN_CELL[1] + 1];
    seed_summon_archer(pool, beside).await;
    let running = start(pool, "shoot-summon", "", |config| {
        crate::support::delay_resources(config).replace("pvp = false", &format!("pvp = {pvp}"))
    })
    .await;
    let mut archer = Player::login(&running, "Player", false).await;
    enter_archer(&mut archer).await;
    let mut owner = Player::login(&running, "Second", false).await;
    owner
        .enter_listing("Watcher", beside, &crate::summons::GOBLIN_ONLY)
        .await;
    crate::summons::cast_summon(&mut owner).await;
    let appearance = next(&mut archer.client, 0x1f).await;
    let target = crate::summons::key_of(&appearance);
    (running, archer, owner, target)
}

#[sqlx::test]
async fn a_shot_refused_by_the_summons_owner_pvp_rule_keeps_both_arrows(pool: PgPool) {
    let (_running, mut archer, mut owner, target) = archer_aiming_at_a_summon(&pool, false).await;

    attack(&mut archer, target).await;

    let shown = next(&mut owner.client, 0x18).await;
    assert_eq!(&shown.as_bytes()[3..5], &archer.key);
    archer
        .client
        .expect_none_of(&[0x2a, 0x28, 0xd7], Duration::from_millis(150))
        .await;
    assert_eq!(stored_arrows(&pool).await, Some(2));
}

#[sqlx::test]
async fn a_shot_admitted_against_a_foreign_summon_spends_one_arrow(pool: PgPool) {
    let (_running, mut archer, _owner, target) = archer_aiming_at_a_summon(&pool, true).await;

    attack(&mut archer, target).await;

    assert_eq!(next_item(&mut archer).await, [0xc1, 6, 0x2a, ARROW_HAND, 1, 0]);
    let result = next(&mut archer.client, 0xd7).await;
    assert_eq!(&result.as_bytes()[3..5], &target);
    assert_eq!(stored_arrows(&pool).await, Some(1));
}

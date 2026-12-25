//! An area skill from the client's announcement and lists to what it costs, hurts and shows.

use std::collections::BTreeSet;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{
    AreaSkill, AreaSkillHits, AreaSkillHitsTarget, AreaSkillShown, ExperienceGained, NpcsAppear,
};
use sqlx::PgPool;

use crate::attack::still_monsters;
use crate::casting::soft_monster_with_life;
use crate::experience::mana_told;
use crate::login::start;
use crate::program::Running;
use crate::support::{WAIT, delay_resources};
use crate::world::{OPEN_CELL, Player, seed};

const WATCHER_CELL: [u8; 2] = [178, 117];
const MONSTER_CELL: [u8; 2] = [179, 116];
const EVIL_SPIRIT: u8 = 9;
const TRIPLE_SHOT: u8 = 24;
const TWISTING_SLASH: u8 = 41;
const HEADING: u8 = 0x43;
const UNHURT_LIFE: u32 = 30000;
/// Long enough for whatever a resolved request still has to send.
const TRAILING: Duration = Duration::from_millis(500);

struct Scene {
    _running: Running,
    caster: Player,
    watcher: Player,
    monsters: [u16; 2],
}

async fn seed_pair(pool: &PgPool, setup: &[&'static str]) {
    seed(pool, "Player", "Caster", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", WATCHER_CELL).await;
    for &statement in setup {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

async fn seed_knight(pool: &PgPool) {
    seed_pair(
        pool,
        &["INSERT INTO character_skills (character_id, position, skill_key, level)
           SELECT id, 0, 'twisting_slash', 0 FROM characters WHERE name = 'Caster'"],
    )
    .await;
}

async fn seed_wizard(pool: &PgPool) {
    seed_pair(
        pool,
        &[
            "UPDATE characters SET class = 'dark_wizard', energy = 220, current_mana = 10000 WHERE name = 'Caster'",
            "INSERT INTO character_skills (character_id, position, skill_key, level)
             SELECT id, 0, 'evil_spirit', 0 FROM characters WHERE name = 'Caster'",
        ],
    )
    .await;
}

/// An elf whose short bow gives Triple Shot, with this many arrows.
async fn seed_archer(pool: &PgPool, arrows: i32) {
    seed_pair(
        pool,
        &[
            "UPDATE characters SET class = 'fairy_elf', strength = 30, agility = 80 WHERE name = 'Caster'",
            "INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'equipment', 1, 'short_bow', 0, 20 FROM characters WHERE name = 'Caster'",
            "INSERT INTO item_options (item_id, definition, rank)
             SELECT id, 'skill', 1 FROM items WHERE definition = 'short_bow'",
        ],
    )
    .await;
    if arrows > 0 {
        sqlx::query(
            "INSERT INTO items (character_id, location, slot, definition, level, durability)
             SELECT id, 'equipment', 0, 'arrow_plus_4', 0, $1 FROM characters WHERE name = 'Caster'",
        )
        .bind(arrows)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Both players in the world beside two monsters that stay put, with the entry already read.
async fn scene(pool: &PgPool, label: &str, life: u32) -> Scene {
    still_monsters(pool, 2).await;
    soft_monster_with_life(pool, life).await;
    let running = start(pool, label, "", delay_resources).await;
    let mut caster = Player::login(&running, "Player", false).await;
    let mut watcher = Player::login(&running, "Second", false).await;
    caster.select("Caster").await;
    watcher.select("Watcher").await;
    let monsters = read_entry(&mut caster, &mut watcher).await;
    Scene {
        _running: running,
        caster,
        watcher,
        monsters,
    }
}

async fn read_entry(caster: &mut Player, watcher: &mut Player) -> [u16; 2] {
    let monsters = two_monsters(caster).await;
    two_monsters(watcher).await;
    collect_for(caster, TRAILING).await;
    collect_for(watcher, TRAILING).await;
    monsters
}

async fn two_monsters(player: &mut Player) -> [u16; 2] {
    let mut keys = BTreeSet::new();
    while keys.len() < 2 {
        let packet = player.client.receive().await;
        if let Some(appeared) = NpcsAppear::read(&packet).unwrap() {
            keys.extend(appeared.npcs.iter().map(|monster| monster.key & 0x7fff));
        }
    }
    let keys: Vec<u16> = keys.into_iter().collect();
    keys.try_into().unwrap()
}

async fn collect_for(player: &mut Player, window: Duration) -> Vec<Packet> {
    let mut packets = Vec::new();
    let _ = tokio::time::timeout(window, async {
        while let Some(packet) = player.client.next().await {
            packets.push(packet);
        }
    })
    .await;
    packets
}

/// Reads until `done` or the deadline, then whatever trails; the assertions judge what arrived.
async fn until(player: &mut Player, done: impl Fn(&[Packet]) -> bool) -> Vec<Packet> {
    let mut packets = Vec::new();
    let _ = tokio::time::timeout(WAIT, async {
        while !done(&packets) {
            let Some(packet) = player.client.next().await else {
                break;
            };
            packets.push(packet);
        }
    })
    .await;
    packets.extend(collect_for(player, TRAILING).await);
    packets
}

fn announce(skill: u8) -> Packet {
    let [x, y] = MONSTER_CELL;
    AreaSkill {
        skill,
        x,
        y,
        heading: HEADING,
        toward: 0,
        back: 0,
        target: 0xffff,
        magic_key: 0,
    }
    .write()
    .unwrap()
}

fn list(skill: u8, batch: u8, targets: [u16; 2]) -> Packet {
    let [x, y] = MONSTER_CELL;
    AreaSkillHits {
        skill,
        x,
        y,
        batch,
        targets: targets.map(|key| AreaSkillHitsTarget { key, extra: 0 }).to_vec(),
    }
    .write()
    .unwrap()
}

fn shown(skill: u8, caster: [u8; 2]) -> Packet {
    let [x, y] = MONSTER_CELL;
    AreaSkillShown {
        skill,
        source: u16::from_be_bytes(caster),
        x,
        y,
        heading: HEADING,
    }
    .write()
    .unwrap()
}

fn count(packets: &[Packet], wanted: &Packet) -> usize {
    packets
        .iter()
        .filter(|packet| packet.as_bytes() == wanted.as_bytes())
        .count()
}

/// How many blows the caster was told about on each monster.
fn blows(packets: &[Packet], monsters: [u16; 2]) -> [usize; 2] {
    monsters.map(|key| {
        let [high, low] = key.to_be_bytes();
        packets
            .iter()
            .filter(|packet| packet.as_bytes().get(2..5) == Some(&[0xd7, high, low]))
            .count()
    })
}

/// The slot and units of every change to an item's durability.
fn units_told(packets: &[Packet]) -> Vec<[u8; 2]> {
    packets
        .iter()
        .filter(|packet| packet.code() == 0x2a)
        .map(|packet| [packet.as_bytes()[3], packet.as_bytes()[4]])
        .collect()
}

fn rewards(packets: &[Packet]) -> Vec<ExperienceGained> {
    packets
        .iter()
        .filter_map(|packet| ExperienceGained::read(packet).unwrap())
        .collect()
}

async fn stored_arrows(pool: &PgPool) -> Option<i32> {
    sqlx::query_scalar("SELECT durability FROM items WHERE definition = 'arrow_plus_4'")
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn assert_watcher_sees(scene: &mut Scene, skill: u8) {
    let echo = shown(skill, scene.caster.key);
    let seen = until(&mut scene.watcher, |packets| count(packets, &echo) > 0).await;
    assert_eq!(count(&seen, &echo), 1, "the watcher sees the skill once: {seen:?}");
}

#[sqlx::test]
async fn an_announced_twisting_slash_hurts_both_monsters_for_one_payment(pool: PgPool) {
    seed_knight(&pool).await;
    let mut scene = scene(&pool, "area-around", UNHURT_LIFE).await;
    let monsters = scene.monsters;
    let echo = shown(TWISTING_SLASH, scene.caster.key);

    scene.caster.client.send(announce(TWISTING_SLASH)).await;
    let heard = until(&mut scene.caster, |packets| {
        blows(packets, monsters) == [1, 1] && !mana_told(packets).is_empty()
    })
    .await;

    assert_eq!(count(&heard, &echo), 1, "{heard:?}");
    assert_eq!(blows(&heard, monsters), [1, 1], "{heard:?}");
    assert_eq!(mana_told(&heard), [10], "{heard:?}");
    assert_watcher_sees(&mut scene, TWISTING_SLASH).await;
}

#[sqlx::test]
async fn an_area_skill_that_fells_two_monsters_rewards_each_and_is_paid_once(pool: PgPool) {
    seed_knight(&pool).await;
    let mut scene = scene(&pool, "area-kill", 1).await;

    scene.caster.client.send(announce(TWISTING_SLASH)).await;
    let heard = until(&mut scene.caster, |packets| rewards(packets).len() == 2).await;

    let rewards = rewards(&heard);
    let felled: BTreeSet<u16> = rewards.iter().map(|reward| reward.key & 0x7fff).collect();
    assert_eq!(rewards.len(), 2, "{heard:?}");
    assert_eq!(felled, BTreeSet::from(scene.monsters), "{heard:?}");
    assert!(rewards.iter().all(|reward| reward.experience > 0), "{rewards:?}");
    assert_eq!(
        heard.iter().filter(|packet| packet.code() == 0x1e).count(),
        1,
        "{heard:?}"
    );
}

#[sqlx::test]
async fn only_a_list_after_the_announcement_hurts_and_costs_nothing_more(pool: PgPool) {
    seed_wizard(&pool).await;
    let mut scene = scene(&pool, "area-listed", UNHURT_LIFE).await;
    let monsters = scene.monsters;

    scene
        .caster
        .client
        .send_sequence([
            list(EVIL_SPIRIT, 1, monsters),
            announce(EVIL_SPIRIT),
            list(EVIL_SPIRIT, 2, monsters),
        ])
        .await;
    let heard = until(&mut scene.caster, |packets| {
        blows(packets, monsters) == [1, 1] && !mana_told(packets).is_empty()
    })
    .await;

    assert_eq!(blows(&heard, monsters), [1, 1], "{heard:?}");
    // Energy 220 holds 440 mana, and Evil Spirit costs 90.
    assert_eq!(mana_told(&heard), [350], "{heard:?}");
    assert_watcher_sees(&mut scene, EVIL_SPIRIT).await;
}

#[sqlx::test]
async fn a_triple_shot_spends_one_arrow_however_many_lists_and_targets(pool: PgPool) {
    seed_archer(&pool, 255).await;
    let mut scene = scene(&pool, "area-triple", UNHURT_LIFE).await;
    let monsters = scene.monsters;

    scene
        .caster
        .client
        .send_sequence([
            announce(TRIPLE_SHOT),
            list(TRIPLE_SHOT, 1, monsters),
            list(TRIPLE_SHOT, 2, monsters),
        ])
        .await;
    let heard = until(&mut scene.caster, |packets| blows(packets, monsters) == [2, 2]).await;

    assert_eq!(blows(&heard, monsters), [2, 2], "{heard:?}");
    assert_eq!(units_told(&heard), [[0, 254]], "{heard:?}");
    assert_eq!(mana_told(&heard), [15], "{heard:?}");
    assert_eq!(stored_arrows(&pool).await, Some(254));
    assert_watcher_sees(&mut scene, TRIPLE_SHOT).await;
}

#[sqlx::test]
async fn the_lists_paid_with_the_last_arrow_still_hit(pool: PgPool) {
    seed_archer(&pool, 1).await;
    let mut scene = scene(&pool, "area-last-arrow", UNHURT_LIFE).await;
    let monsters = scene.monsters;

    scene
        .caster
        .client
        .send_sequence([announce(TRIPLE_SHOT), list(TRIPLE_SHOT, 1, monsters)])
        .await;
    let heard = until(&mut scene.caster, |packets| blows(packets, monsters) == [1, 1]).await;

    assert_eq!(blows(&heard, monsters), [1, 1], "{heard:?}");
    assert_eq!(units_told(&heard), [[0, 0]], "{heard:?}");
    assert_eq!(stored_arrows(&pool).await, None);
}

#[sqlx::test]
async fn a_triple_shot_without_arrows_is_paid_and_shown_but_hurts_nobody(pool: PgPool) {
    seed_archer(&pool, 0).await;
    let mut scene = scene(&pool, "area-no-arrows", UNHURT_LIFE).await;
    let monsters = scene.monsters;
    let echo = shown(TRIPLE_SHOT, scene.caster.key);

    scene
        .caster
        .client
        .send_sequence([announce(TRIPLE_SHOT), list(TRIPLE_SHOT, 1, monsters)])
        .await;
    let heard = until(&mut scene.caster, |packets| {
        count(packets, &echo) > 0 && !mana_told(packets).is_empty()
    })
    .await;

    assert_eq!(count(&heard, &echo), 1, "{heard:?}");
    assert_eq!(mana_told(&heard), [15], "{heard:?}");
    assert_eq!(blows(&heard, monsters), [0, 0], "{heard:?}");
    assert_watcher_sees(&mut scene, TRIPLE_SHOT).await;
}

#[sqlx::test]
async fn an_announcement_out_of_range_spends_no_arrow(pool: PgPool) {
    seed_archer(&pool, 255).await;
    let mut scene = scene(&pool, "area-far-arrow", UNHURT_LIFE).await;
    let echo = shown(TRIPLE_SHOT, scene.caster.key);
    let [x, y] = MONSTER_CELL;
    let far = AreaSkill {
        skill: TRIPLE_SHOT,
        x: x + 20,
        y,
        heading: HEADING,
        toward: 0,
        back: 0,
        target: 0xffff,
        magic_key: 0,
    };

    scene.caster.client.send(far.write().unwrap()).await;
    let refused = collect_for(&mut scene.caster, TRAILING).await;
    assert_eq!(units_told(&refused), Vec::<[u8; 2]>::new(), "{refused:?}");
    assert_eq!(mana_told(&refused), Vec::<u16>::new(), "{refused:?}");
    assert_eq!(stored_arrows(&pool).await, Some(255));

    scene.caster.client.send(announce(TRIPLE_SHOT)).await;
    let heard = until(&mut scene.caster, |packets| count(packets, &echo) > 0).await;

    assert_eq!(units_told(&heard), [[0, 254]], "{heard:?}");
    assert_eq!(stored_arrows(&pool).await, Some(254));
}

#[sqlx::test]
async fn an_announcement_without_mana_spends_no_arrow(pool: PgPool) {
    seed_archer(&pool, 255).await;
    sqlx::query("UPDATE characters SET current_mana = 1 WHERE name = 'Caster'")
        .execute(&pool)
        .await
        .unwrap();
    let mut scene = scene(&pool, "area-no-mana-arrow", UNHURT_LIFE).await;

    scene.caster.client.send(announce(TRIPLE_SHOT)).await;
    let heard = collect_for(&mut scene.caster, TRAILING).await;

    assert!(
        heard.iter().all(|packet| !matches!(packet.code(), 0x1e | 0x27 | 0x2a)),
        "{heard:?}"
    );
    assert_eq!(stored_arrows(&pool).await, Some(255));
}

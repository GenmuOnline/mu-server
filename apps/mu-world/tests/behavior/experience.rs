//! Killing a monster from the client's swing to the experience, the level and what stays saved.

use std::num::NonZeroU32;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{EnterWorld, ExperienceGained, LevelUp};
use sqlx::PgPool;
use storage::{VipSchedule, VipTerms};

use crate::attack::still_monster;
use crate::characters::Generation;
use crate::login::start;
use crate::program::{Running, send_terminate, wait_for_exit};
use crate::support::{WAIT, database_of};
use crate::world::{OPEN_CELL, Player, seed};

const ACTION: u8 = 0x78;
const EAST: u8 = 3;

/// A knight that fells a Budge Dragon with one blow, beside one that never wanders.
async fn seed_hunt(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    still_monster(pool).await;
}

/// Enters and returns what the client was told about its character and the monster beside it.
async fn enter(running: &Running) -> (Player, EnterWorld, [u8; 2]) {
    let mut knight = Player::login(running, "Player", false).await;
    knight.select("Knight").await;
    let entry = EnterWorld::read(&knight.client.receive().await).unwrap().unwrap();
    let monster = loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0x13 {
            break [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    };
    (knight, entry, monster)
}

/// Swings several times, so that one connects, and returns what arrives up to the death.
async fn hunt(knight: &mut Player, [high, low]: [u8; 2]) -> Vec<Packet> {
    let swing = || Packet::short(0xd7, &[high, low, ACTION, EAST]).unwrap();
    knight
        .client
        .send_sequence([swing(), swing(), swing(), swing(), swing()])
        .await;
    let mut seen = Vec::new();
    loop {
        let packet = knight.client.receive().await;
        let died = packet.code() == 0x17;
        seen.push(packet);
        if died {
            return seen;
        }
    }
}

/// Reads until the experience arrives, keeping what came before it.
async fn until_experience(knight: &mut Player) -> (Vec<Packet>, ExperienceGained) {
    let mut before = Vec::new();
    loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0x16 {
            return (before, ExperienceGained::read(&packet).unwrap().unwrap());
        }
        before.push(packet);
    }
}

fn written_log(running: &Running) -> String {
    std::fs::read_dir(running.scratch.join("logs"))
        .expect("the log directory")
        .map(|file| std::fs::read_to_string(file.expect("a log file").path()).expect("a readable log"))
        .collect()
}

async fn stored(pool: &PgPool) -> (i32, i64, i32) {
    sqlx::query_as("SELECT level, experience, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_kill_raises_a_level_that_is_told_saved_at_once_and_kept_on_return(pool: PgPool) {
    seed_hunt(&pool).await;
    let mut running = start(&pool, "experience-level", "", |config| config).await;
    let (mut knight, entry, monster) = enter(&running).await;
    assert_eq!((entry.experience, entry.points_to_assign), (0, 0));

    hunt(&mut knight, monster).await;
    let (before, gained) = until_experience(&mut knight).await;

    let level = before
        .iter()
        .find_map(|packet| LevelUp::read(packet).unwrap())
        .expect("the level is told before the experience");
    // A dark knight gets 5 points, 2 of life and half a point of mana for each level.
    assert_eq!((level.level, level.points_to_assign), (2, 5));
    assert_eq!((level.max_life, level.max_mana), (entry.max_life + 2, entry.max_mana));
    assert_eq!(level.max_ability_points, entry.max_bp);
    // The object number travels with its high bit clear.
    assert_eq!(gained.key.to_be_bytes(), monster);
    // The current life of the new base follows the level.
    let current_life = |packet: &Packet| packet.code() == 0x26 && packet.as_bytes()[3] == 0xff;
    assert!(before.iter().any(current_life), "{before:?}");
    assert!(gained.experience > 0 && gained.damage > 0, "{gained:?}");
    // Far sooner than the next periodic save. The bar keeps exactly what level 1 asked.
    let saved = tokio::time::timeout(WAIT, async {
        while stored(&pool).await != (2, 100, 5) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(saved.is_ok(), "stored {:?}", stored(&pool).await);

    drop(knight);
    let (returned, entry, _) = enter(&running).await;
    assert_eq!(
        (entry.experience, entry.next_level_experience, entry.points_to_assign),
        (100, 440, 5)
    );
    drop(returned);
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let restarted = start(&pool, "experience-restart", "", |config| config).await;
    let (_knight, entry, _) = enter(&restarted).await;
    assert_eq!(
        (entry.experience, entry.next_level_experience, entry.points_to_assign),
        (100, 440, 5)
    );
}

#[sqlx::test]
async fn a_proposal_after_its_deadline_grants_nothing_and_is_recorded(pool: PgPool) {
    seed_hunt(&pool).await;
    let late = "[limits.monster_experience]\nproposal_milliseconds = 1\n[log]\ndirectory = \"logs\"\n";
    let mut running = start(&pool, "experience-late", late, |config| config).await;
    let (mut knight, _, monster) = enter(&running).await;

    hunt(&mut knight, monster).await;

    knight.client.expect_no_opcode(0x16, Duration::from_millis(1500)).await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let log = written_log(&running);
    assert!(log.contains("no proposal before the deadline"), "{log}");
    assert_eq!(stored(&pool).await, (1, 0, 0));
}

/// A rate so low that only the VIP bonus is worth a whole point.
fn faint_experience(label: &str) -> Generation {
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    let faint = shipped.replacen("monster_multiplier = 1000.0", "monster_multiplier = 0.000001", 1);
    generation.write("profiles/repack-1.02i.toml", &faint);
    generation.write(
        "vip.toml",
        "[vip]\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 100 }]\n",
    );
    generation
}

fn with_vip(generation: &Generation, config: String) -> String {
    let config = generation.apply(config);
    let vip = generation.path("vip.toml");
    config.replace("[world]", &format!("[world]\nvip_profile = {vip:?}"))
}

#[sqlx::test]
async fn a_share_worth_nothing_is_silent(pool: PgPool) {
    seed_hunt(&pool).await;
    let generation = faint_experience("experience-faint");
    let running = start(&pool, "experience-faint", "", |config| with_vip(&generation, config)).await;
    let (mut knight, _, monster) = enter(&running).await;

    hunt(&mut knight, monster).await;

    knight.client.expect_no_opcode(0x16, Duration::from_millis(1500)).await;
    assert_eq!(stored(&pool).await, (1, 0, 0));
}

#[sqlx::test]
async fn the_vip_bonus_held_at_the_death_adds_to_the_world_rate(pool: PgPool) {
    seed_hunt(&pool).await;
    let database = database_of(&pool).await;
    let account = database.find_account("Player").await.unwrap().unwrap();
    let terms = VipTerms {
        package: "gold",
        world: None,
        days: NonZeroU32::MIN,
        schedule: VipSchedule::Consecutive,
    };
    database.grant_vip(account.id, terms).await.unwrap();
    let generation = faint_experience("experience-vip");
    let running = start(&pool, "experience-vip", "", |config| with_vip(&generation, config)).await;
    let (mut knight, _, monster) = enter(&running).await;

    hunt(&mut knight, monster).await;
    let (_, gained) = until_experience(&mut knight).await;

    // The bonus alone pays the base: 14 and up to half as much again for a Budge Dragon.
    assert!((14..=20).contains(&gained.experience), "{gained:?}");
}

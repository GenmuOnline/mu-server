//! Killing a monster from the client's swing to the experience, the level and what stays saved.

use std::io::BufRead;
use std::num::NonZeroU32;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{EnterWorld, ExperienceGained, LevelUp};
use sqlx::PgPool;
use storage::{VipSchedule, VipTerms};

use crate::attack::{still_monster, still_monsters};
use crate::characters::Generation;
use crate::login::start;
use crate::program::{Running, send_terminate, type_into, wait_for_exit};
use crate::support::{WAIT, database_of, delay_resources};
use crate::world::{OPEN_CELL, Player, seed};

const ACTION: u8 = 0x78;
const EAST: u8 = 3;
const ENERGY_BALL: u8 = 17;

/// A knight that fells a Budge Dragon with one blow, beside one that never wanders.
pub(super) async fn seed_hunt(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    still_monster(pool).await;
}

/// Waits for no monster, since one just killed has not respawned on a return.
async fn enter_alone(running: &Running) -> (Player, EnterWorld) {
    let mut knight = Player::login(running, "Player", false).await;
    knight.select("Knight").await;
    let entry = EnterWorld::read(&knight.client.receive().await).unwrap().unwrap();
    (knight, entry)
}

/// Enters and also returns the monster beside the character.
pub(super) async fn enter(running: &Running) -> (Player, EnterWorld, [u8; 2]) {
    let (mut knight, entry) = enter_alone(running).await;
    let monster = monster_beside(&mut knight).await;
    (knight, entry, monster)
}

async fn monster_beside(knight: &mut Player) -> [u8; 2] {
    loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0x13 {
            return [packet.as_bytes()[5] & 0x7f, packet.as_bytes()[6]];
        }
    }
}

/// Returns once the grant is written and applied to whoever of the account is in the world.
async fn grant_by_console(running: &mut Running) {
    let console = running.child.stdout.take().expect("piped stdout");
    type_into(running, "vip grant Player gold 1\n");
    let answered = tokio::task::spawn_blocking(move || {
        std::io::BufReader::new(console)
            .lines()
            .map_while(Result::ok)
            .any(|line| line.contains("VIP gold granted to Player"))
    });
    assert!(tokio::time::timeout(WAIT, answered).await.unwrap().unwrap());
}

/// Swings several times, so that one connects, and returns what arrives up to the death.
pub(super) async fn hunt(knight: &mut Player, [high, low]: [u8; 2]) -> Vec<Packet> {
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
pub(super) async fn until_experience(knight: &mut Player) -> (Vec<Packet>, ExperienceGained) {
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
    // A removal would take the corpse off the screen before its animation ends.
    assert!(before.iter().all(|packet| packet.code() != 0x14), "{before:?}");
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
    let (returned, entry) = enter_alone(&running).await;
    assert_eq!(
        (entry.experience, entry.next_level_experience, entry.points_to_assign),
        (100, 440, 5)
    );
    drop(returned);
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let restarted = start(&pool, "experience-restart", "", |config| config).await;
    let (_knight, entry) = enter_alone(&restarted).await;
    assert_eq!(
        (entry.experience, entry.next_level_experience, entry.points_to_assign),
        (100, 440, 5)
    );
}

/// A stat points rule that gives a Dark Knight two more points than the configured table.
const TWO_MORE_FOR_KNIGHTS: &str = "MUna.on_stat_points(function(level_up)
    if level_up.class.key == 'dark_knight' then
        return level_up.default_points + 2
    end
    return level_up.default_points
end)";

/// Ends the copied progression at level 3, so that startup prepares a few rows of the points table.
fn end_progression_at_level_three(generation: &Generation) {
    let profile = "profiles/repack-1.02i.toml";
    let original = std::fs::read_to_string(generation.path(profile)).unwrap();
    let mut rules = original.parse::<toml::Table>().unwrap();
    let progression = rules["progression"].as_table_mut().unwrap();
    progression.insert("maximum_level".into(), toml::Value::Integer(3));
    // A tier above the last level stops the load.
    for (_, class) in progression["stat_points"].as_table_mut().unwrap().iter_mut() {
        let tiers = class["by_level"].as_array_mut().unwrap();
        tiers.retain(|tier| tier["from_level"].as_integer().unwrap() <= 3);
    }
    generation.write(profile, &toml::to_string(&rules).unwrap());
}

/// The generation goes back too, since it is deleted when dropped.
async fn start_with_points_rule(pool: &PgPool, label: &str, rule: &str) -> (Running, Generation) {
    let generation = Generation::copy(label);
    end_progression_at_level_three(&generation);
    generation.write("scripts/points.luau", rule);
    let settings = format!(
        "[stat_points_module]\npath = '{}'\nsource_bytes = 65536\nmemory_bytes = 4194304\n\
         execution_milliseconds = 2000\npreparation_milliseconds = 60000\nmax_points = 100\n",
        generation.path("scripts/points.luau").display()
    );
    let running = start(pool, label, &settings, |config| generation.apply(config)).await;
    (running, generation)
}

#[sqlx::test]
async fn a_level_reached_in_play_gives_the_points_prepared_before_the_start(pool: PgPool) {
    seed_hunt(&pool).await;
    let (running, generation) = start_with_points_rule(&pool, "experience-points", TWO_MORE_FOR_KNIGHTS).await;
    // Without a reload, the file on disk no longer decides anything.
    generation.write("scripts/points.luau", "MUna.on_stat_points(function() return 1 end)");
    let (mut knight, entry, monster) = enter(&running).await;
    assert_eq!(entry.points_to_assign, 0);

    hunt(&mut knight, monster).await;
    let (before, _) = until_experience(&mut knight).await;

    let level = before
        .iter()
        .find_map(|packet| LevelUp::read(packet).unwrap())
        .expect("the level is told before the experience");
    assert_eq!((level.level, level.points_to_assign), (2, 7));
    let saved = tokio::time::timeout(WAIT, async {
        while stored(&pool).await != (2, 100, 7) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(saved.is_ok(), "stored {:?}", stored(&pool).await);
    drop(knight);
    let (_returned, entry) = enter_alone(&running).await;
    assert_eq!((entry.experience, entry.points_to_assign), (100, 7));
}

/// The hunting knight turned into a weak wizard, short of mana, whose Energy Ball alone fells the monster at once.
async fn seed_skill_hunt(pool: &PgPool) {
    seed_hunt(pool).await;
    for statement in [
        "UPDATE characters SET class = 'dark_wizard', strength = 28, energy = 2000, current_mana = 50",
        "INSERT INTO character_skills (character_id, position, skill_key, level)
         SELECT id, 0, 'energy_ball', 0 FROM characters WHERE name = 'Knight'",
    ] {
        sqlx::query(statement).execute(pool).await.unwrap();
    }
}

/// The current mana of each mana packet, in the order they arrived.
pub(super) fn mana_told(packets: &[Packet]) -> Vec<u16> {
    packets
        .iter()
        .map(Packet::as_bytes)
        .filter(|bytes| bytes.get(2..4) == Some(&[0x27, 0xff]))
        .map(|bytes| u16::from_be_bytes([bytes[4], bytes[5]]))
        .collect()
}

/// Each cast that reached the monster cost Energy Ball's one mana, and the level then filled the bar.
fn assert_paid_before_the_level_and_refilled_after(packets: &[Packet], max_mana: u16) {
    let is_level = |packet: &Packet| LevelUp::read(packet).unwrap().is_some();
    let at = packets.iter().position(is_level).expect("a level");
    let (before, after) = packets.split_at(at);
    // Counted from the first echo, past whatever the entry still had to tell.
    let cast = before.iter().position(|packet| packet.code() == 0x19).expect("an echo");
    let paid = mana_told(&before[cast..]);
    // Every accepted cast is echoed and paid, even one that misses, so one of the five is not always enough.
    let echoes = before.iter().filter(|packet| packet.code() == 0x19).count();
    assert!((1..=5).contains(&echoes), "{echoes} echoes");
    assert!(
        paid.iter().copied().eq((0..50).rev().take(echoes)),
        "{echoes} echoes, {paid:?}"
    );
    assert_eq!(mana_told(after), [max_mana]);
}

/// One Energy Ball fells the monster, so every echo but that of the killing one answers a reported miss.
fn assert_no_cast_reached_the_dead_monster(packets: &[Packet], [high, low]: [u8; 2]) {
    let is_death = |packet: &Packet| packet.code() == 0x17;
    assert_eq!(
        packets.iter().filter(|packet| is_death(packet)).count(),
        1,
        "{packets:?}"
    );
    let (alive, dead) = packets.split_at(packets.iter().position(is_death).expect("a death"));
    let echoes = |part: &[Packet]| part.iter().filter(|packet| packet.code() == 0x19).count();
    let missed = [0xd7, high, low, 0, 0];
    let misses = alive
        .iter()
        .filter(|packet| packet.as_bytes().get(2..7) == Some(&missed[..]))
        .count();
    assert_eq!((echoes(alive), echoes(dead)), (misses + 1, 0), "{packets:?}");
}

async fn character_skills(pool: &PgPool) -> Vec<(i16, String)> {
    sqlx::query_as("SELECT position, skill_key FROM character_skills ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn a_kill_by_a_skill_raises_one_level_that_is_saved_and_keeps_the_skill(pool: PgPool) {
    seed_skill_hunt(&pool).await;
    // No recovery pulse, so that only paying and levelling move the mana.
    let running = start(&pool, "experience-skill", "", delay_resources).await;
    let (mut wizard, entry, [high, low]) = enter(&running).await;
    // A dark wizard has 60 mana at 30 energy and 2 more for each point above.
    assert_eq!((entry.mana, entry.max_mana), (50, 4000));
    let cast = || Packet::encrypted_short(0x19, &[ENERGY_BALL, high, low]).unwrap();

    wizard
        .client
        .send_sequence([cast(), cast(), cast(), cast(), cast()])
        .await;
    let (before, gained) = until_experience(&mut wizard).await;

    let levels: Vec<_> = before
        .iter()
        .filter_map(|packet| LevelUp::read(packet).unwrap())
        .map(|level| (level.level, level.max_mana))
        .collect();
    // Each level of a dark wizard adds 2 mana.
    assert_eq!(levels, [(2, 4002)]);
    assert_paid_before_the_level_and_refilled_after(&before, 4002);
    assert_no_cast_reached_the_dead_monster(&before, [high, low]);
    assert!(gained.experience > 0 && gained.damage > 0, "{gained:?}");
    wizard
        .client
        .expect_none_of(&[0x16, 0x19, 0x27, 0xf3], Duration::from_millis(400))
        .await;
    let saved = tokio::time::timeout(WAIT, async {
        while stored(&pool).await != (2, 100, 5) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
    assert!(saved.is_ok(), "stored {:?}", stored(&pool).await);
    // Read before returning, since an entry could make up a missing starting skill.
    assert_eq!(character_skills(&pool).await, [(0, "energy_ball".to_owned())]);

    drop(wizard);
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let entry = EnterWorld::read(&returned.client.receive().await).unwrap().unwrap();
    assert_eq!((entry.experience, entry.points_to_assign), (100, 5));
    returned.client.receive().await;
    let skills = returned.client.receive().await;
    assert_eq!(&skills.as_bytes()[2..5], &[0xf3, 0x11, 1]);
    assert_eq!(skills.as_bytes()[6], ENERGY_BALL);
}

/// Quick enough for a replacement to take over from a killed world within the wait.
const QUICK_TAKEOVER: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 3\n";

/// The server process of the save that waits for `blocker`, once there is one.
async fn level_save_blocked_by(pool: &PgPool, blocker: i32) -> i32 {
    let waiting = "SELECT pid FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)) AND query LIKE '%level%'";
    tokio::time::timeout(WAIT, async {
        loop {
            let found = sqlx::query_scalar(waiting).bind(blocker).fetch_optional(pool).await;
            if let Some(pid) = found.unwrap() {
                return pid;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the level is waiting to be saved")
}

async fn wait_until_ended(pool: &PgPool, backend: i32) {
    tokio::time::timeout(WAIT, async {
        while sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT FROM pg_stat_activity WHERE pid = $1)")
            .bind(backend)
            .fetch_one(pool)
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the abandoned save ends");
}

#[sqlx::test]
async fn a_world_killed_before_a_level_is_saved_returns_the_last_saved_progress(pool: PgPool) {
    seed_hunt(&pool).await;
    sqlx::query("UPDATE characters SET experience = 50, unspent_stat_points = 3 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let mut running = start(&pool, "experience-crash", QUICK_TAKEOVER, |config| config).await;
    let (mut knight, _, monster) = enter(&running).await;
    let mut lock = pool.begin().await.unwrap();
    // Reads go on, and every write of a character waits.
    sqlx::query("LOCK TABLE characters IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *lock)
        .await
        .unwrap();
    hunt(&mut knight, monster).await;
    let (before, _) = until_experience(&mut knight).await;
    assert!(before.iter().any(|packet| LevelUp::read(packet).unwrap().is_some()));
    let save = level_save_blocked_by(&pool, blocker).await;

    running.child.kill().expect("SIGKILL");
    assert!(!wait_for_exit(&mut running).success());
    lock.commit().await.unwrap();
    wait_until_ended(&pool, save).await;

    assert_eq!(stored(&pool).await, (1, 50, 3));
    let restarted = start(&pool, "experience-after-crash", QUICK_TAKEOVER, |config| config).await;
    let (_knight, entry) = enter_alone(&restarted).await;
    assert_eq!(
        (entry.experience, entry.next_level_experience, entry.points_to_assign),
        (50, 100, 3)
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

#[sqlx::test]
async fn a_point_spent_after_a_level_stays_spent_through_later_saves_and_a_restart(pool: PgPool) {
    still_monsters(&pool, 2).await;
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let mut running = start(&pool, "experience-spend", "", |config| config).await;
    let (mut knight, monsters) = enter_among(&running, 2).await;
    hunt(&mut knight, monsters[0]).await;
    until_experience(&mut knight).await;

    spend_strength(&mut knight).await;
    // A second death and its level must not bring the spent point back.
    hunt(&mut knight, monsters[1]).await;
    until_experience(&mut knight).await;
    spend_strength(&mut knight).await;
    drop(knight);
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());

    assert_eq!(grown(&pool).await, (3, 440, 2002, 8));
    let restarted = start(&pool, "experience-spent", "", |config| config).await;
    let (_knight, entry, _) = enter(&restarted).await;
    assert_eq!((entry.strength, entry.points_to_assign), (2002, 8));
}

async fn wait_for_grown(pool: &PgPool, expected: (i32, i64, i32, i32)) {
    let reached = tokio::time::timeout(WAIT, async {
        while grown(pool).await != expected {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(reached.await.is_ok(), "stored {:?}", grown(pool).await);
}

async fn run_sql(pool: &PgPool, statements: &'static str) {
    sqlx::raw_sql(statements).execute(pool).await.unwrap();
}

/// A level that cannot be stored yet must not reach the database through a spent point.
#[sqlx::test]
async fn a_spent_point_never_stores_a_level_without_its_experience(pool: PgPool) {
    seed_hunt(&pool).await;
    let settings = "[presence]\nsave_interval_seconds = 1";
    let mut running = start(&pool, "experience-coherent", settings, |config| config).await;
    let (mut knight, _, monster) = enter(&running).await;
    run_sql(
        &pool,
        "CREATE FUNCTION refuse_experience() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'refused'; END $$;
         CREATE TRIGGER refuse_experience BEFORE UPDATE ON characters FOR EACH ROW
             WHEN (NEW.experience <> OLD.experience) EXECUTE FUNCTION refuse_experience();",
    )
    .await;
    hunt(&mut knight, monster).await;
    until_experience(&mut knight).await;

    spend_strength(&mut knight).await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(grown(&pool).await, (1, 0, 2000, 0));

    // The same write now commits without its answer arriving.
    run_sql(
        &pool,
        "CREATE FUNCTION slow_level() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_sleep(7); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_level AFTER UPDATE ON characters DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW WHEN (NEW.level <> OLD.level) EXECUTE FUNCTION slow_level();
         DROP TRIGGER refuse_experience ON characters;",
    )
    .await;
    wait_for_grown(&pool, (2, 100, 2001, 4)).await;
    run_sql(&pool, "DROP TRIGGER slow_level ON characters").await;
    spend_strength(&mut knight).await;
    wait_for_grown(&pool, (2, 100, 2002, 3)).await;
    drop(knight);
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    assert_eq!(grown(&pool).await, (2, 100, 2002, 3));
}

async fn spend_strength(knight: &mut Player) {
    knight.client.send(Packet::short(0xf3, &[6, 0]).unwrap()).await;
    let answer = loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0xf3 {
            break packet;
        }
    };
    assert_eq!(answer.as_bytes()[4], 0x10, "{answer:?}");
}

/// Level, experience, strength and free points as stored.
async fn grown(pool: &PgPool) -> (i32, i64, i32, i32) {
    sqlx::query_as("SELECT level, experience, strength, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A rate so low that only the VIP bonus is worth a whole point.
fn faint_experience(label: &str) -> Generation {
    experience_with_gold(label, "0.000001")
}

/// A world at `rate` whose gold package doubles what a rate of one pays.
fn experience_with_gold(label: &str, rate: &str) -> Generation {
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    let rated = shipped.replacen(
        "monster_multiplier = 1000.0",
        &format!("monster_multiplier = {rate}"),
        1,
    );
    generation.write("profiles/repack-1.02i.toml", &rated);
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

#[sqlx::test]
async fn a_grant_given_while_entering_counts_for_the_first_death(pool: PgPool) {
    seed_hunt(&pool).await;
    let generation = faint_experience("experience-grant-entering");
    let mut running = start(&pool, "experience-grant-entering", "", |config| {
        with_vip(&generation, config)
    })
    .await;
    let mut knight = Player::login(&running, "Player", false).await;
    // Holds the entry after it read the grants and before the character is in play.
    let mut entering = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE character_skills IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *entering)
        .await
        .unwrap();
    knight.select("Knight").await;
    wait_for_blocked_skills(&pool).await;

    grant_by_console(&mut running).await;
    entering.commit().await.unwrap();
    EnterWorld::read(&knight.client.receive().await).unwrap().unwrap();
    let monster = monster_beside(&mut knight).await;
    hunt(&mut knight, monster).await;
    let (_, gained) = until_experience(&mut knight).await;

    assert!((14..=20).contains(&gained.experience), "{gained:?}");
}

async fn wait_for_blocked_skills(pool: &PgPool) {
    let blocked = "SELECT EXISTS (SELECT 1 FROM pg_stat_activity
         WHERE datname = current_database() AND wait_event_type = 'Lock' AND query ILIKE '%character_skills%')";
    let waiting = tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(blocked).fetch_one(pool).await.unwrap() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    assert!(waiting.is_ok(), "the entry never reached its skills");
}

#[sqlx::test]
async fn a_return_whose_grants_cannot_be_read_earns_without_the_bonus(pool: PgPool) {
    still_monsters(&pool, 2).await;
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let generation = experience_with_gold("experience-vip-lost-on-return", "1.0");
    let mut running = start(&pool, "experience-vip-lost-on-return", "", |config| {
        with_vip(&generation, config)
    })
    .await;
    grant_by_console(&mut running).await;
    let (mut knight, monsters) = enter_among(&running, 2).await;
    hunt(&mut knight, monsters[0]).await;
    let (_, with_gold) = until_experience(&mut knight).await;
    // The rate and the bonus each pay the base: 14 to 20 for a Budge Dragon.
    assert!((28..=40).contains(&with_gold.experience), "{with_gold:?}");

    back_to_the_selection(&mut knight).await;
    sqlx::query("ALTER TABLE account_vip_grants RENAME TO account_vip_grants_unreadable")
        .execute(&pool)
        .await
        .unwrap();
    knight.select("Knight").await;
    hunt(&mut knight, monsters[1]).await;
    let (_, without) = until_experience(&mut knight).await;

    assert!((14..=20).contains(&without.experience), "{without:?}");
}

async fn back_to_the_selection(knight: &mut Player) {
    knight
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0xf1 && packet.body() == [2, 1] {
            return;
        }
    }
}

/// A trip that asks for the level the knight reaches by this kill, so only the live level opens it.
fn trip_for_level_two(label: &str) -> (Generation, String) {
    let generation = Generation::copy(label);
    generation.write(
        "scripts/trip.luau",
        "MUna.on_command('move', function(player, command)
            if player.level < 2 then
                return command:deny('You must be level 2 to travel.')
            end
            return command:allow_with_zen_cost(0)
        end)",
    );
    let settings = format!(
        "[commands.move]\nmodule='{}'\nmemory_bytes=1048576\nexecution_milliseconds=1000\n[commands.move.travel]\nenabled=true\n[commands.move.travel.arrivals]\nnoria={{x=175,y=112}}\n",
        generation.path("scripts/trip.luau").display()
    );
    (generation, settings)
}

#[sqlx::test]
async fn a_level_reached_in_play_opens_the_trip_that_asks_for_it(pool: PgPool) {
    seed_hunt(&pool).await;
    let (generation, trip) = trip_for_level_two("experience-travel");
    let running = start(&pool, "experience-travel", &trip, |config| generation.apply(config)).await;
    let (mut knight, _, monster) = enter(&running).await;
    hunt(&mut knight, monster).await;
    until_experience(&mut knight).await;

    knight
        .client
        .send(Packet::short(0x00, b"Knight\0\0\0\0/move noria\0").unwrap())
        .await;

    let answer = loop {
        let packet = knight.client.receive().await;
        if matches!(packet.code(), 0x0d | 0x1c) {
            break packet;
        }
    };
    assert_eq!(answer.code(), 0x1c, "the trip was refused: {answer:?}");
}

#[sqlx::test]
async fn a_grant_given_by_the_console_while_playing_counts_at_once(pool: PgPool) {
    seed_hunt(&pool).await;
    let generation = faint_experience("experience-grant-in-play");
    let mut running = start(&pool, "experience-grant-in-play", "", |config| {
        with_vip(&generation, config)
    })
    .await;
    let (mut knight, _, monster) = enter(&running).await;

    grant_by_console(&mut running).await;
    hunt(&mut knight, monster).await;
    let (_, gained) = until_experience(&mut knight).await;

    // The bonus alone pays the base: 14 and up to half as much again for a Budge Dragon.
    assert!((14..=20).contains(&gained.experience), "{gained:?}");
}

#[sqlx::test]
async fn a_character_enters_without_the_bonus_when_the_grants_cannot_be_read(pool: PgPool) {
    seed_hunt(&pool).await;
    sqlx::query("ALTER TABLE account_vip_grants RENAME TO account_vip_grants_unreadable")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "experience-grants-unreadable", "", |config| config).await;

    let (_knight, entry, _) = enter(&running).await;

    assert_eq!(entry.experience, 0);
}

/// Enters beside several monsters and returns their object numbers.
pub(super) async fn enter_among(running: &Running, count: usize) -> (Player, Vec<[u8; 2]>) {
    let mut knight = Player::login(running, "Player", false).await;
    knight.select("Knight").await;
    EnterWorld::read(&knight.client.receive().await).unwrap().unwrap();
    loop {
        let packet = knight.client.receive().await;
        if packet.code() == 0x13 {
            let bytes = packet.as_bytes();
            let keys = (0..usize::from(bytes[4]))
                .map(|index| [bytes[5 + 16 * index] & 0x7f, bytes[6 + 16 * index]])
                .collect::<Vec<_>>();
            assert_eq!(keys.len(), count, "{packet:?}");
            return (knight, keys);
        }
    }
}

/// A rule that answers the startup samples and does `in_play` for any other monster.
pub(super) fn rule_that_in_play(in_play: &str) -> String {
    format!(
        "MUna.on_monster_experience(function(kill, classes)
            if kill.monster_level ~= 6 then {in_play} end
            local party = kill.mode == 'party'
            local shares = {{}}
            for _, member in if party then kill.party_members else kill.contributions do
                shares[#shares + 1] = {{ recipient = member.recipient, base_experience = 1 }}
            end
            return {{ shares = shares, party_total = if party then 1 else nil }}
        end)"
    )
}

/// Keeps the worker busy for as long as the budget lets it.
const NEVER_ENDS: &str = "while true do end";

/// The generation goes back too, since it is deleted when dropped.
async fn start_with_rule(pool: &PgPool, label: &str, rule: &str, limits: &str) -> (Running, Generation) {
    let generation = Generation::copy(label);
    generation.write("scripts/monster_experience.luau", rule);
    let settings = format!("[limits.monster_experience]\n{limits}\n[log]\ndirectory = \"logs\"\n");
    let running = start(pool, label, &settings, |config| generation.apply(config)).await;
    (running, generation)
}

async fn kill_all(knight: &mut Player, monsters: &[[u8; 2]]) {
    for &monster in monsters {
        hunt(knight, monster).await;
    }
}

async fn stopped_log(mut running: Running) -> String {
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    written_log(&running)
}

#[sqlx::test]
async fn a_rule_that_fails_grants_nothing_and_is_recorded(pool: PgPool) {
    seed_hunt(&pool).await;
    let rule = rule_that_in_play("error('broken rule')");
    let (running, _generation) = start_with_rule(&pool, "experience-broken", &rule, "").await;
    let (mut knight, _, monster) = enter(&running).await;

    hunt(&mut knight, monster).await;

    knight.client.expect_no_opcode(0x16, Duration::from_millis(1500)).await;
    let log = stopped_log(running).await;
    assert!(log.contains("kill closed without experience"), "{log}");
    assert!(log.contains("broken rule"), "{log}");
    assert_eq!(stored(&pool).await, (1, 0, 0));
}

#[sqlx::test]
async fn a_full_queue_grants_nothing_to_the_kill_it_refuses(pool: PgPool) {
    still_monsters(&pool, 3).await;
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let limits = "queue_capacity = 1\nproposal_milliseconds = 4000\nexecution_milliseconds = 3500";
    let (running, _generation) =
        start_with_rule(&pool, "experience-queue", &rule_that_in_play(NEVER_ENDS), limits).await;
    let (mut knight, monsters) = enter_among(&running, 3).await;

    // The worker holds the first, the queue the second, and the third finds no room.
    kill_all(&mut knight, &monsters).await;

    knight.client.expect_no_opcode(0x16, Duration::from_millis(500)).await;
    let log = stopped_log(running).await;
    assert!(log.contains("the experience queue is full"), "{log}");
    assert_eq!(stored(&pool).await, (1, 0, 0));
}

#[sqlx::test]
async fn a_death_beyond_those_awaited_grants_nothing_and_is_recorded(pool: PgPool) {
    still_monsters(&pool, 2).await;
    seed(&pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = 2000, agility = 2000 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let limits = "pending_capacity = 1\nproposal_milliseconds = 4000\nexecution_milliseconds = 3500";
    let (running, _generation) =
        start_with_rule(&pool, "experience-crowded", &rule_that_in_play(NEVER_ENDS), limits).await;
    let (mut knight, monsters) = enter_among(&running, 2).await;

    kill_all(&mut knight, &monsters).await;

    knight.client.expect_no_opcode(0x16, Duration::from_millis(500)).await;
    let log = stopped_log(running).await;
    assert!(log.contains("too many deaths await experience"), "{log}");
    assert_eq!(stored(&pool).await, (1, 0, 0));
}

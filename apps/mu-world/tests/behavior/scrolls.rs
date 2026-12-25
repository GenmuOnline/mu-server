//! What a player sees and keeps after using a scroll.

use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::experience::{enter as enter_hunt, hunt, seed_hunt, until_experience};
use crate::login::{log_text, start};
use crate::program::{Running, type_into, wait_for_exit};
use crate::skills::items_without_the_scroll;
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, seed};

/// The first cell of the backpack as the client numbers it.
const FIRST_CELL: u8 = 12;
const NOTHING_USED: [u8; 7] = [0xc1, 7, 0x26, 0xfd, 0, 40, 0];
/// What the original says when the scroll does not fit the character: no cell is cleared.
const UNFIT: [u8; 5] = [0xc1, 5, 0x28, 0xff, 1];
const FIRE_BALL_ADDED: [u8; 8] = [0xc1, 8, 0xf3, 0x11, 0xfe, 1, 4, 0];
const SCROLL_REMOVED: [u8; 5] = [0xc1, 5, 0x28, FIRST_CELL, 1];
const BOTH_BALLS_LISTED: [u8; 11] = [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 4, 4];
const EMPTY_BACKPACK: [u8; 6] = [0xc4, 0, 6, 0xf3, 0x10, 0];
const ENERGY: u8 = 3;

async fn put_scroll(pool: &PgPool, name: &str, cell: i16) {
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', $2, 'scroll_of_fire_ball', 0, 1 FROM characters WHERE name = $1",
    )
    .bind(name)
    .bind(cell)
    .execute(pool)
    .await
    .unwrap();
}

/// A hurt level 1 character of this class holding the scroll in the first backpack cell.
async fn seed_student(pool: &PgPool, class: &str, energy: i32) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET class = $1, energy = $2, current_health = 40, current_mana = 1")
        .bind(class)
        .bind(energy)
        .execute(pool)
        .await
        .unwrap();
    put_scroll(pool, "Knight", 0).await;
}

async fn playing(pool: &PgPool, label: &str) -> (Running, Player) {
    let running = start(pool, label, "", |config| config).await;
    let player = enter(&running).await;
    (running, player)
}

/// Enters and returns once the entry, the inventory and the skill list arrived.
async fn enter(running: &Running) -> Player {
    let mut player = Player::login(running, "Player", false).await;
    player.select("Knight").await;
    skill_list_on_entry(&mut player).await;
    player
}

async fn skill_list_on_entry(player: &mut Player) -> Vec<u8> {
    assert_eq!(&player.client.receive().await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&player.client.receive().await.as_bytes()[3..5], &[0xf3, 0x10]);
    let list = player.client.receive().await;
    assert_eq!(&list.as_bytes()[2..4], &[0xf3, 0x11]);
    list.as_bytes().to_vec()
}

async fn use_item(player: &mut Player, slot: u8, target: u8) {
    let request = Packet::encrypted_short(0x26, &[slot, target, 0]).unwrap();
    player.client.send(request).await;
}

/// The next packet that is not mana or AG returning by itself.
async fn answer(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        if packet.code() != 0x27 {
            return packet.as_bytes().to_vec();
        }
    }
}

fn saved(skills: &[(i16, &str)]) -> Vec<(i16, String)> {
    skills
        .iter()
        .map(|&(position, key)| (position, key.to_owned()))
        .collect()
}

fn both_balls() -> Vec<(i16, String)> {
    saved(&[(0, "energy_ball"), (1, "fire_ball")])
}

async fn saved_skills(pool: &PgPool) -> Vec<(i16, String)> {
    sqlx::query_as("SELECT position, skill_key FROM character_skills ORDER BY position")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn scrolls(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The use is refused and both the scroll and the saved skills stay as they were.
async fn assert_keeps_the_scroll(pool: &PgPool, player: &mut Player, expected: &[u8]) {
    let skills = saved_skills(pool).await;
    let held = scrolls(pool).await;
    use_item(player, FIRST_CELL, 0).await;
    assert_eq!(answer(player).await, expected);
    assert_eq!(scrolls(pool).await, held);
    assert_eq!(saved_skills(pool).await, skills);
}

#[sqlx::test]
async fn a_dark_wizard_learns_fire_ball_and_the_scroll_is_spent(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (running, mut player) = playing(&pool, "scroll-learn").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(answer(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(answer(&mut player).await, SCROLL_REMOVED);
    assert_eq!(scrolls(&pool).await, 0);
    assert_eq!(saved_skills(&pool).await, both_balls());
    drop(player);
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let list = skill_list_on_entry(&mut returned).await;
    assert_eq!(list, BOTH_BALLS_LISTED);
}

#[sqlx::test]
async fn a_magic_gladiator_learns_fire_ball(pool: PgPool) {
    seed_student(&pool, "magic_gladiator", 40).await;
    let (_running, mut player) = playing(&pool, "scroll-gladiator").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(answer(&mut player).await, [0xc1, 8, 0xf3, 0x11, 0xfe, 0, 4, 0]);
    assert_eq!(answer(&mut player).await, SCROLL_REMOVED);
}

#[sqlx::test]
async fn a_scroll_asks_for_the_energy_of_its_skill(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 39).await;
    let (_running, mut player) = playing(&pool, "scroll-energy").await;

    assert_keeps_the_scroll(&pool, &mut player, &NOTHING_USED).await;
}

fn energy_point() -> Packet {
    Packet::short(0xf3, &[6, ENERGY]).unwrap()
}

async fn spend_energy(player: &mut Player) {
    player.client.send(energy_point()).await;
    assert_eq!(next_of_code(player, 0xf3).await[3..5], [6, 0x10 | ENERGY]);
}

/// Energy and free points as stored, which a world killed now would come back with.
async fn saved_energy(pool: &PgPool) -> (i32, i32) {
    sqlx::query_as("SELECT energy, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A wizard one point short of the energy of Fire Ball, holding its scroll.
async fn seed_student_short_of_energy(pool: &PgPool, free: i32) {
    seed_student(pool, "dark_wizard", 39).await;
    sqlx::query("UPDATE characters SET unspent_stat_points = $1")
        .bind(free)
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn an_energy_point_spent_in_play_lets_the_scroll_teach(pool: PgPool) {
    seed_student_short_of_energy(&pool, 1).await;
    let (_running, mut player) = playing(&pool, "scroll-spent-energy").await;
    assert_keeps_the_scroll(&pool, &mut player, &NOTHING_USED).await;

    spend_energy(&mut player).await;
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_scroll_is_not_spent_on_energy_that_could_not_be_saved(pool: PgPool) {
    seed_student_short_of_energy(&pool, 1).await;
    let logged = "[log]\nlevel = \"debug\"\ndirectory = \"logs\"";
    let running = start(&pool, "scroll-unsaved-energy", logged, |config| config).await;
    let mut player = enter(&running).await;
    // Each test has its own database, so the constraint cannot reach another one.
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_spending CHECK (unspent_stat_points > 0)")
        .execute(&pool)
        .await
        .unwrap();
    spend_energy(&mut player).await;
    wait_for_log(&running, "cannot save a spent point yet").await;

    use_item(&mut player, FIRST_CELL, 0).await;
    let outcome = use_outcome(&mut player).await;

    // Read while the player is still inside: leaving would write the point and hide the gap.
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));
    assert_eq!((scrolls(&pool).await, saved_energy(&pool).await), (1, (39, 1)));
    assert_eq!(outcome, NOTHING_USED);

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_spending")
        .execute(&pool)
        .await
        .unwrap();
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(saved_energy(&pool).await, (40, 0));
    assert_eq!(scrolls(&pool).await, 0);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

/// Vitality, energy and free points as stored.
async fn saved_vitality_and_energy(pool: &PgPool) -> (i32, i32, i32) {
    sqlx::query_as("SELECT vitality, energy, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn an_unsaved_point_the_skill_does_not_ask_for_does_not_hold_back_the_scroll(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    sqlx::query("UPDATE characters SET unspent_stat_points = 1")
        .execute(&pool)
        .await
        .unwrap();
    let logged = "[log]\ndirectory = \"logs\"";
    let mut running = start(&pool, "scroll-unsaved-vitality", logged, |config| config).await;
    let mut player = enter(&running).await;
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_spending CHECK (unspent_stat_points > 0)")
        .execute(&pool)
        .await
        .unwrap();
    let vitality_point = Packet::short(0xf3, &[6, 2]).unwrap();
    player.client.send(vitality_point).await;
    assert_eq!(next_of_code(&mut player, 0xf3).await[3..5], [6, 0x12]);
    wait_for_log(&running, "cannot save a spent point yet").await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(answer(&mut player).await, SCROLL_REMOVED);
    assert_eq!(saved_vitality_and_energy(&pool).await, (25, 40, 1));
    assert_eq!((scrolls(&pool).await, saved_skills(&pool).await), (0, both_balls()));

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_spending")
        .execute(&pool)
        .await
        .unwrap();
    // The exit save carries the point that was left pending.
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    assert_eq!(saved_vitality_and_energy(&pool).await, (26, 40, 0));
}

#[sqlx::test]
async fn a_use_that_finds_the_selection_lost_stops_spending_and_closes(pool: PgPool) {
    seed_student_short_of_energy(&pool, 2).await;
    let running = start(&pool, "scroll-lost-selection", NO_RETRY_WITHIN_THE_WAIT, |config| {
        config
    })
    .await;
    let mut player = enter(&running).await;
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_spending CHECK (energy = 39)")
        .execute(&pool)
        .await
        .unwrap();
    spend_energy(&mut player).await;
    wait_for_log(&running, "cannot save a spent point yet").await;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await
        .unwrap();

    // Sent together, so that the second point is already asked when the use finds the loss.
    let scroll = Packet::encrypted_short(0x26, &[FIRST_CELL, 0, 0]).unwrap();
    player.client.send_sequence([scroll, energy_point()]).await;
    // The refusals may or may not arrive before the close; a spent point must never.
    tokio::time::timeout(WAIT, async {
        while let Some(packet) = player.client.next().await {
            if let [0xc1, _, 0xf3, 6, result, ..] = packet.as_bytes() {
                assert_eq!(*result, 0, "a point was spent: {packet:?}");
            }
        }
    })
    .await
    .expect("the connection closes");
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));
    assert_eq!((scrolls(&pool).await, saved_energy(&pool).await), (1, (39, 2)));
}

/// The failed level save is retried after this, so only the use can be what closes the connection.
const NO_RETRY_WITHIN_THE_WAIT: &str =
    "[registry]\nrenew_seconds = 60\ntakeover_seconds = 120\n[log]\ndirectory = \"logs\"\n";

/// A level 1 wizard beside a monster, holding a scroll whose skill asks for level 2 and already refused it.
async fn student_of_level_two(pool: &PgPool, label: &str, settings: &str) -> (Generation, Running, Player, [u8; 2]) {
    seed_hunt(pool).await;
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 40")
        .execute(pool)
        .await
        .unwrap();
    put_scroll(pool, "Knight", 0).await;
    // No packaged skill asks for a level, so this generation makes Fire Ball ask for the second.
    let generation = Generation::copy(label);
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    let demanding = skills.replace("requires = { energy = 40 }", "requires = { level = 2, energy = 40 }");
    generation.write("content/skills.toml", &demanding);
    let running = start(pool, label, settings, |config| generation.apply(config)).await;
    let (mut player, _, monster) = enter_hunt(&running).await;
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(next_of_code(&mut player, 0x26).await[3], 0xfd);
    (generation, running, player, monster)
}

/// The answer to a use, past the life and mana that a level or a monster change.
async fn use_outcome(player: &mut Player) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        let bytes = packet.as_bytes();
        if packet.code() == 0x28
            || (packet.code() == 0x26 && bytes[3] == 0xfd)
            || bytes.get(2..4) == Some(&[0xf3, 0x11])
        {
            return bytes.to_vec();
        }
    }
}

async fn saved_level(pool: &PgPool) -> (i32, i64) {
    sqlx::query_as("SELECT level, experience FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

pub(super) async fn wait_for_log(running: &Running, line: &str) {
    tokio::time::timeout(WAIT, async {
        while !log_text(running).contains(line) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the world must log it");
}

async fn refuse_levels(pool: &PgPool) {
    // Each test has its own database, so the constraint cannot reach another one.
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_level CHECK (level = 1)")
        .execute(pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn a_level_reached_in_play_lets_the_scroll_that_asks_for_it_teach(pool: PgPool) {
    let (_generation, _running, mut player, monster) = student_of_level_two(&pool, "scroll-level", "").await;
    hunt(&mut player, monster).await;
    until_experience(&mut player).await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(saved_level(&pool).await, (2, 100));
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_scroll_is_not_spent_on_a_level_that_could_not_be_saved(pool: PgPool) {
    let (_generation, _running, mut player, monster) = student_of_level_two(&pool, "scroll-unsaved-level", "").await;
    refuse_levels(&pool).await;
    hunt(&mut player, monster).await;
    until_experience(&mut player).await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await[2..4], [0x26, 0xfd]);
    // Read while the player is still inside: leaving would write the level and hide the gap.
    assert_eq!((scrolls(&pool).await, saved_level(&pool).await), (1, (1, 0)));
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_level")
        .execute(&pool)
        .await
        .unwrap();
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!((scrolls(&pool).await, saved_level(&pool).await), (0, (2, 100)));
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_scroll_that_finds_the_selection_lost_while_saving_the_level_is_kept_and_closes(pool: PgPool) {
    let (_generation, running, mut player, monster) =
        student_of_level_two(&pool, "scroll-lost-level", NO_RETRY_WITHIN_THE_WAIT).await;
    refuse_levels(&pool).await;
    hunt(&mut player, monster).await;
    until_experience(&mut player).await;
    // The save the level asked for has failed, so the next one is far off.
    wait_for_log(&running, "cannot save position, retrying").await;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await
        .unwrap();

    use_item(&mut player, FIRST_CELL, 0).await;

    tokio::time::timeout(WAIT, async { while player.client.next().await.is_some() {} })
        .await
        .expect("the connection closes");
    assert_eq!((scrolls(&pool).await, saved_level(&pool).await), (1, (1, 0)));
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));

    // A return within the grace must not bring back the level that was never saved.
    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_level")
        .execute(&pool)
        .await
        .unwrap();
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let entry = EnterWorld::read(&returned.client.receive().await).unwrap().unwrap();
    assert_eq!(entry.experience, 0);
    assert_eq!(saved_level(&pool).await, (1, 0));
}

#[sqlx::test]
async fn a_skill_whose_level_is_already_saved_is_learned_while_a_newer_one_cannot_be(pool: PgPool) {
    seed_hunt(&pool).await;
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 40")
        .execute(&pool)
        .await
        .unwrap();
    put_scroll(&pool, "Knight", 0).await;
    let running = start(&pool, "scroll-original-unsaved-level", "", |config| config).await;
    let (mut player, _, monster) = enter_hunt(&running).await;
    refuse_levels(&pool).await;
    hunt(&mut player, monster).await;
    until_experience(&mut player).await;

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(use_outcome(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!((scrolls(&pool).await, saved_level(&pool).await), (0, (1, 0)));
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_dark_knight_keeps_the_scroll(pool: PgPool) {
    seed_student(&pool, "dark_knight", 100).await;
    let (_running, mut player) = playing(&pool, "scroll-knight").await;

    assert_keeps_the_scroll(&pool, &mut player, &UNFIT).await;
}

// MyDll lets a Dark Lord hold Fire Ball, but the scroll's own classes refuse it.
#[sqlx::test]
async fn a_dark_lord_keeps_the_scroll(pool: PgPool) {
    seed_student(&pool, "dark_lord", 100).await;
    let (_running, mut player) = playing(&pool, "scroll-lord").await;

    assert_keeps_the_scroll(&pool, &mut player, &UNFIT).await;
}

#[sqlx::test]
async fn a_second_scroll_of_a_known_skill_is_kept(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    put_scroll(&pool, "Knight", 1).await;
    let (_running, mut player) = playing(&pool, "scroll-known").await;
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(answer(&mut player).await, FIRE_BALL_ADDED);
    assert_eq!(answer(&mut player).await, SCROLL_REMOVED);

    use_item(&mut player, FIRST_CELL + 1, 0).await;

    assert_eq!(answer(&mut player).await, UNFIT);
    assert_eq!(scrolls(&pool).await, 1);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_full_skill_list_keeps_the_scroll(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let generation = Generation::copy("scroll-full-list");
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    generation.write("content/skills.toml", &skills.replace("places = 20", "places = 1"));
    let (_running, mut player) = {
        let running = start(&pool, "scroll-full-list", "", |config| generation.apply(config)).await;
        let player = enter(&running).await;
        (running, player)
    };

    assert_keeps_the_scroll(&pool, &mut player, &UNFIT).await;
}

#[sqlx::test]
async fn two_uses_of_one_scroll_teach_once(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (_running, mut player) = playing(&pool, "scroll-twice").await;

    use_item(&mut player, FIRST_CELL, 0).await;
    use_item(&mut player, FIRST_CELL, 0).await;

    let mut answers = vec![answer(&mut player).await, answer(&mut player).await];
    answers.push(answer(&mut player).await);
    answers.sort();
    let mut expected = vec![FIRE_BALL_ADDED.to_vec(), SCROLL_REMOVED.to_vec(), NOTHING_USED.to_vec()];
    expected.sort();
    assert_eq!(answers, expected);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_scroll_used_on_itself_is_kept(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (_running, mut player) = playing(&pool, "scroll-target").await;

    use_item(&mut player, FIRST_CELL, FIRST_CELL).await;

    assert_eq!(answer(&mut player).await, NOTHING_USED);
    assert_eq!(scrolls(&pool).await, 1);
}

#[sqlx::test]
async fn a_locked_character_keeps_the_scroll(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (_running, mut player) = playing(&pool, "scroll-locked").await;
    sqlx::query("UPDATE characters SET has_items_locked = true")
        .execute(&pool)
        .await
        .unwrap();

    assert_keeps_the_scroll(&pool, &mut player, &NOTHING_USED).await;
}

#[sqlx::test]
async fn a_failed_write_keeps_the_scroll_and_the_next_use_learns(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (_running, mut player) = playing(&pool, "scroll-failed-write").await;
    sqlx::raw_sql(
        "CREATE FUNCTION refuse_skill() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'simulated failure'; END $$;
         CREATE TRIGGER refuse_skill BEFORE INSERT ON character_skills
             FOR EACH ROW EXECUTE FUNCTION refuse_skill();",
    )
    .execute(&pool)
    .await
    .unwrap();
    assert_keeps_the_scroll(&pool, &mut player, &NOTHING_USED).await;

    sqlx::raw_sql("DROP TRIGGER refuse_skill ON character_skills")
        .execute(&pool)
        .await
        .unwrap();
    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(answer(&mut player).await, FIRE_BALL_ADDED);
}

/// Waits until some session of this test is stuck behind the transaction of `blocker`.
async fn wait_until_blocked_by(pool: &PgPool, blocker: i32) {
    tokio::time::timeout(WAIT, async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)))",
            )
            .bind(blocker)
            .fetch_one(pool)
            .await
            .unwrap();
            if blocked {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the use did not reach the locked scroll");
}

async fn wait_until_gone(pool: &PgPool, scroll: &str) {
    tokio::time::timeout(WAIT, async {
        while sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT FROM items WHERE id = $1::uuid)")
            .bind(scroll)
            .fetch_one(pool)
            .await
            .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the use never finished after the lock was released");
}

#[sqlx::test]
async fn a_cut_in_the_middle_of_a_use_spends_the_scroll_and_the_return_lists_the_skill(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (running, mut player) = playing(&pool, "scroll-and-cut").await;
    let scroll: String = sqlx::query_scalar("SELECT id::text FROM items")
        .fetch_one(&pool)
        .await
        .unwrap();
    let mut lock = pool.begin().await.unwrap();
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM items WHERE id = $1::uuid FOR UPDATE")
        .bind(&scroll)
        .fetch_one(&mut *lock)
        .await
        .unwrap();

    use_item(&mut player, FIRST_CELL, 0).await;
    wait_until_blocked_by(&pool, blocker).await;
    player.client.expect_silence(Duration::from_millis(200)).await;
    drop(player);
    lock.commit().await.unwrap();
    wait_until_gone(&pool, &scroll).await;

    let rows: Vec<(i16, String, i16)> =
        sqlx::query_as("SELECT position, skill_key, level FROM character_skills ORDER BY position")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, [(0, "energy_ball".to_owned(), 0), (1, "fire_ball".to_owned(), 0)]);
    let destroyed: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM item_history_entries h JOIN applied_operations o ON o.id = h.operation_id
         WHERE h.item_id = $1::uuid AND h.kind = 'destroyed' AND o.outcome = 'applied'",
    )
    .bind(&scroll)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(destroyed, 1);
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    assert_eq!(&returned.client.receive().await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(returned.client.receive().await.as_bytes(), EMPTY_BACKPACK);
    let list = returned.client.receive().await;
    assert_eq!(list.as_bytes(), BOTH_BALLS_LISTED);
}

async fn next_of_code(player: &mut Player, code: u8) -> Vec<u8> {
    loop {
        let packet = player.client.receive().await;
        if packet.code() == code {
            return packet.as_bytes().to_vec();
        }
    }
}

#[sqlx::test]
async fn a_scroll_is_kept_while_a_trade_is_open(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    seed(&pool, "Second", "Watcher", [178, 117]).await;
    let (running, mut player) = playing(&pool, "scroll-trading").await;
    let mut other = Player::login(&running, "Second", false).await;
    other.select("Watcher").await;
    skill_list_on_entry(&mut other).await;
    let invitation = Packet::encrypted_short(0x36, &other.key).unwrap();
    player.client.send(invitation).await;
    next_of_code(&mut other, 0x36).await;
    other.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(next_of_code(&mut player, 0x37).await[3], 1);

    use_item(&mut player, FIRST_CELL, 0).await;

    assert_eq!(next_of_code(&mut player, 0x26).await, NOTHING_USED);
    assert_eq!(scrolls(&pool).await, 1);
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));
}

#[sqlx::test]
async fn a_skill_learned_from_a_scroll_survives_a_new_client_number(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (mut running, mut player) = playing(&pool, "scroll-before-renumbering").await;
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(answer(&mut player).await, FIRE_BALL_ADDED);
    drop(player);
    // A killed world keeps its number taken until its row goes quiet.
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    let generation = Generation::copy("renumbered-scroll-skill");
    let skills = include_str!("../../../../generations/season-1/content/skills.toml");
    generation.write("content/skills.toml", &skills.replace("number = 4 }", "number = 91 }"));
    let running = start(&pool, "scroll-after-renumbering", "", |config| generation.apply(config)).await;
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let list = skill_list_on_entry(&mut returned).await;

    assert_eq!(list, [0xc1, 11, 0xf3, 0x11, 2, 0, 17, 1, 1, 91, 3]);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

#[sqlx::test]
async fn a_learned_skill_stays_after_its_scroll_leaves_the_catalog(pool: PgPool) {
    seed_student(&pool, "dark_wizard", 40).await;
    let (mut running, mut player) = playing(&pool, "scroll-before-removal").await;
    use_item(&mut player, FIRST_CELL, 0).await;
    assert_eq!(answer(&mut player).await, FIRE_BALL_ADDED);
    drop(player);
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());

    let generation = Generation::copy("scroll-removed");
    generation.write("content/items.toml", &items_without_the_scroll());
    let running = start(&pool, "scroll-after-removal", "", |config| generation.apply(config)).await;
    let mut returned = Player::login(&running, "Player", false).await;
    returned.select("Knight").await;
    let list = skill_list_on_entry(&mut returned).await;

    assert_eq!(list, BOTH_BALLS_LISTED);
    assert_eq!(saved_skills(&pool).await, both_balls());
}

/// A wizard with the scroll and a potion, who has just been paid experience too small to raise a level.
async fn wizard_with_unsaved_experience(pool: &PgPool, label: &str) -> (Running, Player) {
    seed_hunt(pool).await;
    sqlx::query("UPDATE characters SET class = 'dark_wizard', energy = 40")
        .execute(pool)
        .await
        .unwrap();
    put_scroll(pool, "Knight", 0).await;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 1, 'small_healing_potion', 0, 3 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
    let generation = Generation::copy(label);
    let shipped = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    let modest = shipped.replacen("monster_multiplier = 1000.0", "monster_multiplier = 1.0", 1);
    generation.write("profiles/repack-1.02i.toml", &modest);
    let running = start(pool, label, "", |config| generation.apply(config)).await;
    let (mut player, _, monster) = enter_hunt(&running).await;
    hunt(&mut player, monster).await;
    let (_, gained) = until_experience(&mut player).await;
    assert!((1..100).contains(&gained.experience), "{gained:?}");
    (running, player)
}

/// Loses the selection, uses the cell, and returns the experience that a new entry finds.
async fn experience_after_spending_without_selection(
    pool: &PgPool,
    running: &Running,
    mut player: Player,
    cell: u8,
) -> u32 {
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(pool)
        .await
        .unwrap();
    use_item(&mut player, cell, 0).await;
    tokio::time::timeout(WAIT, async { while player.client.next().await.is_some() {} })
        .await
        .expect("the connection closes");
    let mut returned = Player::login(running, "Player", false).await;
    returned.select("Knight").await;
    let entry = EnterWorld::read(&returned.client.receive().await).unwrap().unwrap();
    entry.experience
}

#[sqlx::test]
async fn a_scroll_spent_without_a_selection_does_not_bring_back_unsaved_experience(pool: PgPool) {
    let (running, player) = wizard_with_unsaved_experience(&pool, "scroll-spend-lost").await;

    let kept = experience_after_spending_without_selection(&pool, &running, player, FIRST_CELL).await;

    assert_eq!(kept, 0);
    assert_eq!(saved_skills(&pool).await, saved(&[(0, "energy_ball")]));
}

#[sqlx::test]
async fn a_potion_drunk_without_a_selection_does_not_bring_back_unsaved_experience(pool: PgPool) {
    let (running, player) = wizard_with_unsaved_experience(&pool, "potion-spend-lost").await;

    let kept = experience_after_spending_without_selection(&pool, &running, player, FIRST_CELL + 1).await;

    assert_eq!(kept, 0);
}

//! What a player sees and keeps after spending a free point.

use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;

use crate::characters::Generation;
use crate::combat::{BACKPACK, SHIELD_HAND, bytes, enter as enter_shielded, move_shield, seed_shielded_knight};
use crate::inventory::request;
use crate::login::{log_text, start};
use crate::program::{Running, send_terminate, wait_for_exit};
use crate::scrolls::wait_for_log;
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, seed};

pub(super) const STRENGTH: u8 = 0;
const AGILITY: u8 = 1;
const VITALITY: u8 = 2;
const ENERGY: u8 = 3;
const COMMAND: u8 = 4;
const REFUSED: [u8; 10] = [0xc1, 10, 0xf3, 6, 0, 0, 0, 0, 0, 0];
/// A plain Kris, which asks a knight for 26 strength and 26 agility.
const KRIS: [u8; 7] = [0, 0, 20, 0, 0, 0, 0];

/// A level 1 knight with the given strength and free points.
async fn seed_points(pool: &PgPool, strength: i32, free: i32) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query("UPDATE characters SET strength = $1, unspent_stat_points = $2 WHERE name = 'Knight'")
        .bind(strength)
        .bind(free)
        .execute(pool)
        .await
        .unwrap();
}

async fn playing(pool: &PgPool, label: &str) -> (Running, Player, EnterWorld) {
    playing_with(pool, label, "").await
}

async fn playing_with(pool: &PgPool, label: &str, settings: &str) -> (Running, Player, EnterWorld) {
    let running = start(pool, label, settings, |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    let entry = enter(&mut player).await;
    (running, player, entry)
}

async fn enter(player: &mut Player) -> EnterWorld {
    player.select("Knight").await;
    let entry = EnterWorld::read(&player.client.receive().await).unwrap().unwrap();
    let inventory = player.client.receive_inventory().await;
    assert_eq!(&inventory.as_bytes()[3..5], &[0xf3, 0x10]);
    entry
}

/// Sends the request and returns the answer, skipping the recovery and maximum notices.
pub(super) async fn spend(player: &mut Player, stat: u8) -> Vec<u8> {
    spend_with_notices(player, stat).await.pop().unwrap()
}

/// Every packet the request brings, the answer last.
async fn spend_with_notices(player: &mut Player, stat: u8) -> Vec<Vec<u8>> {
    request_point(player, stat).await;
    let mut packets = Vec::new();
    loop {
        let packet = player.client.receive().await;
        packets.push(packet.as_bytes().to_vec());
        if packet.code() == 0xf3 {
            return packets;
        }
    }
}

async fn request_point(player: &mut Player, stat: u8) {
    player.client.send(Packet::short(0xf3, &[6, stat]).unwrap()).await;
}

/// Strength, vitality, energy and free points as stored.
async fn stored(pool: &PgPool) -> (i32, i32, i32, i32) {
    sqlx::query_as("SELECT strength, vitality, energy, unspent_stat_points FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The milestone is written right after the answer leaves.
async fn wait_for_stored(pool: &PgPool, expected: (i32, i32, i32, i32)) {
    let reached = tokio::time::timeout(WAIT, async {
        while stored(pool).await != expected {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(reached.await.is_ok(), "stored {:?}", stored(pool).await);
}

#[sqlx::test]
async fn a_spent_point_is_stored_at_once_and_still_there_after_a_restart(pool: PgPool) {
    seed_points(&pool, 31, 5).await;
    let (mut running, mut player, _) = playing(&pool, "stat-restart").await;

    let answer = spend(&mut player, STRENGTH).await;

    assert_eq!(answer, [0xc1, 10, 0xf3, 6, 0x10, 0, 0, 0, 26, 0]);
    wait_for_stored(&pool, (32, 25, 10, 4)).await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let (_restarted, _player, entry) = playing(&pool, "stat-restarted").await;
    assert_eq!((entry.strength, entry.points_to_assign), (32, 4));
}

#[sqlx::test]
async fn the_new_totals_are_told_before_the_answer(pool: PgPool) {
    seed_points(&pool, 28, 2).await;
    let (_running, mut player, _) = playing(&pool, "stat-maximums").await;

    let life = spend_with_notices(&mut player, VITALITY).await;
    let mana = spend_with_notices(&mut player, ENERGY).await;

    let expected_life: [&[u8]; 3] = [
        &[0xc1, 7, 0x26, 0xfe, 0, 113, 0],
        &[0xc1, 8, 0x27, 0xfe, 0, 20, 0, 26],
        &[0xc1, 10, 0xf3, 6, 0x12, 0, 113, 0, 26, 0],
    ];
    assert_eq!(life, expected_life);
    let expected_mana: [&[u8]; 2] = [
        &[0xc1, 8, 0x27, 0xfe, 0, 21, 0, 27],
        &[0xc1, 10, 0xf3, 6, 0x13, 0, 21, 0, 27, 0],
    ];
    assert_eq!(mana, expected_mana);
    wait_for_stored(&pool, (28, 26, 11, 0)).await;
}

/// The answer carries the maximum without equipment, the notices the one with it.
#[sqlx::test]
async fn with_excellent_equipment_the_answer_carries_the_bare_maximum(pool: PgPool) {
    seed_shielded_knight(&pool).await;
    sqlx::query("UPDATE characters SET unspent_stat_points = 2 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let running = start(&pool, "stat-excellent", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter_shielded(&mut player).await;

    let life = spend_with_notices(&mut player, VITALITY).await;
    let mana = spend_with_notices(&mut player, ENERGY).await;

    let expected_life: [&[u8]; 2] = [
        &[0xc1, 7, 0x26, 0xfe, 0, 138, 0],
        &[0xc1, 10, 0xf3, 6, 0x12, 0, 133, 0, 36, 0],
    ];
    assert_eq!(life, expected_life);
    let expected_mana: [&[u8]; 2] = [
        &[0xc1, 8, 0x27, 0xfe, 0, 27, 0, 37],
        &[0xc1, 10, 0xf3, 6, 0x13, 0, 26, 0, 37, 0],
    ];
    assert_eq!(mana, expected_mana);
}

/// Life 130 and mana 20 stay below every maximum: a point must not fill them.
#[sqlx::test]
async fn taking_the_shield_off_after_spending_leaves_the_bare_maximums_and_no_healing(pool: PgPool) {
    seed_shielded_knight(&pool).await;
    sqlx::query(
        "UPDATE characters SET unspent_stat_points = 2, current_health = 130, current_mana = 20 WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let running = start(&pool, "stat-shield-off", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    let (words, shield) = enter_shielded(&mut player).await;
    assert_eq!(words, [130, 135, 20, 26, 18, 36]);
    spend_with_notices(&mut player, VITALITY).await;
    spend_with_notices(&mut player, ENERGY).await;

    let packets = move_shield(&mut player, (SHIELD_HAND, BACKPACK), shield, 2).await;

    // The shield gives no AG: 0,15 · 100 + 0,2 · 20 + 0,3 · 26 + 11 = 37. Nothing is trimmed.
    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xfe, 0, 133, 0][..],
            &[0xc1, 8, 0x27, 0xfe, 0, 26, 0, 37][..]
        ]
    );
}

/// With 36, 21, 25 and 10 the AG is 0,15 · 36 + 0,2 · 21 + 0,3 · 25 + 10 = 27,1, from 26,9 with 20 in agility.
#[sqlx::test]
async fn a_point_in_agility_is_answered_and_stored(pool: PgPool) {
    seed_points(&pool, 36, 1).await;
    let (_running, mut player, _) = playing(&pool, "stat-agility").await;

    let told = spend_with_notices(&mut player, AGILITY).await;

    let expected: [&[u8]; 2] = [
        &[0xc1, 8, 0x27, 0xfe, 0, 20, 0, 27],
        &[0xc1, 10, 0xf3, 6, 0x11, 0, 0, 0, 27, 0],
    ];
    assert_eq!(told, expected);
    wait_for_stored(&pool, (36, 25, 10, 0)).await;
    let agility: i32 = sqlx::query_scalar("SELECT agility FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(agility, 21);
}

#[sqlx::test]
async fn two_requests_for_the_only_point_spend_it_once(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let (_running, mut player, _) = playing(&pool, "stat-twice").await;

    request_point(&mut player, STRENGTH).await;
    request_point(&mut player, STRENGTH).await;

    let first = player.client.receive().await;
    assert_eq!(first.as_bytes(), [0xc1, 10, 0xf3, 6, 0x10, 0, 0, 0, 25, 0]);
    assert_eq!(player.client.receive().await.as_bytes(), REFUSED);
    wait_for_stored(&pool, (29, 25, 10, 0)).await;
}

#[sqlx::test]
async fn an_attribute_rises_up_to_the_maximum_of_the_generation(pool: PgPool) {
    seed_points(&pool, 63_999, 2).await;
    let (_running, mut player, _) = playing(&pool, "stat-cap").await;

    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
    assert_eq!(spend(&mut player, STRENGTH).await, REFUSED);

    wait_for_stored(&pool, (64_000, 25, 10, 1)).await;
}

#[sqlx::test]
async fn the_next_request_is_answered_while_the_milestone_is_still_being_written(pool: PgPool) {
    seed_points(&pool, 28, 2).await;
    let (_running, mut player, _) = playing(&pool, "stat-slow").await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *lock)
        .await
        .unwrap();

    let first = spend(&mut player, STRENGTH).await;
    let second = spend(&mut player, STRENGTH).await;
    let third = spend(&mut player, STRENGTH).await;

    assert_eq!((first[4], second[4]), (0x10, 0x10));
    assert_eq!(third, REFUSED);
    assert_eq!(stored(&pool).await, (28, 25, 10, 2));
    lock.commit().await.unwrap();
    wait_for_stored(&pool, (30, 25, 10, 0)).await;
}

#[sqlx::test]
async fn a_session_that_lost_its_selection_stops_spending_and_is_closed(pool: PgPool) {
    seed_points(&pool, 28, 2).await;
    let (_running, mut player, _) = playing(&pool, "stat-lost").await;
    sqlx::query("UPDATE account_sessions SET character_id = NULL")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);

    player.client.expect_closed(WAIT).await;
    assert_eq!(stored(&pool).await, (28, 25, 10, 2));
}

#[sqlx::test]
async fn a_request_without_a_selected_character_is_refused_and_keeps_the_connection(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let running = start(&pool, "stat-unselected", "", |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;

    assert_eq!(spend(&mut player, STRENGTH).await, REFUSED);

    enter(&mut player).await;
    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
}

#[sqlx::test]
async fn nothing_is_spent_while_leaving(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let countdown = "[presence]\nleave_seconds = 60";
    let (_running, mut player, _) = playing_with(&pool, "stat-leaving", countdown).await;
    let leave = Packet::encrypted_short(0xf1, &[2, 1]).unwrap();
    player.client.send(leave).await;
    assert_eq!(player.client.receive().await.code(), 0x0d);

    assert_eq!(spend(&mut player, STRENGTH).await, REFUSED);

    assert_eq!(stored(&pool).await, (28, 25, 10, 1));
}

#[sqlx::test]
async fn a_return_within_the_grace_keeps_what_was_spent(pool: PgPool) {
    seed_points(&pool, 31, 5).await;
    let (running, mut player, _) = playing(&pool, "stat-grace").await;
    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
    drop(player);

    let mut player = Player::login(&running, "Player", false).await;
    let entry = enter(&mut player).await;

    assert_eq!((entry.strength, entry.points_to_assign), (32, 4));
    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
    wait_for_stored(&pool, (33, 25, 10, 3)).await;
}

#[sqlx::test]
async fn a_generation_without_progression_says_why_nothing_can_be_spent(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let generation = Generation::copy("stat-unruled");
    let shipped = include_str!("../../../../generations/season-1/generation.toml");
    let profile = include_str!("../../../../generations/season-1/profiles/repack-1.02i.toml");
    for (file, text) in [("generation.toml", shipped), ("profiles/repack-1.02i.toml", profile)] {
        let at = text.find("\n[progression").unwrap();
        generation.write(file, &text[..at]);
    }
    let logs = "[log]\nlevel = \"info\"\ndirectory = \"logs\"";
    let running = start(&pool, "stat-unruled", logs, |config| generation.apply(config)).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter(&mut player).await;

    assert_eq!(spend(&mut player, STRENGTH).await, REFUSED);

    assert!(log_text(&running).contains("no free point can be spent"));
}

#[sqlx::test]
async fn command_of_a_knight_and_unknown_attributes_are_refused_without_spending(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let (_running, mut player, _) = playing(&pool, "stat-unknown").await;

    assert_eq!(spend(&mut player, COMMAND).await, REFUSED);
    assert_eq!(spend(&mut player, 5).await, REFUSED);
    assert_eq!(spend(&mut player, 255).await, REFUSED);

    let answer = spend(&mut player, STRENGTH).await;
    assert_eq!(answer[4], 0x10, "the only free point is still there");
    wait_for_stored(&pool, (29, 25, 10, 0)).await;
}

/// Command adds no AG, and the answer still carries the maximum: 16 with these attributes.
#[sqlx::test]
async fn a_dark_lord_spends_a_point_on_command_and_keeps_it(pool: PgPool) {
    seed_points(&pool, 26, 1).await;
    sqlx::query(
        "UPDATE characters SET class = 'dark_lord', agility = 20, vitality = 20, energy = 15, command = 26
         WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM items").execute(&pool).await.unwrap();
    let (_running, mut player, _) = playing(&pool, "stat-command").await;

    let told = spend_with_notices(&mut player, COMMAND).await;

    assert_eq!(told, [[0xc1, 10, 0xf3, 6, 0x14, 0, 0, 0, 16, 0]]);
    wait_for_stored(&pool, (26, 20, 15, 0)).await;
    let command: i32 = sqlx::query_scalar("SELECT command FROM characters WHERE name = 'Knight'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(command, 27);
}

#[sqlx::test]
async fn without_free_points_the_request_is_refused(pool: PgPool) {
    seed_points(&pool, 28, 0).await;
    let (_running, mut player, _) = playing(&pool, "stat-empty").await;

    assert_eq!(spend(&mut player, STRENGTH).await, REFUSED);

    assert_eq!(stored(&pool).await, (28, 25, 10, 0));
}

#[sqlx::test]
async fn a_point_whose_milestone_failed_is_stored_by_a_later_save(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let every_second = "[presence]\nsave_interval_seconds = 1\n[log]\nlevel = \"debug\"\ndirectory = \"logs\"";
    let (running, mut player, _) = playing_with(&pool, "stat-retry", every_second).await;
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_spending CHECK (unspent_stat_points > 0)")
        .execute(&pool)
        .await
        .unwrap();

    let answer = spend(&mut player, STRENGTH).await;
    assert_eq!(answer[4], 0x10);
    let failed = tokio::time::timeout(WAIT, async {
        while !log_text(&running).contains("cannot save a spent point yet") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(failed.await.is_ok(), "the milestone must have failed");
    assert_eq!(stored(&pool).await, (28, 25, 10, 1));

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_spending")
        .execute(&pool)
        .await
        .unwrap();
    wait_for_stored(&pool, (29, 25, 10, 0)).await;
}

#[sqlx::test]
async fn a_point_whose_commit_was_not_answered_is_confirmed_and_stays_spent(pool: PgPool) {
    seed_points(&pool, 28, 2).await;
    let settings = "[presence]\nsave_interval_seconds = 1\n[log]\nlevel = \"debug\"\ndirectory = \"logs\"";
    let mut running = start(&pool, "stat-unanswered", settings, |config| config).await;
    let mut player = Player::login(&running, "Player", false).await;
    enter(&mut player).await;
    sqlx::raw_sql(
        "CREATE FUNCTION slow_commit() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN PERFORM pg_sleep(7); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER slow_commit AFTER UPDATE ON characters DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW WHEN (NEW.strength <> OLD.strength) EXECUTE FUNCTION slow_commit();",
    )
    .execute(&pool)
    .await
    .unwrap();

    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
    let unanswered = tokio::time::timeout(WAIT, async {
        while !log_text(&running).contains("cannot save a spent point yet") {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert!(unanswered.await.is_ok(), "the commit must have gone unanswered");
    wait_for_stored(&pool, (29, 25, 10, 1)).await;
    sqlx::query("DROP TRIGGER slow_commit ON characters")
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(spend(&mut player, STRENGTH).await[4], 0x10);
    wait_for_stored(&pool, (30, 25, 10, 0)).await;
    drop(player);
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let (_restarted, _player, entry) = playing(&pool, "stat-answered").await;
    assert_eq!((entry.strength, entry.points_to_assign), (30, 0));
}

/// A knight one agility point short of the Kris it carries in the first backpack cell.
async fn seed_knight_short_of_agility(pool: &PgPool) {
    seed_points(pool, 28, 1).await;
    sqlx::query("UPDATE characters SET agility = 25")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'",
    )
    .execute(pool)
    .await
    .unwrap();
}

/// Asks to hold the Kris and returns the answer to the move.
async fn equip_kris(player: &mut Player) -> Vec<u8> {
    request(&mut player.client, BACKPACK, 0, KRIS).await;
    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0x24 {
            return packet.as_bytes().to_vec();
        }
    }
}

/// Stored agility, free points and where the Kris is.
async fn stored_agility_and_kris(pool: &PgPool) -> (i32, i32, String, i16) {
    sqlx::query_as(
        "SELECT c.agility, c.unspent_stat_points, i.location, i.slot
         FROM characters c JOIN items i ON i.character_id = c.id WHERE c.name = 'Knight'",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test]
async fn an_item_is_not_equipped_on_agility_that_could_not_be_saved(pool: PgPool) {
    seed_knight_short_of_agility(&pool).await;
    let logged = "[log]\ndirectory = \"logs\"";
    let (running, mut player, _) = playing_with(&pool, "stat-unsaved-agility", logged).await;
    let in_backpack = |agility, free| (agility, free, "inventory".to_owned(), 0);
    assert_eq!(equip_kris(&mut player).await[..4], [0xc3, 12, 0x24, 0xff]);
    sqlx::query("ALTER TABLE characters ADD CONSTRAINT refuse_spending CHECK (unspent_stat_points > 0)")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(spend(&mut player, AGILITY).await[4], 0x11);
    wait_for_log(&running, "cannot save a spent point yet").await;

    let refused = equip_kris(&mut player).await;

    // Read while the player is still inside: leaving would write the point and hide the gap.
    assert_eq!(stored_agility_and_kris(&pool).await, in_backpack(25, 1));
    assert_eq!(refused[..4], [0xc3, 12, 0x24, 0xff]);

    sqlx::query("ALTER TABLE characters DROP CONSTRAINT refuse_spending")
        .execute(&pool)
        .await
        .unwrap();
    let equipped = equip_kris(&mut player).await;

    assert_eq!(equipped[..5], [0xc3, 12, 0x24, 0, 0]);
    assert_eq!(equipped[5..], KRIS);
    let in_hand = (26, 0, "equipment".to_owned(), 0);
    assert_eq!(stored_agility_and_kris(&pool).await, in_hand);
}

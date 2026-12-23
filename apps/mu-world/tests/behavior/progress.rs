//! What a player sees and keeps after spending a free point.

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::EnterWorld;
use sqlx::PgPool;

use crate::login::{log_text, start};
use crate::program::{Running, send_terminate, wait_for_exit};
use crate::support::WAIT;
use crate::world::{OPEN_CELL, Player, seed};

const STRENGTH: u8 = 0;
const VITALITY: u8 = 2;
const ENERGY: u8 = 3;
const COMMAND: u8 = 4;
const REFUSED: [u8; 10] = [0xc1, 10, 0xf3, 6, 0, 0, 0, 0, 0, 0];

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
    assert_eq!(&player.client.receive().await.as_bytes()[3..5], &[0xf3, 0x10]);
    entry
}

/// Sends the request and returns the answer, skipping the recovery and maximum notices.
async fn spend(player: &mut Player, stat: u8) -> Vec<u8> {
    player.client.send(Packet::short(0xf3, &[6, stat]).unwrap()).await;
    loop {
        let packet = player.client.receive().await;
        if packet.code() == 0xf3 {
            return packet.as_bytes().to_vec();
        }
    }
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
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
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
async fn vitality_and_energy_answer_with_the_new_maximum(pool: PgPool) {
    seed_points(&pool, 28, 2).await;
    let (_running, mut player, _) = playing(&pool, "stat-maximums").await;

    let life = spend(&mut player, VITALITY).await;
    let mana = spend(&mut player, ENERGY).await;

    assert_eq!(life, [0xc1, 10, 0xf3, 6, 0x12, 0, 113, 0, 26, 0]);
    assert_eq!(mana[..8], [0xc1, 10, 0xf3, 6, 0x13, 0, 21, 0]);
    wait_for_stored(&pool, (28, 26, 11, 0)).await;
}

#[sqlx::test]
async fn command_and_unknown_attributes_are_refused_without_spending(pool: PgPool) {
    seed_points(&pool, 28, 1).await;
    let (_running, mut player, _) = playing(&pool, "stat-unknown").await;

    assert_eq!(spend(&mut player, COMMAND).await, REFUSED);
    assert_eq!(spend(&mut player, 255).await, REFUSED);

    let answer = spend(&mut player, STRENGTH).await;
    assert_eq!(answer[4], 0x10, "the only free point is still there");
    wait_for_stored(&pool, (29, 25, 10, 0)).await;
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
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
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

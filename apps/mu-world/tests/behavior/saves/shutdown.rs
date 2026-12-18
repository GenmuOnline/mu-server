use sqlx::PgPool;

use crate::login::{log_text, start};
use crate::program::{Running, send_terminate, wait_for_exit};
use crate::support::{database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player};

use super::{FIRST_POSITION, WALKED_POSITION, playing, position, return_after_logout, wait_for_position, walk};

const REGISTRY: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 2";

async fn restart(pool: &PgPool, label: &str) -> Running {
    let restarted = start(pool, label, REGISTRY, |config| config).await;
    // The dead world's row can still say open until this process takes over.
    wait_for_listed(&database_of(pool).await, |row| {
        row.port == restarted.address.port() && row.is_accepting_players
    })
    .await;
    restarted
}

fn kill_world(world: &mut Running) {
    world.child.kill().expect("SIGKILL");
    assert!(!wait_for_exit(world).success());
}

#[sqlx::test]
async fn killing_before_the_first_save_restores_the_entry_position(pool: PgPool) {
    let (mut world, mut player) = playing(&pool, "killed-before-save", REGISTRY).await;
    walk(&mut player).await;
    kill_world(&mut world);
    assert_eq!(position(&pool).await, FIRST_POSITION);
    let restarted = restart(&pool, "before-save-restart").await;
    let mut returned = Player::login(&restarted, "Player", false).await;
    returned.enter("Knight", OPEN_CELL).await;
}

#[sqlx::test]
async fn killing_after_a_periodic_save_restores_the_last_committed_cell_and_facing(pool: PgPool) {
    let settings = format!("save_interval_seconds = 1\n{REGISTRY}");
    let (mut world, mut player) = playing(&pool, "killed-after-save", &settings).await;
    walk(&mut player).await;
    wait_for_position(&pool, WALKED_POSITION).await;
    kill_world(&mut world);
    let restarted = restart(&pool, "after-save-restart").await;
    return_after_logout(&restarted).await;
}

#[sqlx::test]
async fn a_failed_final_save_prevents_a_successful_shutdown_and_names_the_pending_character(pool: PgPool) {
    let settings = "[shutdown]\ntimeout_seconds = 2\n[log]\ndirectory = \"logs\"";
    let (mut world, mut player) = playing(&pool, "blocked-shutdown", settings).await;
    walk(&mut player).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
        .execute(&mut *lock)
        .await
        .unwrap();
    send_terminate(&world);
    assert!(!wait_for_exit(&mut world).success());
    let log = log_text(&world);
    assert!(
        log.lines().any(
            |line| line.contains("character still in the world at shutdown deadline")
                && line.contains("Knight")
                && line.contains("signal")
        ),
        "{log}"
    );
    lock.rollback().await.unwrap();
    assert_eq!(position(&pool).await, FIRST_POSITION);
    assert_eq!(session_count(&pool).await, 1);
}

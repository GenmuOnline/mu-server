//! Loopback-only workloads for the real world process and an isolated SQLx database.
#![cfg(all(target_os = "linux", feature = "obfuscation"))]

#[cfg(test)]
#[path = "load/combat.rs"]
mod combat;
#[cfg(test)]
#[path = "shared/credentials.rs"]
mod credentials;
#[cfg(test)]
#[path = "load/fixture.rs"]
mod fixture;
#[cfg(test)]
#[path = "load/player.rs"]
mod player;
#[cfg(test)]
#[path = "load/process.rs"]
mod process;
#[cfg(test)]
#[path = "load/suite.rs"]
mod suite;
#[cfg(test)]
#[path = "load/walk.rs"]
mod walk;
#[cfg(test)]
#[path = "shared/wire.rs"]
mod wire;

use sqlx::PgPool;

use suite::{Scenario, burst_case, on_client_runtime, walking_case};

const MIXED: Scenario = Scenario {
    players: 800,
    nonreading: 20,
    invalid: 20,
    steps: 80,
    clustered: 20,
    turn_budget: None,
};

#[sqlx::test]
#[ignore = "starts a local mu-world and needs PostgreSQL"]
async fn encrypted_load_smoke(pool: PgPool) {
    let scenario = Scenario {
        players: 6,
        nonreading: 1,
        invalid: 1,
        steps: 3,
        clustered: 6,
        turn_budget: None,
    };
    let observed = on_client_runtime(walking_case(pool, scenario)).await;
    assert_eq!(observed.entered, 6);
    assert_eq!(observed.reading.entered, 5);
    assert_eq!(observed.nonreading.entered, 1);
    assert_eq!(observed.reading.echoes.len(), 15);
    assert!(observed.reading.peer_walks > 0);
    assert!(observed.reading.appearances > 0);
    assert_eq!(observed.nonreading.sent, 3);
    assert_eq!(observed.invalid_closed, 1);
}

#[sqlx::test]
#[ignore = "starts a local mu-world and needs PostgreSQL"]
async fn simultaneous_entries_smoke(pool: PgPool) {
    assert_eq!(on_client_runtime(burst_case(pool, 6)).await, 6);
}

#[sqlx::test]
#[ignore = "runs 800 local encrypted clients for the load report"]
async fn encrypted_800_in_lorencia(pool: PgPool) {
    let observed = on_client_runtime(walking_case(pool, MIXED)).await;
    assert!(!observed.reading.echoes.is_empty(), "no walking exchanges completed");
    assert_eq!(observed.invalid_closed, MIXED.invalid);
}

#[sqlx::test]
#[ignore = "runs 3000 local encrypted clients for the load report"]
async fn encrypted_3000_in_lorencia(pool: PgPool) {
    let observed = on_client_runtime(walking_case(pool, Scenario { players: 3000, ..MIXED })).await;
    assert!(!observed.reading.echoes.is_empty(), "no walking exchanges completed");
    assert_eq!(observed.invalid_closed, MIXED.invalid);
}

#[sqlx::test]
async fn sparse_save_and_drain_smoke(pool: PgPool) {
    let observed = on_client_runtime(suite::steady_save_case(pool, 2, 1)).await;
    assert_eq!(observed.entered, 2);
    assert_eq!(observed.reading.sent, 2);
    assert_eq!(observed.reading.echoes.len(), 2);
    assert_eq!(observed.reading.disconnected, 0);
}

#[sqlx::test]
#[ignore = "keeps 800 local readers changing through multiple periodic-save deadlines"]
async fn encrypted_800_periodic_save_baseline(pool: PgPool) {
    let observed = on_client_runtime(suite::steady_save_case(pool, 800, 11)).await;
    assert_eq!(observed.entered, 800);
    assert_eq!(observed.reading.disconnected, 0);
}

#[sqlx::test]
#[ignore = "keeps 3000 local readers changing through multiple periodic-save deadlines"]
async fn encrypted_3000_periodic_save_baseline(pool: PgPool) {
    let observed = on_client_runtime(suite::steady_save_case(pool, 3000, 11)).await;
    assert_eq!(observed.entered, 3000);
    assert_eq!(observed.reading.disconnected, 0);
}

#[sqlx::test]
#[ignore = "runs 500 simultaneous encrypted entries with PostgreSQL"]
async fn encrypted_500_simultaneous_entries(pool: PgPool) {
    assert!(
        on_client_runtime(burst_case(pool, 500)).await > 0,
        "no entries completed"
    );
}

#[sqlx::test]
#[ignore = "compares a single message per player per turn against the default"]
async fn encrypted_3000_one_message_per_turn(pool: PgPool) {
    let scenario = Scenario {
        players: 3000,
        turn_budget: std::num::NonZeroUsize::new(1),
        ..MIXED
    };
    let observed = on_client_runtime(walking_case(pool, scenario)).await;
    assert!(!observed.reading.echoes.is_empty(), "no walking exchanges completed");
    assert_eq!(observed.invalid_closed, MIXED.invalid);
}

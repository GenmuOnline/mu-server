use std::time::Duration;

use sqlx::PgPool;

use super::*;
use crate::characters::tests::account;
use crate::{Announcement, Opening, WorldAnnouncement, WorldId};

async fn start_world(database: &Database) -> (WorldId, RunId) {
    let world = WorldId::new(0);
    let Announcement::Started(run) = database
        .announce_world(
            &WorldAnnouncement {
                id: world,
                name: "Vault world".to_owned(),
                address: "192.0.2.10".to_owned(),
                port: 55901,
                max_players: 20,
                is_listed: true,
            },
            Duration::from_secs(30),
        )
        .await
        .unwrap()
    else {
        panic!("world should be free")
    };
    (world, run)
}

async fn open_session(database: &Database, account: crate::AccountId, world: WorldId, run: RunId) -> SessionToken {
    let Opening::Opened(token) = database.open_session_for_run(account, world, run).await.unwrap() else {
        panic!("session should open")
    };
    token
}

#[sqlx::test]
async fn opening_a_numbered_vault_creates_it_and_persists_its_selection(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vaultowner").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;

    assert_eq!(
        database
            .select_vault(run, token, VaultPosition::new(2), 2)
            .await
            .unwrap(),
        VaultSelection::Selected
    );
    assert_eq!(
        database.open_selected_vault(run, token, 2).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(2),
            zen: 0,
            has_pin: false,
        })
    );
    assert!(matches!(
        database.load_selected_vault(run, token, 2).await.unwrap(),
        VaultLoad::Loaded(VaultSummary {
            position: VaultPosition(2),
            zen: 0,
            has_pin: false
        })
    ));
}

#[sqlx::test]
async fn a_missing_selected_row_is_distinct_from_a_failed_vault_read(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vreader").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;

    assert_eq!(
        database.load_selected_vault(run, token, 3).await.unwrap(),
        VaultLoad::Missing
    );
    database.open_selected_vault(run, token, 3).await.unwrap();
    sqlx::query("DROP TABLE vaults").execute(&database.pool).await.unwrap();
    assert!(database.load_selected_vault(run, token, 3).await.is_err());
}

#[sqlx::test]
async fn selected_vault_position_survives_a_reconnected_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vreturn").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database.open_vault(run, token, VaultPosition::new(1), 3).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(1),
            zen: 0,
            has_pin: false,
        })
    );
    database.close_session(token).await.unwrap();

    let reconnected = open_session(&database, owner, world, run).await;
    assert!(matches!(
        database.open_selected_vault(run, reconnected, 3).await.unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition(1),
            ..
        })
    ));
}

#[sqlx::test]
async fn out_of_range_positions_and_stale_sessions_cannot_open_vaults(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vlimits").await;
    let (world, run) = start_world(&database).await;
    let token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database.open_vault(run, token, VaultPosition::new(4), 3).await.unwrap(),
        VaultOpen::PositionUnavailable
    );
    assert_eq!(
        database
            .open_vault(RunId(uuid::Uuid::max()), token, VaultPosition::new(0), 3)
            .await
            .unwrap(),
        VaultOpen::SessionGone
    );
}

#[sqlx::test]
async fn another_account_cannot_read_a_vault_by_reusing_its_position(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "vfirst").await;
    let other = account(&database, "vsecond").await;
    let (world, run) = start_world(&database).await;
    let owner_token = open_session(&database, owner, world, run).await;
    assert_eq!(
        database
            .open_vault(run, owner_token, VaultPosition::new(1), 2)
            .await
            .unwrap(),
        VaultOpen::Opened(VaultSummary {
            position: VaultPosition::new(1),
            zen: 0,
            has_pin: false,
        })
    );
    database.close_session(owner_token).await.unwrap();
    let other_token = open_session(&database, other, world, run).await;
    assert_eq!(
        database.load_selected_vault(run, other_token, 2).await.unwrap(),
        VaultLoad::Missing
    );
}

use crate::{PaidTravel, TravelRecovery, TravelResult};

use super::*;

async fn funded(database: &Database) -> (crate::AccountId, crate::RunId, crate::SessionToken, PositionSave) {
    let state = playing(database).await;
    sqlx::query("UPDATE characters SET zen = 5 WHERE id = $1")
        .bind(state.3.character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    state
}

fn travel(save: PositionSave) -> PaidTravel {
    PaidTravel {
        save: PositionSave {
            position: CharacterPosition {
                map_number: 3,
                x: 21,
                y: 71,
                facing_direction: 6,
            },
            ..save
        },
        previous_zen: 5,
        cost: 3,
    }
}

#[sqlx::test]
async fn travel_stores_destination_and_debits_once_even_if_retried(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = funded(&database).await;
    let travel = travel(save);

    assert_eq!(
        database.pay_for_travel(run, token, travel, || true).await.unwrap(),
        TravelResult::Paid {
            version: SaveVersion(1),
            zen: 2
        }
    );
    assert_eq!(
        database.recover_paid_travel(run, token, travel).await.unwrap(),
        TravelRecovery::Committed {
            version: SaveVersion(1),
            zen: 2
        }
    );
    assert_eq!(
        database.pay_for_travel(run, token, travel, || true).await.unwrap(),
        TravelResult::Stale
    );

    let stored = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(
        (
            stored.map_number,
            stored.position_x,
            stored.position_y,
            stored.facing_direction,
            stored.zen,
            stored.save_version
        ),
        (3, 21, 71, 6, 2, SaveVersion(1))
    );
}

#[sqlx::test]
async fn insufficient_zen_leaves_the_character_unchanged(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = funded(&database).await;
    let before = database.load_character(owner, "Anna").await.unwrap().unwrap();
    let travel = PaidTravel {
        cost: 6,
        ..travel(save)
    };

    assert_eq!(
        database.pay_for_travel(run, token, travel, || true).await.unwrap(),
        TravelResult::InsufficientFunds
    );
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(
        (after.zen, after.position_x, after.save_version),
        (before.zen, before.position_x, before.save_version)
    );
}

#[sqlx::test]
async fn travel_is_stale_when_zen_differs_even_at_the_same_save_version(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = funded(&database).await;
    let travel = PaidTravel {
        previous_zen: 4,
        ..travel(save)
    };

    assert_eq!(
        database.recover_paid_travel(run, token, travel).await.unwrap(),
        TravelRecovery::Stale
    );
    assert_eq!(
        database.pay_for_travel(run, token, travel, || true).await.unwrap(),
        TravelResult::Stale
    );
}

#[sqlx::test]
async fn an_ordinary_position_save_cannot_confirm_a_paid_travel(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = funded(&database).await;
    let travel = travel(save);

    assert_eq!(
        database.recover_paid_travel(run, token, travel).await.unwrap(),
        TravelRecovery::NotCommitted
    );
    assert_eq!(
        database
            .save_position(run, token, travel.save, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(1))
    );
    assert_eq!(
        database.recover_paid_travel(run, token, travel).await.unwrap(),
        TravelRecovery::Stale
    );
}

#[sqlx::test]
async fn the_expected_debit_without_the_destination_cannot_confirm_travel(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = funded(&database).await;
    let attempted = travel(save);
    let another_destination = PaidTravel { save, ..attempted };

    assert!(matches!(
        database
            .pay_for_travel(run, token, another_destination, || true)
            .await
            .unwrap(),
        TravelResult::Paid { .. }
    ));
    assert_eq!(
        database.recover_paid_travel(run, token, attempted).await.unwrap(),
        TravelRecovery::Stale
    );
}

#[sqlx::test]
async fn travel_requires_the_current_selected_character(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = funded(&database).await;
    select_character(&database, token, None).await;

    assert_eq!(
        database
            .pay_for_travel(run, token, travel(save), || true)
            .await
            .unwrap(),
        TravelResult::NotPlaying
    );
    assert_eq!(
        database.recover_paid_travel(run, token, travel(save)).await.unwrap(),
        TravelRecovery::NotPlaying
    );
}

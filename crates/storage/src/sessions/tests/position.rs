use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

use super::{account, create, open, select_character, start_world};
use crate::{
    AfterSave, CharacterPosition, Database, PositionSave, Recovery, Renewal, SaveResult, SaveVersion, WorldId,
};

mod condition;
mod paid;
mod stat_points;

const EAST: CharacterPosition = CharacterPosition {
    map_number: 0,
    x: 183,
    y: 128,
    facing_direction: 3,
};

#[sqlx::test]
async fn position_survives_a_fresh_login(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(anna)).await;
    assert!(database.save_client_settings(token, anna, &[1, 2]).await.unwrap());
    let before = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(before.save_version, SaveVersion(0));
    let save = PositionSave {
        character: anna,
        expected: before.save_version,
        position: EAST,
    };

    let result = database
        .save_position(run, token, save, AfterSave::CloseSession)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Saved(SaveVersion(1)));
    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::NotPlaying
    );
    let next = open(&database, owner, world).await;
    assert_ne!(next, token);
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(after.save_version, SaveVersion(1));
    assert_eq!(
        (
            after.map_number,
            after.position_x,
            after.position_y,
            after.facing_direction
        ),
        (0, 183, 128, 3)
    );
    assert_eq!(
        (after.zen, after.current_health, after.current_mana),
        (before.zen, before.current_health, before.current_mana)
    );
    assert_eq!(database.client_settings(anna).await.unwrap(), Some(vec![1, 2]));
}

async fn playing(database: &Database) -> (crate::AccountId, crate::RunId, crate::SessionToken, PositionSave) {
    let owner = account(database, "tester").await;
    let character = create(database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(database, 0).await;
    let token = open(database, owner, world).await;
    select_character(database, token, Some(character)).await;
    let save = PositionSave {
        character,
        expected: SaveVersion(0),
        position: EAST,
    };
    (owner, run, token, save)
}

#[sqlx::test]
async fn position_is_saved_before_returning_to_selection(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let first = database
        .save_position(run, token, save, AfterSave::KeepPlaying)
        .await
        .unwrap();
    let SaveResult::Saved(expected) = first else {
        panic!("periodic save failed")
    };
    let next = PositionSave {
        expected,
        position: CharacterPosition {
            map_number: 3,
            x: 7,
            y: 11,
            facing_direction: 6,
        },
        ..save
    };
    let result = database
        .save_position(run, token, next, AfterSave::ReturnToSelection)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Saved(SaveVersion(2)));
    assert_eq!(
        database.recover_position(run, token, next).await.unwrap(),
        Recovery::NotPlaying
    );
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(
        (
            after.map_number,
            after.position_x,
            after.position_y,
            after.facing_direction
        ),
        (3, 7, 11, 6)
    );
    assert!(
        !database
            .save_client_settings(token, save.character, &[1])
            .await
            .unwrap()
    );
    select_character(&database, token, Some(save.character)).await;
}

#[sqlx::test]
async fn position_with_a_stale_version_cannot_overwrite_or_close(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let late = PositionSave {
        position: CharacterPosition { x: 181, ..EAST },
        ..save
    };
    assert_eq!(
        database
            .save_position(run, token, save, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(1))
    );

    let result = database
        .save_position(run, token, late, AfterSave::CloseSession)
        .await
        .unwrap();

    assert_eq!(result, SaveResult::Stale);
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((after.position_x, after.save_version), (183, SaveVersion(1)));
    assert!(
        database
            .save_client_settings(token, save.character, &[1])
            .await
            .unwrap()
    );
}

#[sqlx::test]
async fn position_requires_the_selected_character_of_the_session(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let other = account(&database, "other").await;
    for who in [
        create(&database, owner, "Betty", 5).await,
        create(&database, other, "Cara", 5).await,
    ] {
        let wrong = PositionSave {
            character: who.id,
            ..save
        };
        assert_eq!(
            database
                .save_position(run, token, wrong, AfterSave::ReturnToSelection)
                .await
                .unwrap(),
            SaveResult::NotPlaying
        );
    }
    assert!(
        database
            .save_client_settings(token, save.character, &[1])
            .await
            .unwrap()
    );
}

#[sqlx::test]
async fn position_from_an_old_socket_cannot_change_the_resumed_character(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let world = crate::WorldId::new(0);
    let observation = super::observe(&database, owner, world).await;
    let crate::Takeover::Replaced(replacement) = database.take_over_session(owner, world, &observation).await.unwrap()
    else {
        panic!("could not replace the session");
    };

    assert_eq!(
        database
            .save_position(run, token, save, AfterSave::CloseSession)
            .await
            .unwrap(),
        SaveResult::NotPlaying
    );
    assert_eq!(
        database
            .save_position(run, replacement, save, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(1))
    );
}

#[sqlx::test]
async fn position_requires_the_same_world_and_run_even_before_session_cleanup(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let (world, other_run) = start_world(&database, 1).await;
    assert_eq!(
        database
            .save_position(other_run, token, save, AfterSave::CloseSession)
            .await
            .unwrap(),
        SaveResult::NotPlaying
    );
    database.retire_world(crate::WorldId::new(0), run).await.unwrap();
    start_world(&database, 0).await;

    assert_eq!(
        database
            .save_position(run, token, save, AfterSave::CloseSession)
            .await
            .unwrap(),
        SaveResult::NotPlaying
    );
    assert!(super::observe(&database, owner, world).await.owns(token));
    assert_initial_position(&database, owner).await;
}

#[sqlx::test]
async fn position_is_rolled_back_when_session_close_fails(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    sqlx::query("CREATE TABLE held_sessions AS SELECT token FROM account_sessions")
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query(
        "ALTER TABLE held_sessions ADD FOREIGN KEY (token)
         REFERENCES account_sessions(token) DEFERRABLE INITIALLY DEFERRED",
    )
    .execute(&database.pool)
    .await
    .unwrap();

    assert!(
        database
            .save_position(run, token, save, AfterSave::CloseSession)
            .await
            .is_err()
    );

    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::NotCommitted
    );
    assert_initial_position(&database, owner).await;
    assert!(
        database
            .save_client_settings(token, save.character, &[1])
            .await
            .unwrap()
    );
}

#[sqlx::test]
async fn position_cannot_follow_a_deselection_waiting_to_commit(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut change = database.pool.begin().await.unwrap();
    sqlx::query("UPDATE account_sessions SET character_id = NULL WHERE token = $1")
        .bind(token.0)
        .execute(&mut *change)
        .await
        .unwrap();

    rejected_after_commit(&database, change, run, token, save).await;
    assert_initial_position(&database, owner).await;
    select_character(&database, token, Some(save.character)).await;
}

#[sqlx::test]
async fn position_waiting_on_a_token_replacement_cannot_end_the_new_session(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut change = database.pool.begin().await.unwrap();
    let replacement =
        sqlx::query_scalar("UPDATE account_sessions SET token = gen_random_uuid() WHERE token = $1 RETURNING token")
            .bind(token.0)
            .fetch_one(&mut *change)
            .await
            .unwrap();

    rejected_after_commit(&database, change, run, token, save).await;
    assert_initial_position(&database, owner).await;
    assert!(
        database
            .save_client_settings(crate::SessionToken(replacement), save.character, &[1])
            .await
            .unwrap()
    );
}

#[sqlx::test]
async fn position_waiting_on_a_world_restart_cannot_save_from_the_previous_run(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut change = database.pool.begin().await.unwrap();
    sqlx::query("UPDATE worlds SET run_id = gen_random_uuid() WHERE run_id = $1")
        .bind(run.0)
        .execute(&mut *change)
        .await
        .unwrap();

    rejected_after_commit(&database, change, run, token, save).await;
    assert_initial_position(&database, owner).await;
    assert!(
        database
            .save_client_settings(token, save.character, &[1])
            .await
            .unwrap()
    );
}

async fn rejected_after_commit(
    database: &Database,
    mut change: sqlx::Transaction<'_, sqlx::Postgres>,
    run: crate::RunId,
    token: crate::SessionToken,
    save: PositionSave,
) {
    let backend = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *change)
        .await
        .unwrap();
    let pending = database.save_position(run, token, save, AfterSave::CloseSession);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("save completed before the other transaction committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut change, backend) => {}
    }
    change.commit().await.unwrap();
    assert_eq!(pending.await.unwrap(), SaveResult::NotPlaying);
}

async fn assert_initial_position(database: &Database, owner: crate::AccountId) {
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((after.position_x, after.save_version), (182, SaveVersion(0)));
}

#[sqlx::test]
async fn a_cancelled_position_save_cannot_hold_the_world_heartbeat(
    options: PgPoolOptions,
    connection: PgConnectOptions,
) {
    let pool = options
        .acquire_timeout(Duration::from_secs(1))
        .connect_with(connection)
        .await
        .unwrap();
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut blocked = database.pool.begin().await.unwrap();
    let backend = sqlx::query_scalar("SELECT pg_backend_pid() FROM characters WHERE id = $1 FOR UPDATE")
        .bind(save.character.0)
        .fetch_one(&mut *blocked)
        .await
        .unwrap();

    tokio::select! {
        result = database.save_position(run, token, save, AfterSave::CloseSession) => panic!("early save: {result:?}"),
        () = super::wait_for_blocked_query(&mut blocked, backend) => {}
    }
    let renewal = tokio::time::timeout(
        Duration::from_secs(4),
        database.renew_world(
            WorldId::new(0),
            run,
            crate::Presence::new(1, true),
            Duration::from_secs(30),
        ),
    )
    .await;
    blocked.rollback().await.unwrap();
    assert_eq!(
        renewal.expect("a cancelled save held the world heartbeat").unwrap(),
        Renewal::Renewed
    );
    assert_initial_position(&database, owner).await;
    assert_eq!(
        database
            .save_position(run, token, save, AfterSave::CloseSession)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(1))
    );
}

#[sqlx::test]
async fn position_recovery_times_out_while_the_session_is_locked(options: PgPoolOptions, connection: PgConnectOptions) {
    let pool = options
        .acquire_timeout(Duration::from_secs(1))
        .connect_with(connection)
        .await
        .unwrap();
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut blocked = database.pool.begin().await.unwrap();
    sqlx::query("SELECT account_id FROM account_sessions WHERE token = $1 FOR UPDATE")
        .bind(token.0)
        .execute(&mut *blocked)
        .await
        .unwrap();

    let recovery = tokio::time::timeout(Duration::from_secs(4), database.recover_position(run, token, save)).await;
    blocked.rollback().await.unwrap();
    assert!(recovery.expect("recovery waited indefinitely for the session").is_err());
    assert_initial_position(&database, owner).await;
    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::NotCommitted
    );
}

#[sqlx::test]
async fn position_save_reports_a_conflict_even_with_repeatable_read_by_default(
    options: PgPoolOptions,
    connection: PgConnectOptions,
) {
    let pool = options
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET default_transaction_isolation = 'repeatable read'")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with(connection)
        .await
        .unwrap();
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut winner = database.pool.begin().await.unwrap();
    let backend = sqlx::query_scalar(
        "UPDATE characters SET position_x = 181, save_version = 1 WHERE id = $1 RETURNING pg_backend_pid()",
    )
    .bind(save.character.0)
    .fetch_one(&mut *winner)
    .await
    .unwrap();

    let pending = database.save_position(run, token, save, AfterSave::CloseSession);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("save completed before the winner committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut winner, backend) => {}
    }
    winner.commit().await.unwrap();
    assert_eq!(pending.await.unwrap(), SaveResult::Stale);
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((after.position_x, after.save_version), (181, SaveVersion(1)));
}

#[sqlx::test]
async fn position_saves_of_the_same_version_cannot_both_win(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, east) = playing(&database).await;
    let west = PositionSave {
        position: CharacterPosition {
            x: 181,
            facing_direction: 7,
            ..EAST
        },
        ..east
    };
    let saves = tokio::join!(
        database.save_position(run, token, east, AfterSave::KeepPlaying),
        database.save_position(run, token, west, AfterSave::KeepPlaying),
    );

    let winner = match (saves.0.unwrap(), saves.1.unwrap()) {
        (SaveResult::Saved(SaveVersion(1)), SaveResult::Stale) => east.position,
        (SaveResult::Stale, SaveResult::Saved(SaveVersion(1))) => west.position,
        unexpected => panic!("expected one save and one stale request: {unexpected:?}"),
    };
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!(
        (after.position_x, after.facing_direction),
        (winner.x, winner.facing_direction)
    );
    assert_eq!(after.save_version, SaveVersion(1));
}

#[sqlx::test]
async fn position_recovery_reports_an_uncommitted_save_without_writing(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;

    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::NotCommitted
    );
    assert_initial_position(&database, owner).await;
    assert_eq!(
        database
            .save_position(run, token, save, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(1))
    );
}

#[sqlx::test]
async fn position_recovery_waits_for_a_pending_save_to_commit(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let mut change = database.pool.begin().await.unwrap();
    let backend = sqlx::query_scalar("SELECT pg_backend_pid() FROM account_sessions WHERE token = $1 FOR UPDATE")
        .bind(token.0)
        .fetch_one(&mut *change)
        .await
        .unwrap();
    sqlx::query("UPDATE characters SET position_x = 183, facing_direction = 3, save_version = 1 WHERE id = $1")
        .bind(save.character.0)
        .execute(&mut *change)
        .await
        .unwrap();

    let pending = database.recover_position(run, token, save);
    tokio::pin!(pending);
    tokio::select! {
        result = &mut pending => panic!("recovered before the save committed: {result:?}"),
        () = super::wait_for_blocked_query(&mut change, backend) => {}
    }
    change.commit().await.unwrap();

    assert_eq!(pending.await.unwrap(), Recovery::Committed(SaveVersion(1)));
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((after.position_x, after.save_version), (183, SaveVersion(1)));
}

#[sqlx::test]
async fn position_recovery_rejects_a_different_position_or_a_later_save(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = playing(&database).await;
    database
        .save_position(run, token, save, AfterSave::KeepPlaying)
        .await
        .unwrap();
    for position in [
        CharacterPosition { map_number: 3, ..EAST },
        CharacterPosition { x: 182, ..EAST },
        CharacterPosition { y: 129, ..EAST },
        CharacterPosition {
            facing_direction: 1,
            ..EAST
        },
    ] {
        let attempted = PositionSave { position, ..save };
        assert_eq!(
            database.recover_position(run, token, attempted).await.unwrap(),
            Recovery::Stale
        );
    }
    let next = PositionSave {
        expected: SaveVersion(1),
        ..save
    };
    assert_eq!(
        database
            .save_position(run, token, next, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(2))
    );
    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::Stale
    );
}

#[sqlx::test]
async fn position_recovery_requires_the_current_selection_and_run(pool: PgPool) {
    let database = Database { pool };
    let (_, run, token, save) = playing(&database).await;
    let (_, other) = start_world(&database, 1).await;
    assert_eq!(
        database.recover_position(other, token, save).await.unwrap(),
        Recovery::NotPlaying
    );

    select_character(&database, token, None).await;
    assert_eq!(
        database.recover_position(run, token, save).await.unwrap(),
        Recovery::NotPlaying
    );
}

#[sqlx::test]
async fn position_recovery_confirms_the_last_revision_but_never_wraps(pool: PgPool) {
    let database = Database { pool };
    let (owner, run, token, save) = playing(&database).await;
    let exhausted = PositionSave {
        expected: SaveVersion(i64::MAX),
        ..save
    };
    assert_eq!(
        database.recover_position(run, token, exhausted).await.unwrap(),
        Recovery::Stale
    );
    sqlx::query("UPDATE characters SET save_version = $2 WHERE id = $1")
        .bind(save.character.0)
        .bind(i64::MAX - 1)
        .execute(&database.pool)
        .await
        .unwrap();
    let last = PositionSave {
        expected: SaveVersion(i64::MAX - 1),
        ..save
    };
    assert_eq!(
        database
            .save_position(run, token, last, AfterSave::KeepPlaying)
            .await
            .unwrap(),
        SaveResult::Saved(SaveVersion(i64::MAX))
    );
    assert_eq!(
        database.recover_position(run, token, last).await.unwrap(),
        Recovery::Committed(SaveVersion(i64::MAX))
    );
    assert!(
        database
            .save_position(run, token, exhausted, AfterSave::CloseSession)
            .await
            .is_err()
    );
    assert_eq!(
        database.recover_position(run, token, exhausted).await.unwrap(),
        Recovery::NotCommitted
    );
    let after = database.load_character(owner, "Anna").await.unwrap().unwrap();
    assert_eq!((after.position_x, after.save_version), (183, SaveVersion(i64::MAX)));
}

use crate::AccountRole::{GameMaster, Moderator};

use super::*;

async fn grant(database: &Database, account: AccountId, world: Option<WorldId>, role: &str) {
    sqlx::query("INSERT INTO account_roles (account_id, world_id, role, granted_by) VALUES ($1, $2, $3, 'console')")
        .bind(account.0)
        .bind(world.map(WorldId::number))
        .bind(role)
        .execute(&database.pool)
        .await
        .unwrap();
}

#[sqlx::test]
async fn an_active_session_with_no_grants_has_no_roles(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "webzen").await;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;

    assert_eq!(
        database.active_session_roles(owner, world, run, token).await.unwrap(),
        Some(vec![])
    );
}

#[sqlx::test]
async fn global_and_local_grants_apply_only_in_their_scope(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let other_world = super::world(&database, 1).await;
    let token = open(&database, owner, world).await;
    grant(&database, owner, None, "moderator").await;
    grant(&database, owner, Some(world), "game_master").await;
    grant(&database, owner, Some(other_world), "administrator").await;

    assert_eq!(
        database.active_session_roles(owner, world, run, token).await.unwrap(),
        Some(vec![GameMaster, Moderator])
    );
}

#[sqlx::test]
async fn revoking_a_grant_takes_effect_in_the_current_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    grant(&database, owner, None, "game_master").await;
    assert_eq!(
        database.active_session_roles(owner, world, run, token).await.unwrap(),
        Some(vec![GameMaster])
    );

    sqlx::query("DELETE FROM account_roles WHERE account_id = $1")
        .bind(owner.0)
        .execute(&database.pool)
        .await
        .unwrap();

    assert_eq!(
        database.active_session_roles(owner, world, run, token).await.unwrap(),
        Some(vec![])
    );
}

#[sqlx::test]
async fn replacing_and_closing_a_session_invalidate_its_role_lookup(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let former = open(&database, owner, world).await;
    grant(&database, owner, None, "game_master").await;
    let Opening::AlreadyOpen { observation, .. } = database.open_session(owner, world).await.unwrap() else {
        panic!("expected a session to replace");
    };
    let Takeover::Replaced(current) = database.take_over_session(owner, world, &observation).await.unwrap() else {
        panic!("expected a replacement session");
    };

    assert_eq!(
        database.active_session_roles(owner, world, run, former).await.unwrap(),
        None
    );
    assert_eq!(
        database.active_session_roles(owner, world, run, current).await.unwrap(),
        Some(vec![GameMaster])
    );

    database.close_session(current).await.unwrap();

    assert_eq!(
        database.active_session_roles(owner, world, run, current).await.unwrap(),
        None
    );
}

#[sqlx::test]
async fn another_accounts_or_world_runs_session_cannot_check_roles(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "owner").await;
    let other = account(&database, "other").await;
    let (world, run) = start_world(&database, 0).await;
    let (other_world, other_run) = start_world(&database, 1).await;
    let token = open(&database, owner, world).await;
    grant(&database, owner, None, "game_master").await;
    grant(&database, other, None, "administrator").await;

    assert_eq!(
        database.active_session_roles(other, world, run, token).await.unwrap(),
        None
    );
    assert_eq!(
        database
            .active_session_roles(owner, other_world, other_run, token)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        database
            .active_session_roles(owner, world, other_run, token)
            .await
            .unwrap(),
        None
    );
}

#[sqlx::test]
async fn a_role_revocation_waits_until_the_authorized_operation_finishes(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(character)).await;
    grant(&database, owner, None, "game_master").await;

    let guard = database
        .lock_active_session_roles(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guard.roles(), &[GameMaster]);
    let mut revocation = database.pool.acquire().await.unwrap();
    sqlx::query("SET lock_timeout TO '100ms'")
        .execute(&mut *revocation)
        .await
        .unwrap();
    let delete = "DELETE FROM account_roles WHERE account_id = $1";
    let blocked = sqlx::query(delete)
        .bind(owner.0)
        .execute(&mut *revocation)
        .await
        .unwrap_err();
    assert_eq!(blocked.as_database_error().unwrap().code().as_deref(), Some("55P03"));

    drop(guard);
    sqlx::query("RESET lock_timeout")
        .execute(&mut *revocation)
        .await
        .unwrap();
    sqlx::query(delete)
        .bind(owner.0)
        .execute(&mut *revocation)
        .await
        .unwrap();
    let guard = database
        .lock_active_session_roles(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert!(guard.roles().is_empty());
}

#[sqlx::test]
async fn a_pending_revocation_wins_over_a_later_authorization(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(character)).await;
    grant(&database, owner, Some(world), "game_master").await;

    let mut revocation = database.pool.begin().await.unwrap();
    let backend: i32 = sqlx::query_scalar("DELETE FROM account_roles WHERE account_id = $1 RETURNING pg_backend_pid()")
        .bind(owner.0)
        .fetch_one(&mut *revocation)
        .await
        .unwrap();
    let check = database.lock_active_session_roles(owner, world, run, token);
    tokio::pin!(check);
    tokio::select! {
        _ = &mut check => panic!("authorization finished before pending revocation committed"),
        () = wait_for_blocked_query(&mut revocation, backend) => {}
    }
    revocation.commit().await.unwrap();

    assert!(check.await.unwrap().unwrap().roles().is_empty());
}

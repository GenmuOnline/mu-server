use crate::CharacterRole::GameMaster;

use super::*;

async fn legacy_grant(database: &Database, account: AccountId, world: Option<WorldId>, role: &str) {
    sqlx::query("INSERT INTO account_roles (account_id, world_id, role, granted_by) VALUES ($1, $2, $3, 'console')")
        .bind(account.0)
        .bind(world.map(WorldId::number))
        .bind(role)
        .execute(&database.pool)
        .await
        .unwrap();
}

async fn set_role(database: &Database, character: CharacterId, role: Option<&str>) {
    let updated = sqlx::query("UPDATE characters SET staff_role = $1 WHERE id = $2")
        .bind(role)
        .bind(character.0)
        .execute(&database.pool)
        .await
        .unwrap();
    assert_eq!(updated.rows_affected(), 1);
}

#[sqlx::test(migrations = false)]
async fn upgrading_preserves_legacy_grants_without_authorizing_characters(pool: PgPool) {
    sqlx::migrate!("./migrations").run_to(12, &pool).await.unwrap();
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let (other_world, other_run) = start_world(&database, 1).await;
    legacy_grant(&database, owner, None, "moderator").await;
    legacy_grant(&database, owner, Some(world), "game_master").await;
    legacy_grant(&database, owner, Some(other_world), "administrator").await;
    let before = legacy_grants(&database).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(character)).await;

    database.migrate().await.unwrap();

    assert_eq!(legacy_grants(&database).await, before);
    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
    let guard = database
        .lock_active_session_role(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guard.role(), None);
    drop(guard);
    database.close_session(token).await.unwrap();
    assert!(!database.vip_can_enter(owner, world, "gold").await.unwrap());
    let Opening::Opened(token) = database
        .open_session_for_vip_run(owner, other_world, other_run, Some("gold"))
        .await
        .unwrap()
    else {
        panic!("expected the legacy administrator to enter without VIP");
    };
    select_character(&database, token, Some(character)).await;
    assert_eq!(
        database
            .active_session_role(owner, other_world, other_run, token)
            .await
            .unwrap(),
        Some(None)
    );
}

async fn legacy_grants(database: &Database) -> Vec<String> {
    sqlx::query_scalar("SELECT account_roles::text FROM account_roles ORDER BY id")
        .fetch_all(&database.pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn returning_to_selection_removes_staff_authority(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    set_role(&database, character, Some("game_master")).await;
    select_character(&database, token, Some(character)).await;
    select_character(&database, token, None).await;

    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
    assert!(
        database
            .lock_active_session_role(owner, world, run, token)
            .await
            .unwrap()
            .is_none()
    );
}

#[sqlx::test]
async fn a_sibling_has_no_staff_authority(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let staff = create(&database, owner, "Anna", 5).await.id;
    let sibling = create(&database, owner, "Bernard", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    set_role(&database, staff, Some("game_master")).await;
    select_character(&database, token, Some(staff)).await;
    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(Some(GameMaster))
    );
    select_character(&database, token, None).await;
    select_character(&database, token, Some(sibling)).await;

    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
    let guard = database
        .lock_active_session_role(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guard.role(), None);
}

#[sqlx::test]
async fn a_new_character_in_a_staff_slot_has_no_staff_authority(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let former = create(&database, owner, "Anna", 5).await;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    set_role(&database, former.id, Some("game_master")).await;
    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
    let replacement = create(&database, owner, "Bernard", 5).await;
    assert_eq!(former.slot, replacement.slot);
    select_character(&database, token, Some(replacement.id)).await;

    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
}

#[sqlx::test]
async fn an_active_session_with_no_grants_has_no_roles(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "webzen").await;
    let character = create(&database, owner, "Webzen", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(character)).await;

    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
}

#[sqlx::test]
async fn a_characters_role_applies_in_each_world_it_plays(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    set_role(&database, character, Some("game_master")).await;

    for number in [0, 1] {
        let (world, run) = start_world(&database, number).await;
        let token = open(&database, owner, world).await;
        select_character(&database, token, Some(character)).await;
        assert_eq!(
            database.active_session_role(owner, world, run, token).await.unwrap(),
            Some(Some(GameMaster))
        );
        let guard = database
            .lock_active_session_role(owner, world, run, token)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(guard.role(), Some(GameMaster));
        drop(guard);
        database.close_session(token).await.unwrap();
    }
}

#[sqlx::test]
async fn a_character_administrator_still_needs_vip_for_admission(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    set_role(&database, character, Some("administrator")).await;
    let (world, run) = start_world(&database, 0).await;

    assert_eq!(
        database
            .open_session_for_vip_run(owner, world, run, Some("gold"))
            .await
            .unwrap(),
        Opening::VipRequired
    );
}

#[sqlx::test]
async fn revoking_a_grant_takes_effect_in_the_current_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    let character = create(&database, owner, "Anna", 5).await.id;
    select_character(&database, token, Some(character)).await;
    set_role(&database, character, Some("game_master")).await;
    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(Some(GameMaster))
    );

    set_role(&database, character, None).await;

    assert_eq!(
        database.active_session_role(owner, world, run, token).await.unwrap(),
        Some(None)
    );
}

#[sqlx::test]
async fn replacing_and_closing_a_session_invalidate_its_role_lookup(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let former = open(&database, owner, world).await;
    let character = create(&database, owner, "Anna", 5).await.id;
    select_character(&database, former, Some(character)).await;
    set_role(&database, character, Some("game_master")).await;
    let Opening::AlreadyOpen { observation, .. } = database.open_session(owner, world).await.unwrap() else {
        panic!("expected a session to replace");
    };
    let Takeover::Replaced(current) = database.take_over_session(owner, world, &observation).await.unwrap() else {
        panic!("expected a replacement session");
    };

    assert_eq!(
        database.active_session_role(owner, world, run, former).await.unwrap(),
        None
    );
    assert!(
        database
            .lock_active_session_role(owner, world, run, former)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        database.active_session_role(owner, world, run, current).await.unwrap(),
        Some(Some(GameMaster))
    );

    database.close_session(current).await.unwrap();

    assert_eq!(
        database.active_session_role(owner, world, run, current).await.unwrap(),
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
    let character = create(&database, owner, "Anna", 5).await.id;
    select_character(&database, token, Some(character)).await;
    set_role(&database, character, Some("game_master")).await;

    assert_eq!(
        database.active_session_role(other, world, run, token).await.unwrap(),
        None
    );
    assert_eq!(
        database
            .active_session_role(owner, other_world, other_run, token)
            .await
            .unwrap(),
        None
    );
    assert_eq!(
        database
            .active_session_role(owner, world, other_run, token)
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
    set_role(&database, character, Some("game_master")).await;

    let guard = database
        .lock_active_session_role(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guard.role(), Some(GameMaster));
    let mut revocation = database.pool.acquire().await.unwrap();
    sqlx::query("SET lock_timeout TO '100ms'")
        .execute(&mut *revocation)
        .await
        .unwrap();
    let revoke = "UPDATE characters SET staff_role = NULL WHERE id = $1";
    let blocked = sqlx::query(revoke)
        .bind(character.0)
        .execute(&mut *revocation)
        .await
        .unwrap_err();
    assert_eq!(blocked.as_database_error().unwrap().code().as_deref(), Some("55P03"));

    drop(guard);
    sqlx::query("RESET lock_timeout")
        .execute(&mut *revocation)
        .await
        .unwrap();
    sqlx::query(revoke)
        .bind(character.0)
        .execute(&mut *revocation)
        .await
        .unwrap();
    let guard = database
        .lock_active_session_role(owner, world, run, token)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(guard.role(), None);
}

#[sqlx::test]
async fn a_pending_revocation_wins_over_a_later_authorization(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let character = create(&database, owner, "Anna", 5).await.id;
    let (world, run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(character)).await;
    set_role(&database, character, Some("game_master")).await;

    let mut revocation = database.pool.begin().await.unwrap();
    let backend: i32 =
        sqlx::query_scalar("UPDATE characters SET staff_role = NULL WHERE id = $1 RETURNING pg_backend_pid()")
            .bind(character.0)
            .fetch_one(&mut *revocation)
            .await
            .unwrap();
    let check = database.lock_active_session_role(owner, world, run, token);
    tokio::pin!(check);
    tokio::select! {
        _ = &mut check => panic!("authorization finished before pending revocation committed"),
        () = wait_for_blocked_query(&mut revocation, backend) => {}
    }
    revocation.commit().await.unwrap();

    assert_eq!(check.await.unwrap().unwrap().role(), None);
}

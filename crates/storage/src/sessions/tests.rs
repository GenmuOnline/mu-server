use std::time::Duration;

use sqlx::PgPool;

use crate::characters::tests::{account, create};
use crate::{
    AccountId, Announcement, CharacterId, Database, Deletion, Opening, RunId, Selection, SessionObservation,
    SessionToken, Takeover, WorldAnnouncement, WorldId,
};

mod inventory;
mod position;
mod roles;

async fn world(database: &Database, number: i16) -> WorldId {
    start_world(database, number).await.0
}

async fn start_world(database: &Database, number: i16) -> (WorldId, RunId) {
    let id = WorldId::new(number);
    let started = database
        .announce_world(
            &WorldAnnouncement {
                id,
                name: format!("World {number}"),
                address: "192.0.2.10".to_owned(),
                port: 55901,
                max_players: 200,
                is_listed: true,
            },
            Duration::from_secs(30),
        )
        .await
        .unwrap();
    let Announcement::Started(run) = started else {
        panic!("the world should be free")
    };
    (id, run)
}

async fn open(database: &Database, account: AccountId, world: WorldId) -> SessionToken {
    let Opening::Opened(token) = database.open_session(account, world).await.unwrap() else {
        panic!("session already exists")
    };
    token
}

async fn select_character(database: &Database, token: SessionToken, character: Option<CharacterId>) {
    assert_eq!(
        database.play_character(token, character).await.unwrap(),
        Selection::Selected
    );
}

#[sqlx::test]
async fn a_second_session_for_the_account_is_not_opened(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;

    open(&database, owner, first).await;
    sqlx::query!("UPDATE worlds SET last_seen_at = now() - interval '121 seconds' WHERE id = 0")
        .execute(&database.pool)
        .await
        .unwrap();

    let Opening::AlreadyOpen {
        world,
        world_seconds_since_seen: Some(seconds),
        ..
    } = database.open_session(owner, second).await.unwrap()
    else {
        panic!("the first world's session should still own the account")
    };
    assert_eq!(world, first);
    assert!(seconds >= 121);
}

#[sqlx::test]
async fn an_existing_session_can_be_observed_when_the_new_world_refuses_inserts(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    open(&database, owner, first).await;
    sqlx::query("ALTER TABLE account_sessions ADD CONSTRAINT only_the_first_world CHECK (world_id = 0)")
        .execute(&database.pool)
        .await
        .unwrap();

    assert!(matches!(
        database.open_session(owner, second).await.unwrap(),
        Opening::AlreadyOpen { world, .. } if world == first
    ));
}

#[sqlx::test]
async fn after_a_takeover_the_old_token_can_do_nothing(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    let previous = open(&database, owner, first).await;

    let old = observe(&database, owner, second).await;
    let Takeover::Replaced(current) = database.take_over_session(owner, second, &old).await.unwrap() else {
        panic!("the observed session changed");
    };
    assert_ne!(current, previous);
    assert_eq!(
        database.play_character(previous, Some(anna)).await.unwrap(),
        Selection::SessionGone
    );
    database.close_session(previous).await.unwrap();
    select_character(&database, current, Some(anna)).await;
    assert!(
        matches!(database.open_session(owner, first).await.unwrap(), Opening::AlreadyOpen { world, .. } if world == second)
    );
}

#[sqlx::test]
async fn a_world_clears_only_its_own_sessions(pool: PgPool) {
    let database = Database { pool };
    let anna = account(&database, "anna").await;
    let betsy = account(&database, "betsy").await;
    let (first, run) = start_world(&database, 0).await;
    let second = world(&database, 1).await;
    open(&database, anna, first).await;
    open(&database, betsy, second).await;

    assert_eq!(database.clear_sessions_of(first, run).await.unwrap(), 1);
    open(&database, anna, first).await;
    assert!(
        matches!(database.open_session(betsy, first).await.unwrap(), Opening::AlreadyOpen { world, .. } if world == second)
    );
}

#[sqlx::test]
async fn a_session_cannot_play_another_accounts_character(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let other = account(&database, "other").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let owner_token = open(&database, owner, world).await;
    let other_token = open(&database, other, world).await;

    assert_eq!(
        database.play_character(other_token, Some(anna)).await.unwrap(),
        Selection::CharacterUnavailable
    );
    assert_eq!(
        database.play_character(owner_token, Some(anna)).await.unwrap(),
        Selection::Selected
    );
}

#[sqlx::test]
async fn simultaneous_logins_open_only_one_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;

    let (one, two) = tokio::join!(
        database.open_session(owner, first),
        database.open_session(owner, second)
    );
    match (one.unwrap(), two.unwrap()) {
        (Opening::Opened(_), Opening::AlreadyOpen { world, .. }) => assert_eq!(world, first),
        (Opening::AlreadyOpen { world, .. }, Opening::Opened(_)) => assert_eq!(world, second),
        outcome => panic!("only one session may open: {outcome:?}"),
    }
}

#[sqlx::test]
async fn a_same_world_takeover_preserves_the_character_for_resumption(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let previous = open(&database, owner, world).await;
    select_character(&database, previous, Some(anna)).await;

    let old = observe(&database, owner, world).await;
    let Takeover::Replaced(current) = database.take_over_session(owner, world, &old).await.unwrap() else {
        panic!("the observed session changed");
    };

    assert_eq!(
        database.take_over_session(owner, world, &old).await.unwrap(),
        Takeover::Changed
    );
    assert_eq!(database.delete_character(owner, "Anna").await.unwrap(), Deletion::InUse);
    select_character(&database, current, None).await;
    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
}

#[sqlx::test]
async fn a_takeover_in_another_world_returns_to_character_selection(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    let previous = open(&database, owner, first).await;
    select_character(&database, previous, Some(anna)).await;

    let old = observe(&database, owner, second).await;
    let Takeover::Replaced(current) = database.take_over_session(owner, second, &old).await.unwrap() else {
        panic!("the observed session changed");
    };

    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
    select_character(&database, current, None).await;
}

#[sqlx::test]
async fn a_deleted_character_cannot_be_selected_with_its_old_id(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let token = open(&database, owner, world).await;
    database.delete_character(owner, "Anna").await.unwrap();

    assert_eq!(
        database.play_character(token, Some(anna)).await.unwrap(),
        Selection::CharacterUnavailable
    );
    select_character(&database, token, None).await;
    assert!(matches!(
        database.open_session(owner, world).await.unwrap(),
        Opening::AlreadyOpen { .. }
    ));
}

#[sqlx::test]
async fn returning_to_character_selection_keeps_the_session_open(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(anna)).await;

    select_character(&database, token, None).await;

    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
    assert!(matches!(
        database.open_session(owner, world).await.unwrap(),
        Opening::AlreadyOpen { .. }
    ));
}

async fn observe(database: &Database, account: AccountId, world: WorldId) -> SessionObservation {
    let Opening::AlreadyOpen { observation, .. } = database.open_session(account, world).await.unwrap() else {
        panic!("the account should already have a session")
    };
    observation
}

#[sqlx::test]
async fn only_one_replacement_of_the_observed_session_wins(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    let third = world(&database, 2).await;
    open(&database, owner, first).await;
    let observed = observe(&database, owner, second).await;

    let (two, three) = tokio::join!(
        database.take_over_session(owner, second, &observed),
        database.take_over_session(owner, third, &observed),
    );

    let (token, winner) = match (two.unwrap(), three.unwrap()) {
        (Takeover::Replaced(token), Takeover::Changed) => (token, second),
        (Takeover::Changed, Takeover::Replaced(token)) => (token, third),
        outcomes => panic!("exactly one replacement should win: {outcomes:?}"),
    };
    select_character(&database, token, None).await;
    assert!(
        matches!(database.open_session(owner, first).await.unwrap(), Opening::AlreadyOpen { world, .. } if world == winner)
    );
}

#[sqlx::test]
async fn a_world_that_renewed_after_observation_keeps_its_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    let previous = open(&database, owner, first).await;
    let observed = observe(&database, owner, second).await;
    sqlx::query!("UPDATE worlds SET last_seen_at = last_seen_at + interval '1 second' WHERE id = 0")
        .execute(&database.pool)
        .await
        .unwrap();

    assert_eq!(
        database.take_over_session(owner, second, &observed).await.unwrap(),
        Takeover::Changed
    );
    select_character(&database, previous, None).await;
}

#[sqlx::test]
async fn a_character_in_use_cannot_be_deleted_until_it_leaves_play(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let token = open(&database, owner, world).await;
    select_character(&database, token, Some(anna)).await;

    assert_eq!(database.delete_character(owner, "Anna").await.unwrap(), Deletion::InUse);
    select_character(&database, token, None).await;

    assert_eq!(
        database.delete_character(owner, "Anna").await.unwrap(),
        Deletion::Deleted
    );
}

#[sqlx::test]
async fn selection_and_deletion_cannot_both_win(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let anna = create(&database, owner, "Anna", 5).await.id;
    let world = world(&database, 0).await;
    let token = open(&database, owner, world).await;

    let (played, deleted) = tokio::join!(
        database.play_character(token, Some(anna)),
        database.delete_character(owner, "Anna"),
    );

    assert!(matches!(
        (played.unwrap(), deleted.unwrap()),
        (Selection::Selected, Deletion::InUse) | (Selection::CharacterUnavailable, Deletion::Deleted)
    ));
}

#[sqlx::test]
async fn a_different_world_run_with_the_same_heartbeat_keeps_its_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let second = world(&database, 1).await;
    let previous = open(&database, owner, first).await;
    let observed = observe(&database, owner, second).await;
    sqlx::query!("UPDATE worlds SET run_id = gen_random_uuid() WHERE id = 0")
        .execute(&database.pool)
        .await
        .unwrap();

    assert_eq!(
        database.take_over_session(owner, second, &observed).await.unwrap(),
        Takeover::Changed
    );
    select_character(&database, previous, None).await;
}

#[sqlx::test]
async fn an_old_run_cannot_clear_the_new_runs_sessions(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, old_run) = start_world(&database, 0).await;
    database.retire_world(world, old_run).await.unwrap();
    let (_, current_run) = start_world(&database, 0).await;
    let token = open(&database, owner, world).await;

    assert_eq!(database.clear_sessions_of(world, old_run).await.unwrap(), 0);
    select_character(&database, token, None).await;
    assert_eq!(database.clear_sessions_of(world, current_run).await.unwrap(), 1);
}

#[sqlx::test]
async fn a_replaced_run_cannot_open_a_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, old_run) = start_world(&database, 0).await;
    database.retire_world(world, old_run).await.unwrap();
    let (_, current_run) = start_world(&database, 0).await;

    assert_eq!(
        database.open_session_for_run(owner, world, old_run).await.unwrap(),
        Opening::WorldTaken
    );
    assert!(matches!(
        database.open_session_for_run(owner, world, current_run).await.unwrap(),
        Opening::Opened(_)
    ));
}

#[sqlx::test]
async fn a_replaced_run_cannot_take_over_a_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let first = world(&database, 0).await;
    let previous = open(&database, owner, first).await;
    let (second, old_run) = start_world(&database, 1).await;
    let observed = observe(&database, owner, second).await;
    database.retire_world(second, old_run).await.unwrap();
    let (_, current_run) = start_world(&database, 1).await;

    assert_eq!(
        database
            .take_over_for_run(owner, (second, old_run), &observed, || false)
            .await
            .unwrap(),
        Takeover::WorldTaken
    );
    assert!(observe(&database, owner, second).await.owns(previous));
    assert!(matches!(
        database
            .take_over_for_run(owner, (second, current_run), &observed, || false)
            .await
            .unwrap(),
        Takeover::Replaced(_)
    ));
}

#[sqlx::test]
async fn a_cancelled_takeover_keeps_the_observed_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let previous = open(&database, owner, world).await;
    let observed = observe(&database, owner, world).await;

    assert_eq!(
        database
            .take_over_for_run(owner, (world, run), &observed, || true)
            .await
            .unwrap(),
        Takeover::Changed
    );
    assert!(observe(&database, owner, world).await.owns(previous));
}

#[sqlx::test]
async fn client_settings_survive_returning_to_character_selection(pool: PgPool) {
    let database = Database { pool };
    let (_, token, character) = playing_character(&database).await;
    let settings = [0xa5; 64];

    assert_eq!(database.client_settings(character).await.unwrap(), None);
    assert!(
        database
            .save_client_settings(token, character, &settings)
            .await
            .unwrap()
    );
    assert_eq!(database.stop_playing(token).await.unwrap(), Selection::Selected);
    select_character(&database, token, Some(character)).await;

    assert_eq!(
        database.client_settings(character).await.unwrap().as_deref(),
        Some(settings.as_slice())
    );
}

#[sqlx::test]
async fn client_settings_longer_than_the_field_are_refused(pool: PgPool) {
    let database = Database { pool };
    let (_, token, character) = playing_character(&database).await;

    assert!(database.save_client_settings(token, character, &[0; 65]).await.is_err());
    assert_eq!(database.client_settings(character).await.unwrap(), None);
}

#[sqlx::test]
async fn client_settings_cannot_be_written_by_another_account(pool: PgPool) {
    let database = Database { pool };
    let (_, _, character) = playing_character(&database).await;
    let other = account(&database, "other").await;
    let other_character = create(&database, other, "Betsy", 5).await.id;
    let token = open(&database, other, WorldId::new(0)).await;
    select_character(&database, token, Some(other_character)).await;

    assert!(!database.save_client_settings(token, character, &[1]).await.unwrap());
    assert_eq!(database.client_settings(character).await.unwrap(), None);
}

#[sqlx::test]
async fn a_replaced_session_cannot_write_client_settings_or_deselect_the_character(pool: PgPool) {
    let database = Database { pool };
    let (owner, previous, character) = playing_character(&database).await;
    let world = WorldId::new(0);
    let observed = observe(&database, owner, world).await;
    let Takeover::Replaced(current) = database.take_over_session(owner, world, &observed).await.unwrap() else {
        panic!("the observed session changed")
    };

    assert_eq!(database.stop_playing(previous).await.unwrap(), Selection::SessionGone);
    assert!(database.save_client_settings(current, character, &[1]).await.unwrap());
    assert!(!database.save_client_settings(previous, character, &[2]).await.unwrap());
    assert_eq!(database.client_settings(character).await.unwrap(), Some(vec![1]));
}

#[sqlx::test]
async fn client_settings_cannot_be_written_after_deselecting_the_character(pool: PgPool) {
    let database = Database { pool };
    let (_, token, character) = playing_character(&database).await;

    assert_eq!(database.stop_playing(token).await.unwrap(), Selection::Selected);
    assert!(!database.save_client_settings(token, character, &[1]).await.unwrap());
    assert_eq!(database.client_settings(character).await.unwrap(), None);
}

async fn playing_character(database: &Database) -> (AccountId, SessionToken, CharacterId) {
    let owner = account(database, "tester").await;
    let character = create(database, owner, "Anna", 5).await.id;
    let world = world(database, 0).await;
    let token = open(database, owner, world).await;
    select_character(database, token, Some(character)).await;
    (owner, token, character)
}

#[sqlx::test]
async fn a_pending_deselection_wins_over_a_late_client_settings_save(pool: PgPool) {
    let database = Database { pool };
    let (_, token, character) = playing_character(&database).await;
    let mut deselection = database.pool.begin().await.unwrap();
    let backend: i32 = sqlx::query_scalar(
        "UPDATE account_sessions SET character_id = NULL WHERE character_id = $1 RETURNING pg_backend_pid()",
    )
    .bind(character.0)
    .fetch_one(&mut *deselection)
    .await
    .unwrap();

    let save = database.save_client_settings(token, character, &[1]);
    tokio::pin!(save);
    tokio::select! {
        result = &mut save => panic!("save finished before deselection committed: {result:?}"),
        () = wait_for_blocked_query(&mut deselection, backend) => {}
    }
    deselection.commit().await.unwrap();

    assert!(!save.await.unwrap());
    assert_eq!(database.client_settings(character).await.unwrap(), None);
}

async fn wait_for_blocked_query(connection: &mut sqlx::PgConnection, backend: i32) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let blocked: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE NOT granted AND $1 = ANY(pg_blocking_pids(pid)))",
            )
            .bind(backend)
            .fetch_one(&mut *connection)
            .await
            .unwrap();
            if blocked {
                break;
            }
        }
    })
    .await
    .unwrap();
}

#[sqlx::test]
async fn checking_ownership_never_reopens_a_missing_session(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "tester").await;
    let (world, run) = start_world(&database, 0).await;
    let (_, other) = start_world(&database, 1).await;
    let first = open(&database, owner, world).await;

    assert!(database.owns_session(owner, run, first).await.unwrap());
    assert!(!database.owns_session(owner, other, first).await.unwrap());
    database.close_session(first).await.unwrap();
    assert!(!database.owns_session(owner, run, first).await.unwrap());

    let second = open(&database, owner, world).await;
    assert!(!database.owns_session(owner, run, first).await.unwrap());
    assert!(database.owns_session(owner, run, second).await.unwrap());
}

#[sqlx::test]
async fn vip_admission_checks_scope_and_time_and_preserves_duplicate_session(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (first, run) = start_world(&database, 10).await;
    let (second, second_run) = start_world(&database, 11).await;
    let terms = VipTerms {
        package: "gold",
        world: Some(first),
        days: NonZeroU32::new(1).unwrap(),
        schedule: VipSchedule::Consecutive,
    };
    assert_eq!(
        database
            .open_session_for_vip_run(owner, first, run, Some("gold"))
            .await
            .unwrap(),
        Opening::VipRequired
    );
    database.grant_vip(owner, terms).await.unwrap();
    assert!(!database.vip_can_enter(owner, second, "gold").await.unwrap());
    assert!(database.vip_can_enter(owner, first, "gold").await.unwrap());
    assert!(matches!(
        database
            .open_session_for_vip_run(owner, first, run, Some("gold"))
            .await
            .unwrap(),
        Opening::Opened(_)
    ));
    assert!(matches!(
        database
            .open_session_for_vip_run(owner, second, second_run, Some("gold"))
            .await
            .unwrap(),
        Opening::AlreadyOpen { .. }
    ));
    sqlx::query("UPDATE account_vip_grants SET starts_at = statement_timestamp() + interval '1 day', expires_at = statement_timestamp() + interval '2 days'")
        .execute(&database.pool).await.unwrap();
    assert!(!database.vip_can_enter(owner, first, "gold").await.unwrap());
    let grants = database.vip_grants(owner, first).await.unwrap();
    assert_eq!(grants.len(), 1);
    assert!(!grants[0].active);
    sqlx::query("UPDATE account_vip_grants SET starts_at = statement_timestamp() - interval '2 days', expires_at = statement_timestamp() - interval '1 day'")
        .execute(&database.pool).await.unwrap();
    assert!(database.vip_grants(owner, first).await.unwrap().is_empty());
}

#[sqlx::test]
async fn concurrent_vip_renewals_are_consecutive_and_takeover_is_rolled_back_when_expired(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (world, run) = start_world(&database, 10).await;
    let previous = open(&database, owner, world).await;
    let observed = observe(&database, owner, world).await;
    let terms = VipTerms {
        package: "gold",
        world: None,
        days: NonZeroU32::new(1).unwrap(),
        schedule: VipSchedule::Consecutive,
    };
    let (first, second) = tokio::join!(database.grant_vip(owner, terms), database.grant_vip(owner, terms));
    let first = first.unwrap();
    let second = second.unwrap();
    assert!(first.expires_at == second.starts_at || second.expires_at == first.starts_at);
    sqlx::query("UPDATE account_vip_grants SET starts_at = statement_timestamp() - interval '2 days', expires_at = statement_timestamp() - interval '1 day'")
        .execute(&database.pool).await.unwrap();
    assert_eq!(
        database
            .take_over_for_vip_run(owner, (world, run, Some("gold")), &observed, || false)
            .await
            .unwrap(),
        Takeover::VipRequired
    );
    assert!(database.owns_session(owner, run, previous).await.unwrap());
}

#[sqlx::test]
async fn vip_admission_allows_only_administrators_in_their_scope(pool: PgPool) {
    let database = Database { pool };
    let owner = account(&database, "admin").await;
    let first = world(&database, 10).await;
    let second = world(&database, 11).await;
    sqlx::query("INSERT INTO account_roles (account_id, world_id, role, granted_by) VALUES ($1, $2, 'administrator', 'console')")
        .bind(owner.0).bind(first.number()).execute(&database.pool).await.unwrap();
    assert!(database.vip_can_enter(owner, first, "gold").await.unwrap());
    assert!(!database.vip_can_enter(owner, second, "gold").await.unwrap());
    sqlx::query("UPDATE account_roles SET role = 'game_master'")
        .execute(&database.pool)
        .await
        .unwrap();
    assert!(!database.vip_can_enter(owner, first, "gold").await.unwrap());
}

#[sqlx::test]
async fn concurrent_vip_grants_can_overlap(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let world = world(&database, 10).await;
    let terms = VipTerms {
        package: "gold",
        world: Some(world),
        days: NonZeroU32::new(1).unwrap(),
        schedule: VipSchedule::Concurrent,
    };
    let first = database.grant_vip(owner, terms).await.unwrap();
    let second = database.grant_vip(owner, terms).await.unwrap();
    assert!(second.starts_at < first.expires_at);
    assert!(first.active && second.active);
}

#[sqlx::test]
async fn cancellation_while_waiting_for_vip_check_preserves_session(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (world, run) = start_world(&database, 10).await;
    let previous = open(&database, owner, world).await;
    let observed = observe(&database, owner, world).await;
    database
        .grant_vip(
            owner,
            VipTerms {
                package: "gold",
                world: None,
                days: NonZeroU32::new(1).unwrap(),
                schedule: VipSchedule::Concurrent,
            },
        )
        .await
        .unwrap();
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE account_vip_grants IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let cancelled = AtomicBool::new(false);
    let takeover = database.take_over_for_vip_run(owner, (world, run, Some("gold")), &observed, || {
        cancelled.load(Ordering::SeqCst)
    });
    let release = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE '%FROM account_vip_grants%')")
                    .fetch_one(&database.pool).await.unwrap();
                if waiting { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        cancelled.store(true, Ordering::SeqCst);
        blocker.commit().await.unwrap();
    };
    let (result, ()) = tokio::join!(takeover, release);
    assert_eq!(result.unwrap(), Takeover::Changed);
    assert!(database.owns_session(owner, run, previous).await.unwrap());
}

#[sqlx::test]
async fn vip_renewals_serialize_even_when_connections_default_to_repeatable_read(
    options: sqlx::postgres::PgPoolOptions,
    connection: sqlx::postgres::PgConnectOptions,
) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    use std::time::Duration;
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
    let owner = account(&database, "viptester").await;
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM accounts WHERE id = $1 FOR NO KEY UPDATE")
        .bind(owner.0)
        .execute(&mut *blocker)
        .await
        .unwrap();
    let terms = VipTerms {
        package: "gold",
        world: None,
        days: NonZeroU32::new(1).unwrap(),
        schedule: VipSchedule::Consecutive,
    };
    let renewals = async { tokio::join!(database.grant_vip(owner, terms), database.grant_vip(owner, terms)) };
    let release = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE '%FOR NO KEY UPDATE%'")
                    .fetch_one(&database.pool).await.unwrap();
                if waiting >= 2 { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        blocker.commit().await.unwrap();
    };
    let ((first, second), ()) = tokio::join!(renewals, release);
    let (first, second) = (first.unwrap(), second.unwrap());
    assert!(first.expires_at == second.starts_at || second.expires_at == first.starts_at);
}

#[sqlx::test]
async fn vip_expiring_during_takeover_lookup_preserves_session(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    use std::time::Duration;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (world, run) = start_world(&database, 10).await;
    let previous = open(&database, owner, world).await;
    let observed = observe(&database, owner, world).await;
    database
        .grant_vip(
            owner,
            VipTerms {
                package: "gold",
                world: None,
                days: NonZeroU32::new(1).unwrap(),
                schedule: VipSchedule::Concurrent,
            },
        )
        .await
        .unwrap();
    sqlx::query("UPDATE account_vip_grants SET expires_at = clock_timestamp() + interval '2 seconds'")
        .execute(&database.pool)
        .await
        .unwrap();
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE account_vip_grants IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let takeover = database.take_over_for_vip_run(owner, (world, run, Some("gold")), &observed, || false);
    let release = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock' AND query LIKE '%FROM account_vip_grants%')").fetch_one(&database.pool).await.unwrap();
                if waiting { break; }
                tokio::task::yield_now().await;
            }
            loop {
                let expired: bool = sqlx::query_scalar("SELECT clock_timestamp() >= expires_at FROM account_vip_grants").fetch_one(&mut *blocker).await.unwrap();
                if expired { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        blocker.commit().await.unwrap();
    };
    let (result, ()) = tokio::join!(takeover, release);
    assert_eq!(result.unwrap(), Takeover::VipRequired);
    assert!(database.owns_session(owner, run, previous).await.unwrap());
}

#[sqlx::test]
async fn vip_expiring_during_initial_insert_does_not_open_a_session(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    use std::time::Duration;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (world, run) = start_world(&database, 10).await;
    database
        .grant_vip(
            owner,
            VipTerms {
                package: "gold",
                world: None,
                days: NonZeroU32::new(1).unwrap(),
                schedule: VipSchedule::Concurrent,
            },
        )
        .await
        .unwrap();
    sqlx::query("UPDATE account_vip_grants SET expires_at = clock_timestamp() + interval '2 seconds'")
        .execute(&database.pool)
        .await
        .unwrap();
    sqlx::query("CREATE FUNCTION wait_before_session_insert() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN PERFORM pg_advisory_xact_lock(1234567); RETURN NEW; END $$")
        .execute(&database.pool).await.unwrap();
    sqlx::query("CREATE TRIGGER wait_before_insert BEFORE INSERT ON account_sessions FOR EACH ROW EXECUTE FUNCTION wait_before_session_insert()")
        .execute(&database.pool).await.unwrap();
    let mut blocker = database.pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(1234567)")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let opening = database.open_session_for_vip_run(owner, world, run, Some("gold"));
    let release = async {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE datname = current_database() AND wait_event = 'advisory' AND query LIKE '%INSERT INTO account_sessions%')").fetch_one(&database.pool).await.unwrap();
                if waiting { break; }
                tokio::task::yield_now().await;
            }
            loop {
                let expired: bool = sqlx::query_scalar("SELECT clock_timestamp() >= expires_at FROM account_vip_grants").fetch_one(&database.pool).await.unwrap();
                if expired { break; }
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
        blocker.commit().await.unwrap();
    };
    let (result, ()) = tokio::join!(opening, release);
    assert_eq!(result.unwrap(), Opening::VipRequired);
    assert!(matches!(
        database.open_session(owner, world).await.unwrap(),
        Opening::Opened(_)
    ));
}

#[sqlx::test]
async fn vip_grants_record_the_schedule_in_global_and_world_scope(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let world = world(&database, 10).await;
    let terms = VipTerms {
        package: "gold",
        world: None,
        days: NonZeroU32::new(1).unwrap(),
        schedule: VipSchedule::Consecutive,
    };
    let global = database.grant_vip(owner, terms).await.unwrap();
    let local = database
        .grant_vip(
            owner,
            VipTerms {
                world: Some(world),
                ..terms
            },
        )
        .await
        .unwrap();
    let overlapping = database
        .grant_vip(
            owner,
            VipTerms {
                world: Some(world),
                schedule: VipSchedule::Concurrent,
                ..terms
            },
        )
        .await
        .unwrap();
    assert!(!global.overlap && !local.overlap && overlapping.overlap);
    let grants = database.vip_grants(owner, world).await.unwrap();
    assert_eq!(grants.len(), 3);
    assert!(grants.iter().any(|grant| grant.world.is_none() && !grant.overlap));
    assert!(grants.iter().any(|grant| grant.world == Some(world) && !grant.overlap));
    assert!(grants.iter().any(|grant| grant.world == Some(world) && grant.overlap));
}

mod ground;

#[sqlx::test]
async fn vip_windows_give_the_time_left_of_the_grants_of_the_world(pool: PgPool) {
    use crate::{VipSchedule, VipTerms};
    use std::num::NonZeroU32;
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    let (here, elsewhere) = (world(&database, 10).await, world(&database, 11).await);
    let terms = |package, world| VipTerms {
        package,
        world,
        days: NonZeroU32::MIN,
        schedule: VipSchedule::Consecutive,
    };
    database.grant_vip(owner, terms("gold", None)).await.unwrap();
    database.grant_vip(owner, terms("gold", None)).await.unwrap();
    database
        .grant_vip(owner, terms("hunter", Some(elsewhere)))
        .await
        .unwrap();

    let windows = database.vip_windows(owner, here).await.unwrap();

    let day = Duration::from_secs(86_400);
    let [running, later] = windows.as_slice() else {
        panic!("two grants of this world: {windows:?}");
    };
    assert_eq!((running.package.as_str(), running.starts_in), ("gold", Duration::ZERO));
    assert!(running.ends_in > day - Duration::from_secs(60) && running.ends_in <= day);
    assert!(later.starts_in > Duration::ZERO && later.ends_in > later.starts_in);
}

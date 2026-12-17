use std::io::Read;
use std::time::Duration;

use sqlx::PgPool;
use storage::{AccountId, CharacterSummary, Creation, Database, Deletion, NewAccount, NewCharacter, PoolLimits};
use tokio::time::{sleep, timeout};

use crate::program::{Running, config_text, start_on, type_into, url_of, wait_for_exit};

async fn with_account(pool: &PgPool) -> (Database, AccountId) {
    let database = Database::connect_lazy(
        &url_of(pool),
        PoolLimits {
            connections: 2,
            acquire: Duration::from_secs(5),
        },
    )
    .expect("a valid address");
    database.migrate().await.expect("migrate");
    let NewAccount::Created(account) = database
        .create_account("Tester", "$argon2id$test", "$argon2id$test")
        .await
        .expect("create account")
    else {
        panic!("the account already exists");
    };
    (database, account)
}

async fn create(database: &Database, account: AccountId, name: &str) -> CharacterSummary {
    let starter = NewCharacter {
        name: name.to_owned(),
        class: "dark_wizard".to_owned(),
        strength: 18,
        agility: 18,
        vitality: 15,
        energy: 30,
        command: 0,
        current_health: 60.0,
        current_mana: 60.0,
        map_number: 0,
        position_x: 182,
        position_y: 128,
    };
    let Creation::Created(character) = database.create_character(account, &starter, 5).await.unwrap() else {
        panic!("could not create {name}");
    };
    character
}

async fn delete(database: &Database, account: AccountId, name: &str) {
    assert_eq!(
        database.delete_character(account, name).await.unwrap(),
        Deletion::Deleted
    );
}

fn quit(mut running: Running) -> String {
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success());
    let mut screen = String::new();
    running
        .child
        .stdout
        .as_mut()
        .expect("piped stdout")
        .read_to_string(&mut screen)
        .expect("read stdout");
    screen
}

#[sqlx::test]
async fn character_restore_puts_a_deleted_character_back_in_the_list(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    let restored = create(&database, account, "Nora").await;
    delete(&database, account, "Nora").await;
    assert!(database.list_characters(account).await.unwrap().is_empty());

    let mut running = start_on("character-restore", &url_of(&pool), config_text);
    type_into(&mut running, "CHARACTER Restore nora\n");
    let screen = quit(running);

    assert_eq!(database.list_characters(account).await.unwrap(), [restored], "{screen}");
    assert!(screen.contains("character `Nora` restored"), "{screen}");
}

#[sqlx::test]
async fn character_restore_accepts_a_name_with_internal_spaces(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    let restored = create(&database, account, "Ana  Maria").await;
    delete(&database, account, "Ana  Maria").await;

    let mut running = start_on("character-restore-spaces", &url_of(&pool), config_text);
    type_into(&mut running, "character restore Ana  Maria\n");
    let screen = quit(running);

    assert_eq!(database.list_characters(account).await.unwrap(), [restored], "{screen}");
}

#[sqlx::test]
async fn character_restore_reports_when_the_account_has_no_free_slot(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    create(&database, account, "Nora").await;
    delete(&database, account, "Nora").await;
    for name in ["Anna", "Betsy"] {
        create(&database, account, name).await;
    }

    let mut running = start_on("character-restore-full", &url_of(&pool), |address| {
        config_text(address) + "\n[characters]\nper_account = 2\n"
    });
    type_into(&mut running, "character restore Nora\n");
    let screen = quit(running);

    assert!(screen.contains("the account has no free character slot"), "{screen}");
}

#[sqlx::test]
async fn character_restore_reports_when_there_is_no_deleted_character_by_that_name(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    create(&database, account, "Nora").await;

    let mut running = start_on("character-restore-active", &url_of(&pool), config_text);
    type_into(&mut running, "character restore Nora\n");
    let screen = quit(running);

    assert!(screen.contains("there is no deleted character `Nora`"), "{screen}");
}

async fn age_deletion(pool: &PgPool, name: &str, days: i32) {
    sqlx::query("UPDATE characters SET deleted_at = now() - make_interval(days => $1) WHERE name = $2")
        .bind(days)
        .bind(name)
        .execute(pool)
        .await
        .expect("age the deletion");
}

async fn wait_until_purged(pool: &PgPool, name: &str) -> bool {
    timeout(Duration::from_secs(5), async {
        while sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM characters WHERE name = $1)")
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap()
        {
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .is_ok()
}

#[sqlx::test]
async fn character_purge_keeps_active_characters_and_recent_deletions_with_default_retention(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    let active = create(&database, account, "Anna").await;
    create(&database, account, "Nora").await;
    create(&database, account, "Betsy").await;
    delete(&database, account, "Nora").await;
    delete(&database, account, "Betsy").await;
    age_deletion(&pool, "Nora", 31).await;
    age_deletion(&pool, "Betsy", 29).await;

    let mut running = start_on("character-purge-defaults", &url_of(&pool), config_text);
    let purged = wait_until_purged(&pool, "Nora").await;
    type_into(&mut running, "character restore Betsy\n");
    let screen = quit(running);

    assert!(purged, "{screen}");
    assert!(screen.contains("character `Betsy` restored"), "{screen}");
    assert_eq!(database.list_characters(account).await.unwrap().first(), Some(&active));
}

#[sqlx::test]
async fn character_purge_repeats_at_the_configured_interval_with_the_configured_retention(pool: PgPool) {
    let (database, account) = with_account(&pool).await;
    create(&database, account, "Nora").await;
    create(&database, account, "Betsy").await;
    delete(&database, account, "Nora").await;
    delete(&database, account, "Betsy").await;
    age_deletion(&pool, "Nora", 3).await;

    let running = start_on("character-purge-configured", &url_of(&pool), |address| {
        config_text(address) + "\n[characters]\npurge_interval_seconds = 1\nretention_days = 2\n"
    });
    let first_purge = wait_until_purged(&pool, "Nora").await;
    age_deletion(&pool, "Betsy", 3).await;
    let next_purge = first_purge && wait_until_purged(&pool, "Betsy").await;
    let screen = quit(running);

    assert!(first_purge, "the first run did not purge Nora: {screen}");
    assert!(next_purge, "the next run did not purge Betsy: {screen}");
}

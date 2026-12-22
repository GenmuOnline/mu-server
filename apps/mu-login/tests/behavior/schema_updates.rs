use std::io::Read;
use std::time::Duration;

use config::SchemaUpdates;
use mu_login::store::Store;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use storage::{Database, PoolLimits};

use crate::program::{config_text, free_address, start_on, type_into, url_of, wait_for_exit};
use crate::terminal::Terminal;

static MIGRATIONS: Migrator = sqlx::migrate!("../../crates/storage/migrations");
const INSTALLED_BEFORE: i64 = 2;

async fn installation_before_characters(pool: &PgPool) {
    MIGRATIONS
        .run_to(INSTALLED_BEFORE, pool)
        .await
        .expect("migrate through 0002");
}

async fn applied_versions(pool: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .expect("read the migration history")
}

fn terminal_asking(pool: &PgPool) -> Terminal {
    let config = format!(
        "[client]\nlisten = \"{}\"\nobfuscation = false\nlauncher_version = \"0.97.02\"\n",
        free_address()
    );
    Terminal::start("mu-login", env!("CARGO_BIN_EXE_mu-login"), &config, Some(&url_of(pool)))
}

fn lazy_database(pool: &PgPool) -> Database {
    let limits = PoolLimits {
        connections: 2,
        acquire: Duration::from_secs(5),
    };
    Database::connect_lazy(&url_of(pool), limits).expect("a valid address")
}

#[sqlx::test(migrations = false)]
async fn an_empty_database_is_installed_at_start_without_a_question(pool: PgPool) {
    let mut running = start_on("schema-empty", &url_of(&pool), config_text);
    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success());
    assert_eq!(applied_versions(&pool).await.len(), MIGRATIONS.iter().len());
}

#[sqlx::test(migrations = false)]
async fn without_a_terminal_it_does_not_start_while_migrations_are_pending(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut running = start_on("schema-piped", &url_of(&pool), config_text);

    assert!(!wait_for_exit(&mut running).success());
    let mut error = String::new();
    running
        .child
        .stderr
        .as_mut()
        .expect("piped stderr")
        .read_to_string(&mut error)
        .expect("stderr");
    assert!(
        error.contains("0003 characters sessions") && error.contains("schema_updates"),
        "{error}"
    );
    assert_eq!(applied_versions(&pool).await, [1, 2]);
}

#[sqlx::test(migrations = false)]
async fn answering_y_on_a_terminal_applies_the_update(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut terminal = terminal_asking(&pool);

    terminal.wait_for(0, "the question", |output| output.contains("(y/n)").then_some(()));
    let answered = terminal.send("y\r");
    terminal.expect_prompt(answered, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();

    assert_eq!(applied_versions(&pool).await.len(), MIGRATIONS.iter().len());
}

#[sqlx::test(migrations = false)]
async fn answering_n_on_a_terminal_stops_and_changes_nothing(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut terminal = terminal_asking(&pool);

    terminal.wait_for(0, "the question", |output| output.contains("(y/n)").then_some(()));
    terminal.send("n\r");
    terminal.expect_failed_exit();

    assert_eq!(applied_versions(&pool).await, [1, 2]);
}

#[sqlx::test(migrations = false)]
async fn a_database_that_answers_later_stays_unused_while_migrations_wait_for_an_answer(pool: PgPool) {
    installation_before_characters(&pool).await;
    let store = Store::new(lazy_database(&pool)).with_schema_updates(SchemaUpdates::Ask);

    let error = store
        .ready()
        .await
        .err()
        .expect("pending migrations are not applied")
        .to_string();

    assert!(
        error.contains("0003 characters sessions") && error.contains("schema_updates"),
        "{error}"
    );
    assert_eq!(applied_versions(&pool).await, [1, 2]);
}

#[sqlx::test(migrations = false)]
async fn a_database_that_answers_later_is_updated_when_the_configuration_says_apply(pool: PgPool) {
    installation_before_characters(&pool).await;
    let store = Store::new(lazy_database(&pool)).with_schema_updates(SchemaUpdates::Apply);

    store.ready().await.expect("applied without asking");

    assert_eq!(applied_versions(&pool).await.len(), MIGRATIONS.iter().len());
}

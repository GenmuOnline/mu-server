use sqlx::PgPool;
use sqlx::migrate::Migrator;

use super::{read_stderr, spawn_updating, type_into, url_of, wait_for_exit};
use crate::support::{config_text, free_address};
use crate::terminal::Terminal;

const PROGRAM: &str = env!("CARGO_BIN_EXE_mu-world");
static MIGRATIONS: Migrator = sqlx::migrate!("../../crates/storage/migrations");
const INSTALLED_BEFORE: i64 = 2;

async fn installation_before_characters(pool: &PgPool) {
    MIGRATIONS
        .run_to(INSTALLED_BEFORE, pool)
        .await
        .expect("migrate through 0002");
    sqlx::raw_sql(
        "INSERT INTO accounts (login_name, password_hash, email) VALUES ('keeper', '$argon2id$fixture', 'keeper@example.test')",
    )
        .execute(pool)
        .await
        .expect("insert an account");
}

async fn applied_versions(pool: &PgPool) -> Vec<i64> {
    sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .expect("read the migration history")
}

async fn account_kept(pool: &PgPool) -> bool {
    sqlx::query_scalar("SELECT EXISTS (SELECT FROM accounts WHERE login_name = 'keeper')")
        .fetch_one(pool)
        .await
        .expect("read the account")
}

fn pending_count() -> usize {
    MIGRATIONS.iter().len() - usize::try_from(INSTALLED_BEFORE).expect("small")
}

fn start_asking(pool: &PgPool) -> super::Running {
    spawn_updating("schema-ask", Some(&url_of(pool)), "ask", config_text)
}

fn terminal_asking(pool: &PgPool) -> Terminal {
    Terminal::start("mu-world", PROGRAM, &config_text(free_address()), Some(&url_of(pool)))
}

#[sqlx::test(migrations = false)]
async fn an_empty_database_is_installed_without_a_question(pool: PgPool) {
    let mut running = start_asking(&pool);
    type_into(&mut running, "quit\n");

    assert!(wait_for_exit(&mut running).success(), "{}", read_stderr(&mut running));
    assert_eq!(applied_versions(&pool).await.len(), MIGRATIONS.iter().len());
}

#[sqlx::test(migrations = false)]
async fn without_a_terminal_it_does_not_start_and_names_what_is_pending(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut running = start_asking(&pool);

    assert!(!wait_for_exit(&mut running).success());
    let error = read_stderr(&mut running);
    assert!(error.contains("0003 characters sessions"), "{error}");
    assert!(
        error.contains("terminal") && error.contains("schema_updates"),
        "{error}"
    );
    assert_eq!(applied_versions(&pool).await, [1, 2]);
}

#[sqlx::test(migrations = false)]
async fn answering_y_on_a_terminal_applies_the_update_and_keeps_the_data(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut terminal = terminal_asking(&pool);

    let question = format!("Apply {} pending migrations to", pending_count());
    let asked = terminal.wait_for(0, "the question", |output| output.contains(&question).then_some(0));
    let answered = terminal.send("y\r") + asked;
    terminal.expect_prompt(answered, "");
    terminal.send("quit\r");
    terminal.expect_successful_exit();

    assert_eq!(applied_versions(&pool).await.len(), MIGRATIONS.iter().len());
    assert!(account_kept(&pool).await);
}

#[sqlx::test(migrations = false)]
async fn answering_n_on_a_terminal_stops_and_leaves_the_database_as_it_was(pool: PgPool) {
    installation_before_characters(&pool).await;
    let mut terminal = terminal_asking(&pool);

    terminal.wait_for(0, "the question", |output| output.contains("(y/n)").then_some(()));
    terminal.send("n\r");
    terminal.expect_failed_exit();

    assert_eq!(applied_versions(&pool).await, [1, 2]);
    assert!(account_kept(&pool).await);
}

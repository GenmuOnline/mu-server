use sqlx::PgPool;
use sqlx::migrate::Migrator;

use super::{read_stderr, start, type_into, url_of, wait_for_exit};

static MIGRATIONS: Migrator = sqlx::migrate!("../../crates/storage/migrations");

async fn installation_before_characters(pool: &PgPool) {
    MIGRATIONS.run_to(2, pool).await.expect("migrate through 0002");
    sqlx::raw_sql(
        "INSERT INTO accounts (login_name, password_hash, email, selected_vault_position)
         VALUES ('ciupgrade', '$argon2id$ci-fixture', 'upgrade@example.test', 3);
         INSERT INTO worlds (id, name, address, port, player_count, max_players, is_listed)
         VALUES (7, 'Upgrade Fixture', '192.0.2.20', 55907, 5, 72, false);",
    )
    .execute(pool)
    .await
    .expect("insert an account and a world");
}

fn start_and_quit(pool: &PgPool) {
    let mut running = start("upgrade", Some(&url_of(pool)));
    type_into(&mut running, "quit\n");
    assert!(wait_for_exit(&mut running).success(), "{}", read_stderr(&mut running));
}

async fn character_and_session_tables(pool: &PgPool) -> (bool, bool) {
    sqlx::query_as(
        "SELECT to_regclass('public.characters') IS NOT NULL,
                to_regclass('public.account_sessions') IS NOT NULL",
    )
    .fetch_one(pool)
    .await
    .expect("check both tables")
}

async fn assert_preserved_rows(pool: &PgPool) {
    let (account, world): (bool, bool) = sqlx::query_as(
        "SELECT EXISTS (SELECT FROM accounts WHERE id = 1 AND login_name = 'ciupgrade'
                        AND password_hash = '$argon2id$ci-fixture' AND email = 'upgrade@example.test'
                        AND selected_vault_position = 3),
                EXISTS (SELECT FROM worlds WHERE id = 7 AND name = 'Upgrade Fixture'
                        AND address = '192.0.2.20' AND port = 55907 AND player_count = 5
                        AND max_players = 72 AND NOT is_listed)",
    )
    .fetch_one(pool)
    .await
    .expect("read the existing account and world");
    assert!(account, "the upgrade lost or changed the account");
    assert!(world, "the upgrade lost or changed the world");
}

async fn installation_times(pool: &PgPool, count: usize) -> Vec<String> {
    let history: Vec<(i64, Vec<u8>, bool, String)> =
        sqlx::query_as("SELECT version, checksum, success, installed_on::text FROM _sqlx_migrations ORDER BY version")
            .fetch_all(pool)
            .await
            .expect("read migration history");
    assert_eq!(history.len(), count);
    let mut times = Vec::new();
    for ((version, checksum, success, time), expected) in history.into_iter().zip(MIGRATIONS.iter()) {
        assert!(success, "migration {version} failed");
        assert_eq!(version, expected.version);
        assert_eq!(checksum, expected.checksum.as_ref(), "checksum of migration {version}");
        times.push(time);
    }
    times
}

#[sqlx::test(migrations = false)]
async fn startup_upgrades_an_existing_installation_only_once(pool: PgPool) {
    installation_before_characters(&pool).await;
    let original = installation_times(&pool, 2).await;
    assert_eq!(character_and_session_tables(&pool).await, (false, false));

    start_and_quit(&pool);
    assert_eq!(character_and_session_tables(&pool).await, (true, true));
    assert_preserved_rows(&pool).await;
    let upgraded = installation_times(&pool, MIGRATIONS.iter().len()).await;
    assert!(upgraded.starts_with(&original), "the first start reapplied a migration");

    start_and_quit(&pool);
    assert_eq!(character_and_session_tables(&pool).await, (true, true));
    assert_preserved_rows(&pool).await;
    assert_eq!(installation_times(&pool, MIGRATIONS.iter().len()).await, upgraded);
}

#[sqlx::test]
async fn startup_refuses_a_registered_footprint_change_before_announcement(pool: PgPool) {
    MIGRATIONS.run(&pool).await.expect("migrate");
    sqlx::query(
        "INSERT INTO inventory_catalog_layouts (definition, width, height, client_group, client_number)
         VALUES ('kris', 2, 2, 0, 0)",
    )
    .execute(&pool)
    .await
    .expect("record a different footprint from another world");

    let mut running = start("catalog-footprint", Some(&url_of(&pool)));
    assert!(!wait_for_exit(&mut running).success());
    let error = read_stderr(&mut running);
    assert!(
        error.contains(r#"item definition "kris" has a different footprint"#),
        "{error}"
    );
    super::assert_refuses_tcp(running.address);
    assert!(super::world_0(&super::database_of(&pool).await).await.is_none());
}

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::characters::tests::account;
use crate::{Database, WorldId};

async fn grant_on_fixed_clock(pool: &PgPool, start_micros: i32, end_micros: i32) -> (Duration, Duration) {
    sqlx::raw_sql(
        "CREATE SCHEMA vip_test_clock;
         CREATE FUNCTION vip_test_clock.clock_timestamp() RETURNS timestamptz
           LANGUAGE sql STABLE AS $$ SELECT timestamptz '2026-12-25 12:00:00+00' $$;",
    )
    .execute(pool)
    .await
    .expect("fix the clock in the test database");
    let pool = PgPoolOptions::new()
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::query("SET search_path TO vip_test_clock, pg_catalog, public")
                    .execute(connection)
                    .await?;
                Ok(())
            })
        })
        .connect_with((*pool.connect_options()).clone())
        .await
        .expect("use the fixed clock for the real VIP query");
    let database = Database { pool };
    let owner = account(&database, "viptester").await;
    sqlx::query(
        "INSERT INTO account_vip_grants (account_id, package, starts_at, expires_at)
         SELECT $1, 'gold', clock_timestamp() + $2::integer * interval '1 microsecond',
                            clock_timestamp() + $3::integer * interval '1 microsecond'",
    )
    .bind(owner.0)
    .bind(start_micros)
    .bind(end_micros)
    .execute(&database.pool)
    .await
    .expect("create a grant with exact offsets from the sample");

    let windows = database
        .vip_windows(owner, WorldId::new(0))
        .await
        .expect("read the grant");
    let [window] = windows.as_slice() else {
        panic!("expected one grant, got {windows:?}");
    };
    (window.starts_in, window.ends_in)
}

#[sqlx::test]
async fn a_vip_expiry_never_rounds_up_to_the_next_millisecond(pool: PgPool) {
    let (start, end) = grant_on_fixed_clock(&pool, -5_000, 1_600).await;

    assert_eq!((start, end), (Duration::ZERO, Duration::from_millis(1)));
}

#[sqlx::test]
async fn a_vip_window_within_one_millisecond_never_counts_early_or_late(pool: PgPool) {
    let (start, end) = grant_on_fixed_clock(&pool, 400, 600).await;

    assert_eq!((start, end), (Duration::from_millis(1), Duration::ZERO));
}

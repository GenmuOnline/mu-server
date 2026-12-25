use sqlx::PgPool;

use crate::{Database, Population, StorageError};

const MONSTERS: &str = r#"[
    {"key":"spider","number":3,"attribute":2,"level":2,"life":40,"damage":[6,8],"defense":1,"magic_defense":0,
     "accuracy":10,"evasion":1,"move_range":2,"attack_type":0,"attack_range":1,"view_range":5,
     "move_milliseconds":400,"attack_milliseconds":1800,"respawn_seconds":10,"item_rate":120,"money_rate":10,
     "max_item_level":5,"skill":0,"resistances":[1,2,3,4]},
    {"key":"goblin","number":26,"attribute":2,"level":3,"life":60,"damage":[9,11],"defense":2,"magic_defense":0,
     "accuracy":15,"evasion":2,"move_range":2,"attack_type":0,"attack_range":1,"view_range":4,
     "move_milliseconds":400,"attack_milliseconds":1800,"respawn_seconds":10,"item_rate":0,"money_rate":10,
     "max_item_level":5,"skill":0,"resistances":[0,0,0,0]}
]"#;

const ROWS: &str = r#"[
    {"id":"second","monster":"goblin","map":3,"distance":30,"start":[9,8],"end":[1,2],"facing":255,"count":45},
    {"id":"first","monster":"spider","map":0,"distance":5,"start":[1,2],"end":[3,4],"facing":254,"count":1,
     "life":4294967295,"respawn_seconds":7}
]"#;

async fn publish(database: &Database, generation: &str, base: i64, rows: &str) -> Result<Option<i64>, StorageError> {
    database.publish_population(generation, base, MONSTERS, rows).await
}

async fn latest(database: &Database, generation: &str) -> Population {
    database.population(generation, None).await.unwrap().unwrap()
}

async fn same_json(database: &Database, left: &str, right: &str) -> bool {
    sqlx::query_scalar("SELECT $1::text::jsonb = $2::text::jsonb")
        .bind(left)
        .bind(right)
        .fetch_one(&database.pool)
        .await
        .unwrap()
}

#[sqlx::test]
async fn season_one_starts_with_the_original_monsters_and_areas(pool: PgPool) {
    let database = Database { pool };
    let population = database.population("season-1", Some(1)).await.unwrap().unwrap();
    assert_eq!(population.revision, 1);
    let summary: (i32, i32, String, String, String, bool) = sqlx::query_as(
        "SELECT jsonb_array_length($1::text::jsonb), jsonb_array_length($2::text::jsonb),
                $2::text::jsonb #>> '{0,id}', $2::text::jsonb #>> '{25,id}', $2::text::jsonb #>> '{3,end}',
                $2::text::jsonb #> '{0}' ?| ARRAY['life', 'respawn_seconds']",
    )
    .bind(&population.monsters)
    .bind(&population.rows)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    let expected = (18, 26, "spot_001".into(), "spot_026".into(), "[93, 94]".into(), false);
    assert_eq!(summary, expected);
}

#[sqlx::test]
async fn season_one_publishes_the_summonable_species_in_a_second_revision(pool: PgPool) {
    let database = Database { pool };
    let original = database.population("season-1", Some(1)).await.unwrap().unwrap();
    let population = latest(&database, "season-1").await;
    assert_eq!(population.revision, 2);
    assert_eq!(population.rows, original.rows);
    let added: (i32, String) = sqlx::query_as(
        "SELECT jsonb_array_length($1::text::jsonb), string_agg(added ->> 'number', ',' ORDER BY ordinal)
         FROM jsonb_array_elements($1::text::jsonb) WITH ORDINALITY AS species(added, ordinal)
         WHERE ordinal > 18",
    )
    .bind(&population.monsters)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(added, (23, "10,20,21,150,151".into()));
}

#[sqlx::test(migrations = false)]
async fn publishing_the_summonable_species_keeps_what_an_operator_published(pool: PgPool) {
    sqlx::migrate!("./migrations").run_to(11, &pool).await.unwrap();
    let database = Database { pool: pool.clone() };
    // The operator already publishes an assassin of their own under the species number 21.
    let monsters = MONSTERS.replace("\"goblin\",\"number\":26", "\"my_assassin\",\"number\":21");
    let rows = ROWS.replace("\"goblin\"", "\"my_assassin\"");
    assert_eq!(
        database
            .publish_population("season-1", 1, &monsters, &rows)
            .await
            .unwrap(),
        Some(2)
    );
    let published = latest(&database, "season-1").await;

    sqlx::migrate!("./migrations").run(&pool).await.unwrap();

    let population = latest(&database, "season-1").await;
    assert_eq!(population.revision, 3);
    assert!(same_json(&database, &population.rows, &published.rows).await);
    let species: (bool, String) = sqlx::query_as(
        "SELECT $1::text::jsonb @> $2::text::jsonb,
                (SELECT string_agg(one ->> 'key', ',' ORDER BY ordinal)
                 FROM jsonb_array_elements($1::text::jsonb) WITH ORDINALITY AS every(one, ordinal))",
    )
    .bind(&population.monsters)
    .bind(&published.monsters)
    .fetch_one(&database.pool)
    .await
    .unwrap();
    assert_eq!(
        species,
        (true, "spider,my_assassin,dark_knight,elite_yeti,bali,soldier".into())
    );
}

#[sqlx::test]
async fn a_publication_reads_back_with_its_order_and_area_settings(pool: PgPool) {
    let database = Database { pool };
    assert_eq!(publish(&database, "test", 0, ROWS).await.unwrap(), Some(1));
    let population = latest(&database, "test").await;
    assert!(
        same_json(&database, &population.monsters, MONSTERS).await,
        "{}",
        population.monsters
    );
    assert!(
        same_json(&database, &population.rows, ROWS).await,
        "{}",
        population.rows
    );
}

#[sqlx::test]
async fn generations_do_not_share_publications(pool: PgPool) {
    let database = Database { pool };
    assert_eq!(database.population("test", None).await.unwrap(), None);
    let original = latest(&database, "season-1").await;
    assert_eq!(publish(&database, "test", 0, ROWS).await.unwrap(), Some(1));
    assert_eq!(latest(&database, "season-1").await, original);
    assert_eq!(database.population_history("test").await.unwrap(), [1]);
    assert_eq!(database.population("test", Some(2)).await.unwrap(), None);
}

#[sqlx::test]
async fn a_new_revision_keeps_the_previous_one(pool: PgPool) {
    let database = Database { pool };
    let original = latest(&database, "season-1").await;
    assert_eq!(publish(&database, "season-1", 2, ROWS).await.unwrap(), Some(3));
    assert_eq!(database.population_history("season-1").await.unwrap(), [3, 2, 1]);
    assert_eq!(database.population("season-1", Some(2)).await.unwrap(), Some(original));
}

#[sqlx::test]
async fn only_one_of_two_writers_with_the_same_base_publishes(pool: PgPool) {
    let database = Database { pool };
    let (first, second) = tokio::join!(
        publish(&database, "season-1", 2, ROWS),
        publish(&database, "season-1", 2, ROWS)
    );
    let mut outcomes = [first.unwrap(), second.unwrap()];
    outcomes.sort_unstable();
    assert_eq!(outcomes, [None, Some(3)]);
    assert_eq!(database.population_history("season-1").await.unwrap(), [3, 2, 1]);
}

#[sqlx::test]
async fn a_base_that_is_not_the_latest_revision_conflicts(pool: PgPool) {
    let database = Database { pool };
    assert_eq!(publish(&database, "season-1", 1, ROWS).await.unwrap(), None);
    assert_eq!(publish(&database, "season-1", 3, ROWS).await.unwrap(), None);
    assert_eq!(database.population_history("season-1").await.unwrap(), [2, 1]);
}

#[sqlx::test]
async fn a_rejected_area_leaves_no_revision_behind(pool: PgPool) {
    let database = Database { pool };
    let broken = [
        ROWS.replace("\"spider\"", "\"unknown\""),
        ROWS.replace("\"first\"", "\"second\""),
        ROWS.replace("\"first\"", "\"Not valid\""),
        ROWS.replace("\"count\":1,", "\"count\":0,"),
    ];
    for rows in broken {
        let result = publish(&database, "season-1", 2, &rows).await;
        assert!(matches!(result, Err(StorageError::Failed(_))), "{result:?}");
    }
    assert_eq!(database.population_history("season-1").await.unwrap(), [2, 1]);
    assert_eq!(publish(&database, "season-1", 2, ROWS).await.unwrap(), Some(3));
}

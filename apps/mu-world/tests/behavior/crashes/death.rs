use std::time::Duration;

use sqlx::PgPool;

use super::{REGISTRY, cut_world, start};
use crate::characters::Generation;
use crate::support::{WAIT, database_of};
use crate::world::{OPEN_CELL, Player, seed};

const EXPERIENCE: i64 = 18_000;
const EXPERIENCE_AFTER: i64 = 17_912;
const ZEN_AFTER: i64 = 99_000;

#[sqlx::test]
async fn a_cut_after_the_death_checkpoint_returns_the_character_to_town(pool: PgPool) {
    cut_after_death(&pool, "death-checkpoint", 1, Some(EXPERIENCE_AFTER)).await;
}

#[sqlx::test]
async fn a_cut_after_the_charge_before_a_checkpoint_returns_the_character_to_town(pool: PgPool) {
    cut_after_death(&pool, "death-charge", 60, None).await;
}

async fn cut_after_death(pool: &PgPool, name: &str, save_seconds: u16, experience: Option<i64>) {
    prepare_knight_and_monster(pool).await;
    let generation = delayed_respawn(name);
    let settings = format!("{REGISTRY}\n[presence]\nsave_interval_seconds = {save_seconds}");
    let mut running = start(pool, name, &settings, |config| generation.apply(config)).await;
    let mut knight = Player::login(&running, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    wait_for_charge(pool, experience).await;

    cut_world(&mut running);
    drop(knight);
    assert_reentry(pool, name, &generation, &settings).await;
}

fn delayed_respawn(name: &str) -> Generation {
    let generation = Generation::copy(name);
    let profile = "profiles/repack-1.02i.toml";
    let rules = std::fs::read_to_string(generation.path(profile)).unwrap();
    generation.write(
        profile,
        &rules.replace("respawn_milliseconds = 5000", "respawn_milliseconds = 60000"),
    );
    generation
}

async fn assert_reentry(pool: &PgPool, name: &str, generation: &Generation, settings: &str) {
    let replacement_name = format!("{name}-restart");
    let replacement = start(pool, &replacement_name, settings, |config| generation.apply(config)).await;
    let mut returned = Player::login(&replacement, "Player", false).await;
    returned.select("Knight").await;
    let packet = returned.client.receive().await;
    assert_safe_arrival(packet.as_bytes());
    assert_recovered_resources(packet.as_bytes());
    assert_eq!(balances(pool).await.0, ZEN_AFTER);
}

fn assert_safe_arrival(entry: &[u8]) {
    assert_eq!(&entry[..4], &[0xc3, 0x34, 0xf3, 3]);
    assert_eq!(entry[6], 0);
    assert!(
        (130..151).contains(&entry[4]) && (116..137).contains(&entry[5]),
        "{entry:?}"
    );
}

fn assert_recovered_resources(entry: &[u8]) {
    assert_eq!(entry[26..28], entry[28..30], "life is full");
    assert_eq!(entry[30..32], entry[32..34], "mana is full");
    assert_eq!(
        i64::from(u32::from_le_bytes(entry[40..44].try_into().unwrap())),
        ZEN_AFTER
    );
}

async fn prepare_knight_and_monster(pool: &PgPool) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "UPDATE characters SET current_health = 1, level = 10, experience = $1, zen = 100000 WHERE name = 'Knight'",
    )
    .bind(EXPERIENCE)
    .execute(pool)
    .await
    .unwrap();

    let database = database_of(pool).await;
    let population = database.population("season-1", None).await.unwrap().unwrap();
    let rows = r#"[{"id":"death_test","monster":"stone_golem","map":0,"distance":2,"start":[179,116],"end":[179,116],"facing":254,"count":1}]"#;
    assert_eq!(
        database
            .publish_population("season-1", population.revision, &population.monsters, rows)
            .await
            .unwrap(),
        Some(population.revision + 1)
    );
}

async fn wait_for_charge(pool: &PgPool, experience: Option<i64>) {
    tokio::time::timeout(WAIT, async {
        loop {
            let (zen, stored_experience) = balances(pool).await;
            if zen == ZEN_AFTER && experience.is_none_or(|expected| expected == stored_experience) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the death charge and any expected checkpoint");
}

async fn balances(pool: &PgPool) -> (i64, i64) {
    sqlx::query_as("SELECT zen, experience FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap()
}

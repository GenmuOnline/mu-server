use std::process::Command;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{EnterWorld, Life, ObjectDied, Respawn};
use sqlx::{PgPool, Postgres, Transaction};

use super::{REGISTRY, cut_world, start};
use crate::characters::Generation;
use crate::program::Running;
use crate::progress::{STRENGTH, spend};
use crate::support::{WAIT, database_of, session_count};
use crate::world::{OPEN_CELL, Player, seed};

const EXPERIENCE: i64 = 18_000;
const EXPERIENCE_AFTER: i64 = 17_912;
const ZEN_AFTER: i64 = 99_000;

#[sqlx::test]
async fn a_cut_after_the_death_checkpoint_returns_the_character_to_town(pool: PgPool) {
    let presence = "save_interval_seconds = 1";
    let (mut world, knight, generation) = fallen(&pool, "death-checkpoint", presence, 0).await;
    wait_for_charge(&pool, 0, Some(EXPERIENCE_AFTER)).await;

    cut_world(&mut world);
    drop(knight);
    assert_reentry(&pool, &generation, &settings(presence), 0).await;
    assert_saved_alive(&pool).await;
}

#[sqlx::test]
async fn a_cut_after_the_charge_before_a_checkpoint_returns_the_character_to_town(pool: PgPool) {
    prepare_knight_and_monster(&pool, 100_000).await;
    let blocker = defer_death_commit(&pool).await;
    let presence = "save_interval_seconds = 60";
    let (mut world, knight, generation) = enter_and_fall(&pool, "death-charge", presence).await;
    wait_for_death_commit(&pool).await;
    pause_world(&world).await;
    blocker.commit().await.unwrap();
    wait_for_charge(&pool, ZEN_AFTER, None).await;

    cut_world(&mut world);
    drop(knight);
    assert_reentry(&pool, &generation, &settings(presence), ZEN_AFTER).await;
    assert_saved_alive(&pool).await;
    assert_paid_once(&pool).await;
}

#[sqlx::test]
async fn a_cut_after_spending_a_point_keeps_the_respawn_cell_and_the_spent_point(pool: PgPool) {
    prepare_knight_and_monster(&pool, 100_000).await;
    sqlx::query("UPDATE characters SET unspent_stat_points = 2 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    let presence = settings("save_interval_seconds = 3600");
    let mut world = start(&pool, "death-spent-point", &presence, |config| config).await;
    let mut knight = Player::login(&world, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    let key = knight.key;
    expect_own_death(&mut knight, key).await;
    let respawn = read_respawn(&mut knight).await;
    assert_eq!(i64::from(respawn.zen), ZEN_AFTER);
    assert_eq!(spend(&mut knight, STRENGTH).await[4], 0x10);
    wait_for_spent_point(&pool).await;

    cut_world(&mut world);
    drop(knight);
    let replacement = start(&pool, "death-spent-point-restart", &presence, |config| config).await;
    let mut returned = Player::login(&replacement, "Player", false).await;
    let entry = arrival(&mut returned).await;
    assert_eq!((entry.map, entry.x, entry.y), (respawn.map, respawn.x, respawn.y));
    assert_eq!((entry.strength, entry.points_to_assign), (29, 1));
    assert_paid_once(&pool).await;
}

async fn read_respawn(knight: &mut Player) -> Respawn {
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(respawn) = Respawn::read(&knight.client.receive().await).unwrap() {
                return respawn;
            }
        }
    })
    .await
    .expect("the character respawns")
}

async fn wait_for_spent_point(pool: &PgPool) {
    tokio::time::timeout(WAIT, async {
        loop {
            let points: (i32, i32) =
                sqlx::query_as("SELECT strength, unspent_stat_points FROM characters WHERE name = 'Knight'")
                    .fetch_one(pool)
                    .await
                    .unwrap();
            if points == (29, 1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the point was saved before the cut");
}

#[sqlx::test]
async fn a_definite_exit_saves_the_respawn_of_a_fallen_character(pool: PgPool) {
    let presence = "leave_seconds = 1";
    let (world, mut knight, _) = fallen(&pool, "death-logout", presence, 100_000).await;
    knight
        .client
        .send(Packet::encrypted_short(0xf1, &[2, 1]).unwrap())
        .await;
    tokio::time::timeout(WAIT, async {
        loop {
            let packet = knight.client.receive().await;
            if packet.code() == 0xf1 {
                assert_eq!(packet.as_bytes(), [0xc3, 5, 0xf1, 2, 1]);
                break;
            }
        }
    })
    .await
    .expect("return to selection");
    assert_saved_alive(&pool).await;
    assert_arrival(&mut knight, ZEN_AFTER).await;
    assert_paid_once(&pool).await;
    drop(world);
}

#[sqlx::test]
async fn an_expired_disconnect_saves_the_respawn_of_a_fallen_character(pool: PgPool) {
    let presence = "reconnect_seconds = 1";
    let (world, knight, _) = fallen(&pool, "death-expiry", presence, 100_000).await;
    drop(knight);
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the expired reservation saves and releases the character");
    assert_saved_alive(&pool).await;
    let mut returned = Player::login(&world, "Player", false).await;
    assert_arrival(&mut returned, ZEN_AFTER).await;
    assert_paid_once(&pool).await;
}

#[sqlx::test]
async fn a_reconnect_before_grace_expires_keeps_the_live_death(pool: PgPool) {
    let (world, knight, _) = fallen(&pool, "death-reconnect", "", 100_000).await;
    wait_for_charge(&pool, ZEN_AFTER, None).await;
    let dead_key = knight.key;
    drop(knight);

    let mut returned = Player::login(&world, "Player", false).await;
    let entry = arrival(&mut returned).await;
    assert_eq!([entry.x, entry.y], OPEN_CELL);
    assert_eq!(entry.life, 0);
    assert_eq!(u64::from(entry.experience), u64::try_from(EXPERIENCE_AFTER).unwrap());
    expect_own_death(&mut returned, dead_key).await;
    assert_eq!(balances(&pool).await.0, ZEN_AFTER);
    assert_one_receipt(&pool).await;
}

fn settings(presence: &str) -> String {
    format!("{REGISTRY}\n[presence]\n{presence}")
}

async fn fallen(pool: &PgPool, name: &str, presence: &str, zen: i64) -> (Running, Player, Generation) {
    prepare_knight_and_monster(pool, zen).await;
    enter_and_fall(pool, name, presence).await
}

async fn enter_and_fall(pool: &PgPool, name: &str, presence: &str) -> (Running, Player, Generation) {
    let generation = delayed_respawn(name);
    let world = start(pool, name, &settings(presence), |config| generation.apply(config)).await;
    let mut knight = Player::login(&world, "Player", false).await;
    knight.enter("Knight", OPEN_CELL).await;
    let key = knight.key;
    expect_own_death(&mut knight, key).await;
    (world, knight, generation)
}

async fn expect_own_death(knight: &mut Player, key: [u8; 2]) {
    tokio::time::timeout(WAIT, async {
        loop {
            let packet = knight.client.receive().await;
            if let Some(death) = ObjectDied::read(&packet).unwrap() {
                assert_eq!(death.key, u16::from_be_bytes(key));
                let life = Life::read(&knight.client.receive().await).unwrap().unwrap();
                assert_eq!((life.slot, life.amount), (0xff, 0));
                break;
            }
        }
    })
    .await
    .expect("the client is told it has fallen");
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

async fn assert_reentry(pool: &PgPool, generation: &Generation, settings: &str, zen: i64) {
    let replacement = start(pool, "death-restart", settings, |config| generation.apply(config)).await;
    let mut returned = Player::login(&replacement, "Player", false).await;
    assert_arrival(&mut returned, zen).await;
}

async fn arrival(player: &mut Player) -> EnterWorld {
    player.select("Knight").await;
    EnterWorld::read(&player.client.receive().await).unwrap().unwrap()
}

async fn assert_arrival(player: &mut Player, zen: i64) {
    let entry = arrival(player).await;
    assert_eq!(entry.map, 0);
    assert!(
        (130..151).contains(&entry.x) && (116..137).contains(&entry.y),
        "{entry:?}"
    );
    assert!(
        entry.life > 1 && entry.life == entry.max_life,
        "life is full: {entry:?}"
    );
    assert!(
        entry.mana > 1 && entry.mana == entry.max_mana,
        "mana is full: {entry:?}"
    );
    assert_eq!(i64::from(entry.zen), zen);
    assert_eq!(i64::from(entry.experience), EXPERIENCE_AFTER);
}

async fn assert_saved_alive(pool: &PgPool) {
    let (map, x, y, health, mana): (i16, i16, i16, f32, f32) = sqlx::query_as(
        "SELECT map_number, position_x, position_y, current_health, current_mana FROM characters WHERE name = 'Knight'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(map, 0);
    assert!(
        (130..151).contains(&x) && (116..137).contains(&y),
        "stored cell ({x}, {y})"
    );
    assert!(health > 1.0 && mana > 1.0, "stored life {health}, mana {mana}");
}

async fn assert_paid_once(pool: &PgPool) {
    assert_eq!(balances(pool).await, (ZEN_AFTER, EXPERIENCE_AFTER));
    let level: i32 = sqlx::query_scalar("SELECT level FROM characters WHERE name = 'Knight'")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(level, 10);
    assert_one_receipt(pool).await;
}

async fn assert_one_receipt(pool: &PgPool) {
    let receipts: i64 =
        sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'inventory' AND outcome = 'applied'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(receipts, 1);
}

async fn defer_death_commit(pool: &PgPool) -> Transaction<'_, Postgres> {
    sqlx::raw_sql(
        "CREATE FUNCTION hold_death_commit() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN PERFORM pg_advisory_xact_lock(234); RETURN NULL; END $$;
         CREATE CONSTRAINT TRIGGER hold_death_commit AFTER INSERT ON applied_operations
         DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION hold_death_commit()",
    )
    .execute(pool)
    .await
    .unwrap();
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(234)")
        .execute(&mut *blocker)
        .await
        .unwrap();
    blocker
}

async fn wait_for_death_commit(pool: &PgPool) {
    tokio::time::timeout(WAIT, async {
        while !sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT FROM pg_stat_activity WHERE datname = current_database()
             AND query = 'COMMIT' AND wait_event = 'advisory')",
        )
        .fetch_one(pool)
        .await
        .unwrap()
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the death charge is waiting inside COMMIT");
}

async fn pause_world(world: &Running) {
    let pid = world.child.id().to_string();
    let status = Command::new("kill")
        .arg("-STOP")
        .arg(&pid)
        .status()
        .expect("pause the fixture world before the COMMIT reply");
    assert!(status.success());
    tokio::time::timeout(WAIT, async {
        loop {
            let threads = std::fs::read_dir(format!("/proc/{pid}/task")).unwrap();
            if threads.map(Result::unwrap).all(|thread| {
                let status = std::fs::read_to_string(thread.path().join("status")).unwrap();
                status.lines().any(|line| line.starts_with("State:\tT"))
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the fixture world has stopped before PostgreSQL replies");
}

async fn prepare_knight_and_monster(pool: &PgPool, zen: i64) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    sqlx::query(
        "UPDATE characters SET current_health = 1, level = 10, experience = $1, zen = $2 WHERE name = 'Knight'",
    )
    .bind(EXPERIENCE)
    .bind(zen)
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

async fn wait_for_charge(pool: &PgPool, expected_zen: i64, experience: Option<i64>) {
    tokio::time::timeout(WAIT, async {
        loop {
            let (zen, stored_experience) = balances(pool).await;
            if zen == expected_zen && experience.is_none_or(|expected| expected == stored_experience) {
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

use crate::login::{log_text, start};
use crate::program::{Running, assert_left_closed, read_stderr, send_terminate, wait_for_exit};
use crate::support::{WAIT, database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player, seed};
use sqlx::PgPool;
use std::time::Duration;

const REGISTRY: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 2";
const PLAYERS: [(&str, &str); 2] = [("Player", "Knight"), ("Other", "Wizard")];

async fn enter_both(running: &Running) -> Vec<Player> {
    let mut inside = Vec::new();
    for (account, character) in PLAYERS {
        let mut client = Player::login(running, account, false).await;
        client.enter(character, OPEN_CELL).await;
        inside.push(client);
    }
    inside
}

async fn occupied(pool: &PgPool, name: &str) -> (Running, Vec<Player>) {
    for (account, character) in PLAYERS {
        seed(pool, account, character, OPEN_CELL).await;
    }
    let running = start(pool, name, REGISTRY, |c| c).await;
    let players = enter_both(&running).await;
    assert_eq!(session_count(pool).await, 2);
    (running, players)
}

#[sqlx::test]
async fn sigterm_with_players_inside_leaves_no_session_and_the_world_closed(pool: PgPool) {
    let (mut running, _players) = occupied(&pool, "occupied").await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    assert_left_closed(&pool).await;
    assert_eq!(session_count(&pool).await, 0);
}

#[sqlx::test]
async fn after_a_kill_9_the_world_comes_back_and_everyone_can_enter(pool: PgPool) {
    let (mut running, _players) = occupied(&pool, "killed").await;
    running.child.kill().expect("SIGKILL");
    assert!(!wait_for_exit(&mut running).success());
    assert_eq!(session_count(&pool).await, 2);
    let mut replacement = start(&pool, "restart", REGISTRY, |c| c).await;
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("old sessions removed");
    wait_for_listed(&database_of(&pool).await, |w| w.is_accepting_players).await;
    let _back = enter_both(&replacement).await;
    assert_eq!(session_count(&pool).await, 2);
    send_terminate(&replacement);
    assert!(wait_for_exit(&mut replacement).success());
}

#[sqlx::test]
async fn startup_warns_when_the_turn_interval_reaches_the_watchdog_limit(pool: PgPool) {
    let settings =
        "[limits]\nturn_milliseconds = 60000\n[supervision]\nwatchdog_seconds = 60\n[log]\ndirectory = \"logs\"";
    let mut running = start(&pool, "short-watchdog", settings, |c| c).await;
    send_terminate(&running);
    assert!(wait_for_exit(&mut running).success());
    let log = log_text(&running);
    assert!(
        log.lines().any(|line| line.contains("WARN")
            && line.contains("watchdog_seconds")
            && line.contains("turn_milliseconds")),
        "{log}"
    );
}

#[sqlx::test]
async fn a_world_that_stops_turning_ends_as_stalled_with_its_last_message(pool: PgPool) {
    let settings = "[limits]\nturn_milliseconds = 60000\n[supervision]\nwatchdog_seconds = 2\ncrash_drain_seconds = 1";
    let mut running = start(&pool, "stalled", settings, |c| c).await;
    let result = wait_for_exit(&mut running);
    let error = read_stderr(&mut running);
    assert!(!result.success());
    assert!(error.contains("stalled") && error.contains("turn"), "{error}");
    assert_left_closed(&pool).await;
}

async fn shop_player(pool: &PgPool, name: &str, protected: bool) -> (Running, Player) {
    seed(pool, "Player", "Knight", [116, 141]).await;
    sqlx::query("UPDATE characters SET zen = 1000 WHERE name = 'Knight'")
        .execute(pool)
        .await
        .unwrap();
    let running = start_test_shop(pool, name, protected).await;
    let mut player = Player::login(&running, "Player", protected).await;
    player.enter("Knight", [116, 141]).await;
    open_shop(&mut player).await;
    (running, player)
}

async fn start_test_shop(pool: &PgPool, name: &str, protected: bool) -> Running {
    let name = format!("{name}-{}", if protected { "protected" } else { "plain" });
    start(pool, &name, REGISTRY, |config| {
        if protected {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await
}

async fn open_shop(player: &mut Player) {
    assert_eq!(player.client.receive().await.code(), 0x13);
    player
        .client
        .send(protocol::Packet::encrypted_short(0x30, &[0, 1]).unwrap())
        .await;
    assert_eq!(player.client.receive().await.as_bytes(), [0xc1, 6, 0xb2, 0x1a, 2, 0]);
    assert_eq!(player.client.receive().await.code(), 0x30);
    assert_eq!(player.client.receive().await.code(), 0x31);
}

async fn wait_shop_listener(running: &Running) {
    tokio::time::timeout(WAIT, async {
        loop {
            if tokio::net::TcpStream::connect(running.address).await.is_ok() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("replacement listener started");
}

fn kill_shop(running: &mut Running) {
    running.child.kill().expect("kill the fixture world");
    assert!(!wait_for_exit(running).success());
}

async fn restart_shop(pool: &PgPool, running: &mut Running, protected: bool) -> (Running, Player) {
    kill_shop(running);
    let next = start_test_shop(pool, "shop-restart", protected).await;
    tokio::time::timeout(WAIT, async {
        while session_count(pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("old session removed");
    wait_shop_listener(&next).await;
    let player = Player::login(&next, "Player", protected).await;
    (next, player)
}

async fn shop_counts(pool: &PgPool) -> (i64, i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT zen FROM characters WHERE name = 'Knight'), (SELECT count(*) FROM items WHERE definition = 'kris'), (SELECT count(*) FROM item_history_entries WHERE kind = 'created' AND definition = 'kris'), (SELECT count(*) FROM applied_operations WHERE kind = 'inventory')")
        .fetch_one(pool).await.unwrap()
}

async fn assert_shop_unchanged(pool: &PgPool) {
    assert_eq!(shop_counts(pool).await, (1000, 0, 0, 0));
}

async fn wait_for_shop_write(pool: &PgPool) {
    tokio::time::timeout(WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_locks WHERE database = (SELECT oid FROM pg_database WHERE datname = current_database()) AND relation = 'applied_operations'::regclass AND NOT granted)").fetch_one(pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("purchase is waiting before commit");
}

async fn block_shop_purchase<'a>(pool: &'a PgPool, player: &mut Player) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player
        .client
        .send(protocol::Packet::encrypted_short(0x32, &[0]).unwrap())
        .await;
    wait_for_shop_write(pool).await;
    lock
}

async fn before_shop_commit(pool: PgPool, protected: bool) {
    let (mut running, mut player) = shop_player(&pool, "shop-before", protected).await;
    let lock = block_shop_purchase(&pool, &mut player).await;
    kill_shop(&mut running);
    lock.commit().await.unwrap();
    assert_shop_unchanged(&pool).await;
    let next = start_test_shop(&pool, "shop-before-restart", protected).await;
    wait_for_reentry(&pool, &next, protected).await;
    assert_shop_unchanged(&pool).await;
}

async fn wait_for_reentry(pool: &PgPool, next: &Running, protected: bool) {
    tokio::time::timeout(WAIT, async {
        while session_count(pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    wait_shop_listener(next).await;
    let mut returned = Player::login(next, "Player", protected).await;
    returned.enter("Knight", [116, 141]).await;
}

async fn wait_for_shop_commit(pool: &PgPool) -> String {
    tokio::time::timeout(WAIT, async {
        loop {
            let found: Option<String> = sqlx::query_scalar(
                "SELECT id::text FROM items WHERE definition = 'kris' AND location = 'inventory' AND slot = 0",
            )
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(id) = found {
                break id;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("purchase committed")
}

async fn after_shop_commit(pool: PgPool, protected: bool) {
    let (mut running, mut player) = shop_player(&pool, "shop-after", protected).await;
    player
        .client
        .send(protocol::Packet::encrypted_short(0x32, &[0]).unwrap())
        .await;
    let id = wait_for_shop_commit(&pool).await;
    assert_eq!(shop_counts(&pool).await, (760, 1, 1, 1));
    let operation: String = sqlx::query_scalar(
        "SELECT operation_id::text FROM item_history_entries WHERE item_id::text = $1 AND kind = 'created'",
    )
    .bind(&id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let (next, mut returned) = restart_shop(&pool, &mut running, protected).await;
    assert_recovered_shop(&pool, &mut returned, &id, &operation).await;
    drop(next);
}

async fn assert_recovered_shop(pool: &PgPool, returned: &mut Player, id: &str, operation: &str) {
    returned.select("Knight").await;
    returned.client.receive().await;
    let inventory = returned.client.receive().await;
    assert_eq!(
        inventory.as_bytes(),
        [0xc4, 0, 14, 0xf3, 0x10, 1, 12, 0, 0, 20, 0, 0, 0, 0]
    );
    let row: (String, String, i16) =
        sqlx::query_as("SELECT id::text, location, slot FROM items WHERE definition = 'kris'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(row, (id.to_owned(), "inventory".into(), 0));
    assert_receipt(pool, id, operation).await;
}

async fn assert_receipt(pool: &PgPool, id: &str, operation: &str) {
    let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE h.item_id::text = $1 AND h.kind = 'created' AND a.kind = 'inventory' AND a.outcome = 'applied' AND a.created_items = ARRAY[h.item_id] AND a.id::text = $2 AND uuid_extract_version(h.item_id) = 7 AND uuid_extract_version(a.id) = 7)").bind(id).bind(operation).fetch_one(pool).await.unwrap();
    assert!(linked);
    assert_eq!(shop_counts(pool).await, (760, 1, 1, 1));
}

#[sqlx::test]
async fn shop_process_cut_before_commit_preserves_state(pool: PgPool) {
    before_shop_commit(pool, false).await;
}

#[sqlx::test]
async fn shop_process_cut_after_commit_recovers_receipt(pool: PgPool) {
    after_shop_commit(pool, false).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn shop_process_cut_before_commit_preserves_state_with_obfuscation(pool: PgPool) {
    before_shop_commit(pool, true).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn shop_process_cut_after_commit_recovers_receipt_with_obfuscation(pool: PgPool) {
    after_shop_commit(pool, true).await;
}

mod death;
mod vault;

use crate::login::{log_text, start};
use crate::program::{Running, assert_left_closed, read_stderr, send_terminate, wait_for_exit};
use crate::support::{WAIT, database_of, session_count, wait_for_listed, world_0};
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
    let database = database_of(&pool).await;
    let killed_run = world_0(&database).await.expect("the killed world's row").run;
    let mut replacement = start(&pool, "restart", REGISTRY, |c| c).await;
    let listed = world_0(&database).await.expect("the replacement's row");
    assert_ne!(
        listed.run, killed_run,
        "start returned before the replacement took over"
    );
    assert_eq!(listed.port, replacement.address.port());
    assert!(listed.is_accepting_players);
    assert_eq!(session_count(&pool).await, 0);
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
    let running = start(pool, &name, REGISTRY, |config| {
        let config = crate::support::delay_resources(config);
        if protected {
            config.replace("obfuscation = false", "obfuscation = true")
        } else {
            config
        }
    })
    .await;
    wait_for_listed(&database_of(pool).await, |world| {
        world.port == running.address.port() && world.is_accepting_players
    })
    .await;
    running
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

fn cut_world(running: &mut Running) {
    running.child.kill().expect("kill the fixture world");
    assert!(!wait_for_exit(running).success());
}

async fn restart_shop(pool: &PgPool, running: &mut Running, protected: bool) -> (Running, Player) {
    cut_world(running);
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
    cut_world(&mut running);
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
    returned.client.expect_empty_skill_list().await;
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

async fn ground_fixture(pool: &PgPool, protected: bool, name: &str) -> (Running, Player, String) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 2, 20 FROM characters WHERE name = 'Knight' RETURNING id::text").fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO item_options (item_id, definition, rank) VALUES ($1::uuid, 'luck', 1)")
        .bind(&id)
        .execute(pool)
        .await
        .unwrap();
    let running = start_test_shop(pool, name, protected).await;
    let mut player = Player::login(&running, "Player", protected).await;
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    (running, player, id)
}

async fn drop_request(player: &mut Player) {
    player
        .client
        .send(protocol::Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap())
        .await;
}

async fn confirmed_ground_key(player: &mut Player) -> u16 {
    drop_request(player).await;
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let (appearance, result) = if a.code() == 0x20 { (a, b) } else { (b, a) };
    assert_eq!(result.as_bytes(), [0xc1, 5, 0x23, 1, 12]);
    u16::from_be_bytes([appearance.as_bytes()[5] & 0x7f, appearance.as_bytes()[6]])
}

async fn ground_location(pool: &PgPool, id: &str) -> Option<String> {
    sqlx::query_scalar("SELECT location FROM items WHERE id = $1::uuid")
        .bind(id)
        .fetch_optional(pool)
        .await
        .unwrap()
}

async fn ground_history(pool: &PgPool, id: &str) -> (i64, i64, i64) {
    sqlx::query_as("SELECT count(*) FILTER (WHERE kind = 'moved' AND to_ground_run_id IS NOT NULL), count(*) FILTER (WHERE kind = 'moved' AND from_ground_run_id IS NOT NULL), count(*) FILTER (WHERE kind = 'destroyed') FROM item_history_entries WHERE item_id = $1::uuid").bind(id).fetch_one(pool).await.unwrap()
}

async fn ground_receipts(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'ground'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn linked_ground_receipt_ids(pool: &PgPool, id: &str, kind: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT COALESCE(array_agg(a.id::text ORDER BY a.id), ARRAY[]::text[]) FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE h.item_id = $1::uuid AND a.kind = $2 AND a.outcome = 'applied'")
        .bind(id)
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn assert_ground_receipt_ids(pool: &PgPool, id: &str, ground_ids: &[String], cleanups: usize) {
    assert_eq!(linked_ground_receipt_ids(pool, id, "ground").await, ground_ids);
    assert_eq!(
        linked_ground_receipt_ids(pool, id, "ground_cleanup").await.len(),
        cleanups
    );
}

async fn ground_receipt_snapshot(pool: &PgPool, id: &str) -> Vec<String> {
    let ids = linked_ground_receipt_ids(pool, id, "ground").await;
    assert_eq!(ids.len(), 1);
    assert_ground_receipt_ids(pool, id, &ids, 0).await;
    ids
}

async fn assert_ground_state(pool: &PgPool, id: &str, expected: (Option<&str>, (i64, i64, i64), i64)) {
    assert_eq!(ground_location(pool, id).await.as_deref(), expected.0);
    assert_eq!(ground_history(pool, id).await, expected.1);
    assert_eq!(ground_receipts(pool).await, expected.2);
    assert_ground_cardinality(pool, id, expected.0.is_some()).await;
    assert_ground_receipt_links(pool, id, expected.2, expected.1.2).await;
}

async fn assert_ground_cardinality(pool: &PgPool, id: &str, present: bool) {
    let ids: Vec<String> = sqlx::query_scalar("SELECT id::text FROM items ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap();
    let expected = if present { vec![id.to_owned()] } else { Vec::new() };
    assert_eq!(ids, expected);
}

async fn assert_ground_receipt_links(pool: &PgPool, id: &str, transfers: i64, cleanups: i64) {
    let counts: (i64, i64, i64, i64) = sqlx::query_as("SELECT (SELECT count(*) FROM applied_operations WHERE kind = 'ground' AND outcome = 'applied'), (SELECT count(*) FROM applied_operations WHERE kind = 'ground_cleanup' AND outcome = 'applied'), (SELECT count(DISTINCT a.id) FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE h.item_id = $1::uuid AND h.kind = 'moved' AND a.kind = 'ground' AND a.outcome = 'applied'), (SELECT count(DISTINCT a.id) FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE h.item_id = $1::uuid AND h.kind = 'destroyed' AND a.kind = 'ground_cleanup' AND a.outcome = 'applied')").bind(id).fetch_one(pool).await.unwrap();
    assert_eq!(counts, (transfers, cleanups, transfers, cleanups));
    let history: i64 = sqlx::query_scalar("SELECT count(*) FROM item_history_entries")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(history, transfers + cleanups);
}

async fn ground_run(pool: &PgPool, id: &str) -> String {
    sqlx::query_scalar("SELECT ground_run_id::text FROM items WHERE id = $1::uuid")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn assert_ground_run(pool: &PgPool, id: &str, run: &str) {
    assert_eq!(ground_run(pool, id).await, run);
}

async fn ground_restart(pool: &PgPool, running: &mut Running, protected: bool, name: &str) -> (Running, Player) {
    cut_world(running);
    restart_after_ground_kill(pool, protected, name).await
}

async fn ground_reentry(player: &mut Player) {
    player.select("Knight").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
}

async fn block_ground_transfer<'a>(
    pool: &'a PgPool,
    player: &mut Player,
    packet: protocol::Packet,
) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player.client.send(packet).await;
    wait_for_shop_write(pool).await;
    lock
}

async fn kill_and_release(world: &mut Running, lock: sqlx::Transaction<'_, sqlx::Postgres>) {
    cut_world(world);
    lock.commit().await.unwrap();
}

async fn ground_before_drop(pool: PgPool, protected: bool) {
    let (mut world, mut player, id) = ground_fixture(&pool, protected, "ground-before-drop").await;
    let packet = protocol::Packet::encrypted_short(0x23, &[OPEN_CELL[0], OPEN_CELL[1], 12]).unwrap();
    let lock = block_ground_transfer(&pool, &mut player, packet).await;
    kill_and_release(&mut world, lock).await;
    assert_ground_state(&pool, &id, (Some("inventory"), (0, 0, 0), 0)).await;
    let (_next, mut returned) = restart_after_ground_kill(&pool, protected, "ground-before-drop-restart").await;
    ground_reentry(&mut returned).await;
    assert_ground_state(&pool, &id, (Some("inventory"), (0, 0, 0), 0)).await;
}

async fn restart_after_ground_kill(pool: &PgPool, protected: bool, name: &str) -> (Running, Player) {
    let next = start_test_shop(pool, name, protected).await;
    tokio::time::timeout(WAIT, async {
        while session_count(pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    wait_shop_listener(&next).await;
    let player = Player::login(&next, "Player", protected).await;
    (next, player)
}

async fn wait_ground_location(pool: &PgPool, id: &str, expected: &str) {
    tokio::time::timeout(WAIT, async {
        loop {
            if ground_location(pool, id).await.as_deref() == Some(expected) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("ground transfer committed");
}

async fn ground_after_drop(pool: PgPool, protected: bool) {
    let (mut world, mut player, id) = ground_fixture(&pool, protected, "ground-after-drop").await;
    drop_request(&mut player).await;
    wait_ground_location(&pool, &id, "ground").await;
    assert_ground_state(&pool, &id, (Some("ground"), (1, 0, 0), 1)).await;
    let ground_ids = ground_receipt_snapshot(&pool, &id).await;
    let (_next, mut returned) = ground_restart(&pool, &mut world, protected, "ground-after-drop-restart").await;
    ground_reentry(&mut returned).await;
    assert_ground_state(&pool, &id, (None, (1, 0, 1), 1)).await;
    assert_ground_receipt_ids(&pool, &id, &ground_ids, 1).await;
}

async fn block_ground_pickup<'a>(
    pool: &'a PgPool,
    player: &mut Player,
    key: u16,
) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let packet = protocol::Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap();
    block_ground_transfer(pool, player, packet).await
}

async fn ground_before_pickup(pool: PgPool, protected: bool) {
    let (mut world, mut player, id) = ground_fixture(&pool, protected, "ground-before-pickup").await;
    let key = confirmed_ground_key(&mut player).await;
    let run = ground_run(&pool, &id).await;
    let ground_ids = ground_receipt_snapshot(&pool, &id).await;
    let lock = block_ground_pickup(&pool, &mut player, key).await;
    kill_and_release(&mut world, lock).await;
    assert_abandoned_pickup(&pool, &id, &run, &ground_ids, protected).await;
}

async fn assert_abandoned_pickup(pool: &PgPool, id: &str, run: &str, ground_ids: &[String], protected: bool) {
    assert_ground_state(pool, id, (Some("ground"), (1, 0, 0), 1)).await;
    assert_ground_run(pool, id, run).await;
    assert_ground_receipt_ids(pool, id, ground_ids, 0).await;
    let (_next, mut returned) = restart_after_ground_kill(pool, protected, "ground-before-pickup-restart").await;
    ground_reentry(&mut returned).await;
    assert_ground_state(pool, id, (None, (1, 0, 1), 1)).await;
    assert_ground_receipt_ids(pool, id, ground_ids, 1).await;
}

async fn ground_after_pickup(pool: PgPool, protected: bool) {
    let (mut world, mut player, id) = ground_fixture(&pool, protected, "ground-after-pickup").await;
    let key = confirmed_ground_key(&mut player).await;
    player
        .client
        .send(protocol::Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    wait_ground_location(&pool, &id, "inventory").await;
    assert_ground_state(&pool, &id, (Some("inventory"), (1, 1, 0), 2)).await;
    let ground_ids = linked_ground_receipt_ids(&pool, &id, "ground").await;
    verify_pickup_after_restart(&pool, &mut world, protected, &id, &ground_ids).await;
}

async fn second_ground_world(pool: &PgPool) -> (Running, Player, String) {
    seed(pool, "Other", "Wizard", OPEN_CELL).await;
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Wizard' RETURNING id::text")
        .fetch_one(pool).await.unwrap();
    let url = crate::support::url_of(pool);
    let mut world = crate::program::spawn("two-world-ground-second", Some(&url), |address| {
        format!(
            "{}\n{REGISTRY}",
            crate::support::delay_resources(crate::support::config_text(address))
                .replacen("id = 0", "id = 1", 1)
                .replacen("name = \"Main\"", "name = \"Second\"", 1)
        )
    });
    let database = database_of(pool).await;
    tokio::time::timeout(WAIT, async {
        loop {
            if let Some(status) = world.child.try_wait().unwrap() {
                panic!("second world exited {status}: {}", read_stderr(&mut world));
            }
            let listed = database.list_worlds().await.unwrap();
            if listed.worlds.iter().any(|row| {
                row.id.number() == 1
                    && row.port == world.address.port()
                    && row.is_accepting_players
                    && row.seconds_since_seen.is_some()
            }) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("second world is accepting players");
    let mut player = Player::login(&world, "Other", false).await;
    player.select("Wizard").await;
    player.client.receive().await;
    player.client.receive().await;
    player.client.expect_empty_skill_list().await;
    (world, player, id)
}

async fn assert_cleaned_first_run(pool: &PgPool, id: &str, run: &str) {
    assert_eq!(ground_location(pool, id).await, None);
    assert_eq!(ground_history(pool, id).await, (1, 0, 1));
    let linked: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE h.item_id = $1::uuid AND h.kind = 'destroyed' AND h.from_ground_world_id = 0 AND h.from_ground_run_id = $2::uuid AND a.kind = 'ground_cleanup' AND a.outcome = 'applied')")
        .bind(id).bind(run).fetch_one(pool).await.unwrap();
    assert!(linked);
}

async fn pick_up_second_world_item(pool: &PgPool, player: &mut Player, key: u16, id: &str) {
    player
        .client
        .send(protocol::Packet::encrypted_short(0x22, &key.to_be_bytes()).unwrap())
        .await;
    let a = player.client.receive().await;
    let b = player.client.receive().await;
    let result = if a.code() == 0x22 { a } else { b };
    assert_eq!(&result.as_bytes()[..4], &[0xc3, 11, 0x22, 12]);
    let owner: (String, String) = sqlx::query_as("SELECT i.id::text, c.name FROM items i JOIN characters c ON c.id = i.character_id WHERE i.id = $1::uuid AND i.location = 'inventory'")
        .bind(id).fetch_one(pool).await.unwrap();
    assert_eq!(owner, (id.into(), "Wizard".into()));
    assert_eq!(ground_history(pool, id).await, (1, 1, 0));
}

#[sqlx::test]
async fn restarting_one_world_preserves_another_worlds_ground_item(pool: PgPool) {
    let (mut first, mut player, first_id) = ground_fixture(&pool, false, "two-world-ground-first").await;
    let (_second, mut other, second_id) = second_ground_world(&pool).await;
    confirmed_ground_key(&mut player).await;
    let second_key = confirmed_ground_key(&mut other).await;
    let first_run = ground_run(&pool, &first_id).await;
    let second_run = ground_run(&pool, &second_id).await;
    assert_ne!(first_run, second_run);
    let first_receipt = ground_receipt_snapshot(&pool, &first_id).await;
    let second_receipt = ground_receipt_snapshot(&pool, &second_id).await;
    let (_next, mut returned) = ground_restart(&pool, &mut first, false, "two-world-ground-restart").await;
    ground_reentry(&mut returned).await;
    assert_cleaned_first_run(&pool, &first_id, &first_run).await;
    assert_ground_receipt_ids(&pool, &first_id, &first_receipt, 1).await;
    let second: (String, i16, String) =
        sqlx::query_as("SELECT location, ground_world_id, ground_run_id::text FROM items WHERE id = $1::uuid")
            .bind(&second_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(second, ("ground".into(), 1, second_run));
    assert_ground_receipt_ids(&pool, &second_id, &second_receipt, 0).await;
    pick_up_second_world_item(&pool, &mut other, second_key, &second_id).await;
}

async fn verify_pickup_after_restart(
    pool: &PgPool,
    world: &mut Running,
    protected: bool,
    id: &str,
    ground_ids: &[String],
) {
    let (_next, mut returned) = ground_restart(pool, world, protected, "ground-after-pickup-restart").await;
    ground_reentry(&mut returned).await;
    assert_picked_item(pool, id).await;
    assert_ground_state(pool, id, (Some("inventory"), (1, 1, 0), 2)).await;
    assert_ground_receipt_ids(pool, id, ground_ids, 0).await;
}

async fn assert_picked_item(pool: &PgPool, id: &str) {
    let row: (String, i16, i16, i32, String, i16) = sqlx::query_as("SELECT i.id::text, i.slot, i.level, i.durability, o.definition, o.rank FROM items i JOIN item_options o ON o.item_id = i.id WHERE i.location = 'inventory'").fetch_one(pool).await.unwrap();
    assert_eq!(row, (id.to_owned(), 0, 2, 20, "luck".into(), 1));
}

#[sqlx::test]
async fn ground_cut_before_drop(pool: PgPool) {
    ground_before_drop(pool, false).await;
}
#[sqlx::test]
async fn ground_cut_after_drop(pool: PgPool) {
    ground_after_drop(pool, false).await;
}
#[sqlx::test]
async fn ground_cut_before_pickup(pool: PgPool) {
    ground_before_pickup(pool, false).await;
}
#[sqlx::test]
async fn ground_cut_after_pickup(pool: PgPool) {
    ground_after_pickup(pool, false).await;
}
#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn ground_cut_before_drop_protected(pool: PgPool) {
    ground_before_drop(pool, true).await;
}
#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn ground_cut_after_drop_protected(pool: PgPool) {
    ground_after_drop(pool, true).await;
}
#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn ground_cut_before_pickup_protected(pool: PgPool) {
    ground_before_pickup(pool, true).await;
}
#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn ground_cut_after_pickup_protected(pool: PgPool) {
    ground_after_pickup(pool, true).await;
}

async fn wait_for_shop_receipt_insert(pool: &PgPool) -> (i32, Vec<String>) {
    tokio::time::timeout(WAIT, async {
        loop {
            let waiting: Option<(i32, Vec<String>)> = sqlx::query_as(
                "SELECT activity.pid, COALESCE(array_agg(DISTINCT relation.relname::text ORDER BY relation.relname::text) FILTER (WHERE granted.mode = 'RowExclusiveLock' AND granted.granted AND relation.relname IN ('items', 'characters', 'item_history_entries')), ARRAY[]::text[])\n                 FROM pg_stat_activity activity\n                 JOIN pg_locks waiting ON waiting.pid = activity.pid AND waiting.database = (SELECT oid FROM pg_database WHERE datname = current_database()) AND waiting.relation = 'applied_operations'::regclass AND waiting.mode = 'RowExclusiveLock' AND NOT waiting.granted\n                 LEFT JOIN pg_locks granted ON granted.pid = activity.pid AND granted.database = (SELECT oid FROM pg_database WHERE datname = current_database())\n                 LEFT JOIN pg_class relation ON relation.oid = granted.relation\n                 WHERE activity.datname = current_database() AND activity.wait_event_type = 'Lock' AND activity.query LIKE 'INSERT INTO applied_operations%'\n                 GROUP BY activity.pid",
            )
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(waiting) = waiting {
                break waiting;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("purchase is waiting to record its receipt")
}

async fn block_after_shop_writes<'a>(pool: &'a PgPool, player: &mut Player) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    player
        .client
        .send(protocol::Packet::encrypted_short(0x32, &[0]).unwrap())
        .await;
    let (writer_pid, locks) = wait_for_shop_receipt_insert(pool).await;
    assert_eq!(
        locks,
        ["characters", "item_history_entries", "items"],
        "receipt INSERT backend {writer_pid} must already hold the applied write locks"
    );
    lock
}

async fn shop_cut_after_writes_before_commit(pool: PgPool, protected: bool) {
    let (mut running, mut player) = shop_player(&pool, "shop-after-writes", protected).await;
    let lock = block_after_shop_writes(&pool, &mut player).await;
    cut_world(&mut running);
    lock.commit().await.unwrap();
    assert_shop_unchanged(&pool).await;
    let next = start_test_shop(&pool, "shop-after-writes-restart", protected).await;
    wait_for_reentry(&pool, &next, protected).await;
    assert_shop_unchanged(&pool).await;
}

#[sqlx::test]
async fn shop_process_cut_after_writes_before_commit_rolls_back(pool: PgPool) {
    shop_cut_after_writes_before_commit(pool, false).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn shop_process_cut_after_writes_before_commit_rolls_back_with_obfuscation(pool: PgPool) {
    shop_cut_after_writes_before_commit(pool, true).await;
}

struct TradeFixture {
    world: Running,
    first: Player,
    second: Player,
    ids: (String, String),
}

async fn trade_item(pool: &PgPool, owner: &str, definition: &str, durability: i32) -> String {
    let id: String = sqlx::query_scalar("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, $2, 0, $3 FROM characters WHERE name = $1 RETURNING id::text")
        .bind(owner).bind(definition).bind(durability).fetch_one(pool).await.unwrap();
    sqlx::query("INSERT INTO item_options (item_id, definition, rank) VALUES ($1::uuid, 'luck', 1)")
        .bind(&id)
        .execute(pool)
        .await
        .unwrap();
    id
}

async fn trade_seed(pool: &PgPool) -> (String, String) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    seed(pool, "Second", "Watcher", [178, 117]).await;
    sqlx::query("UPDATE characters SET zen = 100 WHERE name IN ('Knight', 'Watcher')")
        .execute(pool)
        .await
        .unwrap();
    let first_id = trade_item(pool, "Knight", "kris", 20).await;
    let second_id = trade_item(pool, "Watcher", "small_axe", 18).await;
    (first_id, second_id)
}

async fn trade_fixture(pool: &PgPool, label: &str) -> TradeFixture {
    let (first_id, second_id) = trade_seed(pool).await;
    let world = start(pool, label, REGISTRY, |config| config).await;
    let mut first = Player::login(&world, "Player", false).await;
    let mut second = Player::login(&world, "Second", false).await;
    trade_select(&mut first, "Knight").await;
    trade_select(&mut second, "Watcher").await;
    trade_visibility(&mut first, &mut second).await;
    TradeFixture {
        world,
        first,
        second,
        ids: (first_id, second_id),
    }
}

async fn trade_select(player: &mut Player, name: &str) {
    player.select(name).await;
    assert_eq!(player.client.receive().await.code(), 0xf3);
    assert_eq!(player.client.receive().await.code(), 0xf3);
    player.client.expect_empty_skill_list().await;
}

async fn trade_visibility(first: &mut Player, second: &mut Player) {
    assert_eq!(first.client.receive().await.code(), 0x12);
    assert_eq!(second.client.receive().await.code(), 0x12);
}

async fn trade_open(fixture: &mut TradeFixture) {
    use protocol::Packet;
    fixture
        .first
        .client
        .send(Packet::encrypted_short(0x36, &fixture.second.key).unwrap())
        .await;
    assert_eq!(fixture.second.client.receive().await.code(), 0x36);
    fixture.second.client.send(Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(fixture.first.client.receive().await.as_bytes()[2..4], [0x37, 1]);
    assert_eq!(fixture.second.client.receive().await.as_bytes()[2..4], [0x37, 1]);
}

async fn trade_offer(first: &mut Player, second: &mut Player, item: [u8; 7]) {
    let mut body = vec![0, 12];
    body.extend(item);
    body.extend([1, 0]);
    first
        .client
        .send(protocol::Packet::encrypted_short(0x24, &body).unwrap())
        .await;
    assert_ne!(first.client.receive().await.as_bytes()[3], 255);
    assert_eq!(second.client.receive().await.code(), 0x39);
}

async fn trade_zen(first: &mut Player, second: &mut Player, value: u8) {
    first
        .client
        .send(protocol::Packet::short(0x3a, &[0, value, 0, 0, 0]).unwrap())
        .await;
    assert_eq!(first.client.receive().await.code(), 0x22);
    assert_eq!(first.client.receive().await.code(), 0x3a);
    assert_eq!(second.client.receive().await.code(), 0x3b);
}

async fn trade_prepare(fixture: &mut TradeFixture) {
    trade_open(fixture).await;
    trade_offer(&mut fixture.first, &mut fixture.second, [0, 4, 20, 0, 0, 0, 0]).await;
    trade_offer(&mut fixture.second, &mut fixture.first, [0, 4, 18, 0, 0, 0x10, 0]).await;
    trade_zen(&mut fixture.first, &mut fixture.second, 10).await;
    trade_zen(&mut fixture.second, &mut fixture.first, 20).await;
    fixture
        .first
        .client
        .send(protocol::Packet::encrypted_short(0x3c, &[1]).unwrap())
        .await;
    assert_eq!(fixture.second.client.receive().await.code(), 0x3c);
}

async fn trade_confirm(fixture: &mut TradeFixture) {
    fixture
        .second
        .client
        .send(protocol::Packet::encrypted_short(0x3c, &[1]).unwrap())
        .await;
}

async fn trade_state(pool: &PgPool) -> (Vec<(String, String, i16, String, String, i16)>, Vec<(String, i64)>) {
    let items = sqlx::query_as("SELECT i.id::text, c.name, i.slot, i.definition, o.definition, o.rank FROM items i JOIN characters c ON c.id = i.character_id JOIN item_options o ON o.item_id = i.id WHERE i.location = 'inventory' ORDER BY c.name").fetch_all(pool).await.unwrap();
    let balances = sqlx::query_as("SELECT name, zen FROM characters ORDER BY name")
        .fetch_all(pool)
        .await
        .unwrap();
    (items, balances)
}

async fn expected_trade_state(pool: &PgPool, ids: &(String, String), committed: bool) {
    let (items, balances) = trade_state(pool).await;
    let (knight, watcher, first_zen, second_zen) = if committed {
        (&ids.1, &ids.0, 110, 90)
    } else {
        (&ids.0, &ids.1, 100, 100)
    };
    assert_eq!(
        items,
        vec![
            (
                knight.clone(),
                "Knight".into(),
                0,
                if committed { "small_axe" } else { "kris" }.into(),
                "luck".into(),
                1
            ),
            (
                watcher.clone(),
                "Watcher".into(),
                0,
                if committed { "kris" } else { "small_axe" }.into(),
                "luck".into(),
                1
            )
        ]
    );
    assert_eq!(balances, [("Knight".into(), first_zen), ("Watcher".into(), second_zen)]);
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM items")
        .fetch_one(pool)
        .await
        .unwrap();
    let options: i64 = sqlx::query_scalar("SELECT count(*) FROM item_options")
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!((count, options), (2, 2));
}

async fn trade_restart(pool: &PgPool, world: &mut Running, label: &str) -> Running {
    world.child.kill().expect("kill the fixture world");
    assert!(!wait_for_exit(world).success());
    let next = start(pool, label, REGISTRY, |config| config).await;
    tokio::time::timeout(WAIT, async {
        while session_count(pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        while tokio::net::TcpStream::connect(next.address).await.is_err() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("replacement world ready");
    next
}

async fn trade_reenter(world: &Running, committed: bool) {
    for (account, name) in [("Player", "Knight"), ("Second", "Watcher")] {
        let mut player = Player::login(world, account, false).await;
        player.select(name).await;
        assert_eq!(player.client.receive().await.code(), 0xf3);
        let inventory = player.client.receive_inventory().await;
        assert_eq!(&inventory.as_bytes()[..7], &[0xc4, 0, 14, 0xf3, 0x10, 1, 12]);
        let kris = (name == "Knight") != committed;
        let expected = if kris {
            [0, 4, 20, 0, 0, 0, 0]
        } else {
            [0, 4, 18, 0, 0, 0x10, 0]
        };
        assert_eq!(&inventory.as_bytes()[7..], &expected);
    }
}

async fn trade_history(pool: &PgPool) -> (i64, i64, i64) {
    sqlx::query_as("SELECT (SELECT count(*) FROM item_history_entries WHERE kind = 'moved'), (SELECT count(*) FROM applied_operations WHERE kind = 'inventory'), (SELECT count(*) FROM applied_operations WHERE kind = 'inventory' AND outcome = 'applied')").fetch_one(pool).await.unwrap()
}

#[sqlx::test]
async fn trade_cut_before_commit_restores_both_participants(pool: PgPool) {
    let mut fixture = trade_fixture(&pool, "trade-cut-before").await;
    trade_prepare(&mut fixture).await;
    let mut lock = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN SHARE MODE")
        .execute(&mut *lock)
        .await
        .unwrap();
    trade_confirm(&mut fixture).await;
    tokio::time::timeout(WAIT, async {
        loop {
            let waiting: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_stat_activity a WHERE a.datname = current_database() AND a.wait_event_type = 'Lock' AND a.query LIKE 'INSERT INTO applied_operations%' AND (SELECT count(DISTINCT l.relation) FROM pg_locks l WHERE l.pid = a.pid AND l.granted AND l.mode = 'RowExclusiveLock' AND l.relation IN ('items'::regclass, 'characters'::regclass, 'item_history_entries'::regclass)) = 3)").fetch_one(&pool).await.unwrap();
            if waiting { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("trade is waiting to record its receipt after writes");
    fixture.world.child.kill().expect("kill the fixture world");
    assert!(!wait_for_exit(&mut fixture.world).success());
    lock.commit().await.unwrap();
    expected_trade_state(&pool, &fixture.ids, false).await;
    assert_eq!(trade_history(&pool).await, (0, 0, 0));
    let next = start(&pool, "trade-cut-before-restart", REGISTRY, |config| config).await;
    tokio::time::timeout(WAIT, async {
        while session_count(&pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        while tokio::net::TcpStream::connect(next.address).await.is_err() {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap();
    trade_reenter(&next, false).await;
    expected_trade_state(&pool, &fixture.ids, false).await;
    assert_eq!(trade_history(&pool).await, (0, 0, 0));
}

#[sqlx::test]
async fn trade_cut_after_commit_recovers_both_participants(pool: PgPool) {
    let mut fixture = trade_fixture(&pool, "trade-cut-after").await;
    trade_prepare(&mut fixture).await;
    trade_confirm(&mut fixture).await;
    tokio::time::timeout(WAIT, async {
        while trade_history(&pool).await != (2, 1, 1) {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("trade and receipt committed");
    expected_trade_state(&pool, &fixture.ids, true).await;
    let receipt: String =
        sqlx::query_scalar("SELECT id::text FROM applied_operations WHERE kind = 'inventory' AND outcome = 'applied' AND cardinality(character_ids) = 2 AND uuid_extract_version(id) = 7")
            .fetch_one(&pool)
            .await
            .unwrap();
    let next = trade_restart(&pool, &mut fixture.world, "trade-cut-after-restart").await;
    trade_reenter(&next, true).await;
    expected_trade_state(&pool, &fixture.ids, true).await;
    assert_eq!(trade_history(&pool).await, (2, 1, 1));
    let linked: (i64, i64) = sqlx::query_as("SELECT count(*), count(DISTINCT h.item_id) FROM item_history_entries h JOIN applied_operations a ON a.id = h.operation_id WHERE a.id::text = $1 AND a.outcome = 'applied' AND h.kind = 'moved' AND ((h.item_id::text = $2 AND h.from_character_id = (SELECT id FROM characters WHERE name = 'Knight') AND h.to_character_id = (SELECT id FROM characters WHERE name = 'Watcher')) OR (h.item_id::text = $3 AND h.from_character_id = (SELECT id FROM characters WHERE name = 'Watcher') AND h.to_character_id = (SELECT id FROM characters WHERE name = 'Knight'))) AND h.from_location = 'inventory' AND h.from_slot = 0 AND h.to_location = 'inventory' AND h.to_slot = 0").bind(&receipt).bind(&fixture.ids.0).bind(&fixture.ids.1).fetch_one(&pool).await.unwrap();
    assert_eq!(linked, (2, 2));
}

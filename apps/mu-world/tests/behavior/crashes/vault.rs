use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::VaultZenResult;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::characters::Generation;
use crate::login::start;
use crate::program::{Running, type_into, wait_for_exit};
use crate::reload::answers_of;
use crate::support::{WAIT, database_of, session_count, wait_for_listed, world_0};
use crate::world::{Player, seed};

const VAULT_CELL: [u8; 2] = [147, 145];
const AXE: [u8; 7] = [0, 0, 18, 0, 0, 0x10, 0];
const VAULT_SETTINGS: &str = "[registry]\nrenew_seconds = 1\ntakeover_seconds = 2\n[vaults]\nextra_count = 1";

#[derive(Clone, Copy, Debug)]
enum Operation {
    ItemDeposit,
    ItemWithdrawal,
    ZenDeposit,
    ZenWithdrawal,
}

impl Operation {
    fn is_item(self) -> bool {
        matches!(self, Self::ItemDeposit | Self::ItemWithdrawal)
    }
}

fn fee_rule(fee: u32) -> String {
    format!("MUna.on_vault_withdrawal_fee(function() return {fee} end)")
}

#[sqlx::test]
async fn a_reloaded_fee_rule_charges_from_the_next_withdrawal(pool: PgPool) {
    let seed = seed_fixture(&pool, Operation::ZenWithdrawal).await;
    let generation = Generation::copy("reload-fee");
    for (file, text) in [
        (
            "content/npcs.toml",
            include_str!("../../../../../generations/season-1/content/npcs.toml"),
        ),
        (
            "content/shops.toml",
            include_str!("../../../../../generations/season-1/content/shops.toml"),
        ),
    ] {
        generation.write(file, text);
    }
    generation.add_module("vault_fee", &fee_rule(10));
    let rule = generation.path().join("scripts/vault_fee.luau");
    let settings = format!(
        "{VAULT_SETTINGS}\n[vaults.fee_module]\npath='{}'\nmemory_bytes=1048576\n\
         execution_milliseconds=1000\nconcurrent_evaluations=1",
        rule.display()
    );
    let mut running = start(&pool, "reload-fee", &settings, |config| generation.apply(config)).await;
    let answers = answers_of(&mut running);
    let (mut player, _) = enter_vault_player(&running, false).await;
    open_selected_vault(&mut player).await;
    submit_vault_operation(&mut player, Operation::ZenWithdrawal, AXE).await;
    wait_for_balances(&pool, &seed, (1_040, 150)).await;

    std::fs::write(&rule, fee_rule(0)).expect("edit the fee rule");
    type_into(&mut running, "reload\n");
    let answer = answers.recv_timeout(WAIT).expect("an answer");
    assert!(answer.starts_with("MUna rules applied "), "{answer}");
    submit_vault_operation(&mut player, Operation::ZenWithdrawal, AXE).await;

    wait_for_balances(&pool, &seed, (1_090, 100)).await;
    stop_world(running).await;
}

async fn wait_for_balances(pool: &PgPool, seed: &FixtureSeed, expected: (i64, i64)) {
    tokio::time::timeout(WAIT, async {
        loop {
            let stored: (i64, i64) = sqlx::query_as(
                "SELECT c.zen::bigint, v.zen::bigint FROM characters c, vaults v WHERE c.id=$1 AND v.id=$2",
            )
            .bind(seed.character_id)
            .bind(seed.extra_vault)
            .fetch_one(pool)
            .await
            .expect("the balances");
            if stored == expected {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the withdrawal and its fee");
}

async fn process_cut_before_commit(pool: PgPool, protected: bool, operation: Operation) {
    let seed = seed_fixture(&pool, operation).await;
    let (mut running, mut player, inventory_item) =
        start_vault_player(&pool, &format!("before-{operation:?}"), protected).await;
    let cursor = selected_cursor(&mut player, operation, inventory_item).await;
    let blocker = block_vault_operation(&pool, &mut player, operation, cursor).await;

    kill_world(&mut running);
    drop(player);
    blocker.commit().await.unwrap();
    assert_uncommitted(&pool, &seed).await;

    let (replacement, _returned) =
        restart_vault_world(&pool, &format!("before-restart-{operation:?}"), protected).await;
    assert_uncommitted(&pool, &seed).await;
    stop_world(replacement).await;
}

async fn assert_uncommitted(pool: &PgPool, seed: &FixtureSeed) {
    assert_eq!(vault_item_row(pool, &seed.changed_item).await, seed.before_item);
    assert_eq!(item_set(pool).await, seed.before_items);
    assert_eq!(item_options_set(pool).await, seed.before_options);
    assert_uncommitted_metadata(pool, seed).await;
}

async fn assert_uncommitted_metadata(pool: &PgPool, seed: &FixtureSeed) {
    assert_balances(pool, seed.character_id, seed.extra_vault, 1_000, 200).await;
    assert_main_isolated(pool, seed).await;
    assert_eq!(receipt_rows(pool).await, 0);
    assert_eq!(item_history_rows(pool, &seed.changed_item).await, 0);
    assert_eq!(selected_position(pool).await, 1);
}

async fn process_cut_after_commit(pool: PgPool, protected: bool, operation: Operation) {
    let seed = seed_fixture(&pool, operation).await;
    let (mut running, mut player, inventory_item) =
        start_vault_player(&pool, &format!("after-{operation:?}"), protected).await;
    let cursor = selected_cursor(&mut player, operation, inventory_item).await;
    submit_vault_operation(&mut player, operation, cursor).await;
    let receipt = wait_for_vault_commit(&pool, operation, &seed).await;

    // The client deliberately does not read the operation reply before the child is killed.
    kill_world(&mut running);
    drop(player);
    assert_committed_operation(&pool, operation, &seed, &receipt).await;

    let (replacement, _returned) = restart_vault_world(&pool, &format!("after-restart-{operation:?}"), protected).await;
    assert_committed_operation(&pool, operation, &seed, &receipt).await;
    stop_world(replacement).await;
}

async fn start_vault_player(pool: &PgPool, label: &str, protected: bool) -> (Running, Player, Option<[u8; 7]>) {
    let running = start_vault_world(pool, label, protected).await;
    let (player, item) = enter_vault_player(&running, protected).await;
    (running, player, item)
}

async fn restart_vault_world(pool: &PgPool, label: &str, protected: bool) -> (Running, Player) {
    let database = database_of(pool).await;
    let killed_run = world_0(&database).await.and_then(|world| world.run);
    let replacement = start_vault_world(pool, label, protected).await;
    wait_for_listed(&database, |world| world.is_accepting_players && world.run != killed_run).await;
    wait_for_old_session_cleanup(pool).await;
    wait_for_listener(&replacement).await;
    let (player, _) = enter_vault_player(&replacement, protected).await;
    (replacement, player)
}

struct FixtureSeed {
    character_id: i64,
    main_vault: i64,
    extra_vault: i64,
    main_item: String,
    changed_item: String,
    before_item: ItemRow,
    before_items: Vec<ItemIdentity>,
    before_options: Vec<(String, String, i16)>,
}

type ItemRow = (String, Option<i64>, String, Option<i16>, Option<i64>, i16, i32);
type ItemIdentity = (String, Option<i64>, String, Option<i16>, Option<i64>);
type HistoryRow = (
    String,
    Option<i64>,
    Option<String>,
    Option<i16>,
    Option<i64>,
    Option<i64>,
    Option<String>,
    Option<i16>,
    Option<i64>,
);

async fn seed_fixture(pool: &PgPool, operation: Operation) -> FixtureSeed {
    let (character_id, main_vault, extra_vault) = seed_vaults(pool).await;
    let main_item = insert_vault_item(pool, main_vault, 5, false).await;
    let changed_item = seed_changed_item(pool, operation, character_id, extra_vault).await;
    let before_item = vault_item_row(pool, &changed_item).await;
    let before_items = item_set(pool).await;
    let before_options = item_options_set(pool).await;
    let fixture = FixtureSeed {
        character_id,
        main_vault,
        extra_vault,
        main_item,
        changed_item,
        before_item,
        before_items,
        before_options,
    };
    assert_seed_fixture(pool, &fixture).await;
    fixture
}

async fn assert_seed_fixture(pool: &PgPool, seed: &FixtureSeed) {
    assert_eq!(seed.before_options, [(seed.changed_item.clone(), "luck".into(), 1)]);
    assert_eq!(seed.before_items.len(), 2);
    assert_eq!(selected_position(pool).await, 1);
    assert_balances(pool, seed.character_id, seed.extra_vault, 1_000, 200).await;
}

async fn seed_changed_item(pool: &PgPool, operation: Operation, character_id: i64, extra_vault: i64) -> String {
    if matches!(operation, Operation::ItemWithdrawal) {
        insert_vault_item(pool, extra_vault, 0, true).await
    } else {
        insert_character_item(pool, character_id, true).await
    }
}

async fn seed_vaults(pool: &PgPool) -> (i64, i64, i64) {
    seed(pool, "Player", "Knight", VAULT_CELL).await;
    let (account_id, character_id): (i64, i64) = sqlx::query_as(
        "SELECT accounts.id, characters.id FROM accounts JOIN characters ON characters.account_id = accounts.id
         WHERE accounts.login_name = 'Player' AND characters.name = 'Knight'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE accounts SET selected_vault_position = 1 WHERE id = $1")
        .bind(account_id)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("UPDATE characters SET zen = 1000, level = 1 WHERE id = $1")
        .bind(character_id)
        .execute(pool)
        .await
        .unwrap();
    let main_vault: i64 =
        sqlx::query_scalar("INSERT INTO vaults (account_id, position, zen) VALUES ($1, 0, 17) RETURNING id")
            .bind(account_id)
            .fetch_one(pool)
            .await
            .unwrap();
    let extra_vault: i64 =
        sqlx::query_scalar("INSERT INTO vaults (account_id, position, zen) VALUES ($1, 1, 200) RETURNING id")
            .bind(account_id)
            .fetch_one(pool)
            .await
            .unwrap();
    (character_id, main_vault, extra_vault)
}

async fn insert_character_item(pool: &PgPool, character: i64, with_option: bool) -> String {
    let id: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         VALUES ($1, 'inventory', 0, 'small_axe', 0, 18) RETURNING id::text",
    )
    .bind(character)
    .fetch_one(pool)
    .await
    .unwrap();
    if with_option {
        insert_luck(pool, &id).await;
    }
    id
}

async fn insert_vault_item(pool: &PgPool, vault: i64, slot: i16, with_option: bool) -> String {
    let id: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability, vault_id)
         VALUES (NULL, 'vault', $1, 'small_axe', 0, 18, $2) RETURNING id::text",
    )
    .bind(slot)
    .bind(vault)
    .fetch_one(pool)
    .await
    .unwrap();
    if with_option {
        insert_luck(pool, &id).await;
    }
    id
}

async fn insert_luck(pool: &PgPool, id: &str) {
    sqlx::query("INSERT INTO item_options (item_id, definition, rank) VALUES ($1::uuid, 'luck', 1)")
        .bind(id)
        .execute(pool)
        .await
        .unwrap();
}

async fn start_vault_world(pool: &PgPool, label: &str, protected: bool) -> Running {
    start(
        pool,
        &format!("vault-cut-{label}-{protected}"),
        VAULT_SETTINGS,
        |config| {
            if protected {
                config.replace("obfuscation = false", "obfuscation = true")
            } else {
                config
            }
        },
    )
    .await
}

async fn enter_vault_player(running: &Running, protected: bool) -> (Player, Option<[u8; 7]>) {
    let mut player = Player::login(running, "Player", protected).await;
    player.select("Knight").await;
    let entry = player.client.receive().await;
    assert_eq!(&entry.as_bytes()[..4], &[0xc3, 0x34, 0xf3, 3]);
    assert_eq!(entry.as_bytes()[4..6], VAULT_CELL);
    let inventory = player.client.receive_inventory().await;
    assert_eq!(inventory.code(), 0xf3);
    let inventory_bytes = inventory.as_bytes();
    let item = inventory_item(inventory_bytes);
    assert_eq!(player.client.receive().await.code(), 0x13);
    (player, item)
}

fn inventory_item(inventory_bytes: &[u8]) -> Option<[u8; 7]> {
    let mut item = None;
    for index in 0..usize::from(inventory_bytes[5]) {
        let base = 6 + index * 8;
        if inventory_bytes[base] == 12 {
            item = Some(inventory_bytes[base + 1..base + 8].try_into().unwrap());
        }
    }
    item
}

async fn selected_cursor(player: &mut Player, operation: Operation, inventory_item: Option<[u8; 7]>) -> [u8; 7] {
    let vault_item = open_selected_vault(player).await;
    item_cursor(operation, inventory_item, vault_item)
}

async fn open_selected_vault(player: &mut Player) -> Option<[u8; 7]> {
    player
        .client
        .send(Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap())
        .await;
    assert_eq!(player.client.receive().await.code(), 0x30);
    let contents = player.client.receive().await;
    assert_eq!(contents.code(), 0x31);
    let items = protocol::profiles::custom_1_02_09::game::ContainerItems::read(&contents)
        .unwrap()
        .unwrap()
        .items;
    let vault_item = items
        .iter()
        .find(|item| item.slot == 0)
        .map(|item| item.item.as_slice().try_into().unwrap());
    let zen = player.client.receive().await;
    assert_eq!(VaultZenResult::read(&zen).unwrap().unwrap().result, 1);
    assert_eq!(player.client.receive().await.code(), 0x83);
    vault_item
}

fn item_cursor(operation: Operation, inventory: Option<[u8; 7]>, vault: Option<[u8; 7]>) -> [u8; 7] {
    match operation {
        Operation::ItemDeposit => inventory.expect("item is visible in the character inventory"),
        Operation::ItemWithdrawal => vault.expect("item is visible in the selected vault"),
        Operation::ZenDeposit | Operation::ZenWithdrawal => AXE,
    }
}

async fn submit_vault_operation(player: &mut Player, operation: Operation, cursor: [u8; 7]) {
    match operation {
        Operation::ItemDeposit => {
            let mut body = vec![0, 12];
            body.extend(cursor);
            body.extend([2, 0]);
            player.client.send(Packet::encrypted_short(0x24, &body).unwrap()).await;
        }
        Operation::ItemWithdrawal => {
            let mut body = vec![2, 0];
            body.extend(cursor);
            body.extend([0, 12]);
            player.client.send(Packet::encrypted_short(0x24, &body).unwrap()).await;
        }
        Operation::ZenDeposit | Operation::ZenWithdrawal => {
            let request = protocol::profiles::custom_1_02_09::game::VaultZenRequest {
                mode: u8::from(matches!(operation, Operation::ZenWithdrawal)),
                amount: 50,
            };
            player.client.send(request.write().unwrap()).await;
        }
    }
}

async fn block_vault_operation<'a>(
    pool: &'a PgPool,
    player: &mut Player,
    operation: Operation,
    cursor: [u8; 7],
) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let observer = PgPoolOptions::new()
        .max_connections(1)
        .connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let mut blocker = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE applied_operations IN SHARE MODE")
        .execute(&mut *blocker)
        .await
        .unwrap();
    let blocker_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *blocker)
        .await
        .unwrap();
    submit_vault_operation(player, operation, cursor).await;
    wait_for_vault_receipt_wait(&observer, blocker_pid, operation.is_item()).await;
    blocker
}

async fn wait_for_vault_receipt_wait(pool: &PgPool, blocker_pid: i32, is_item: bool) {
    let required: Vec<String> = if is_item {
        vec!["items", "characters", "vaults", "item_history_entries"]
    } else {
        vec!["characters", "vaults"]
    }
    .into_iter()
    .map(str::to_owned)
    .collect();
    tokio::time::timeout(WAIT, async {
        loop {
            let found: bool = sqlx::query_scalar(
                "SELECT EXISTS (
                    SELECT 1 FROM pg_stat_activity activity
                    WHERE activity.datname = current_database()
                      AND activity.state = 'active'
                      AND activity.wait_event_type = 'Lock'
                      AND activity.query ILIKE '%INSERT INTO applied_operations%'
                      AND $1 = ANY(pg_blocking_pids(activity.pid))
                      AND (
                        SELECT count(DISTINCT relation.relname)
                        FROM pg_locks lock
                        JOIN pg_class relation ON relation.oid = lock.relation
                        WHERE lock.pid = activity.pid AND lock.granted
                          AND lock.mode = 'RowExclusiveLock'
                          AND relation.relname::text = ANY($2::text[])
                      ) = cardinality($2::text[])
                )",
            )
            .bind(blocker_pid)
            .bind(&required)
            .fetch_one(pool)
            .await
            .unwrap();
            if found {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("vault write must hold all applied-state locks while waiting at its receipt");
}

async fn wait_for_vault_commit(pool: &PgPool, operation: Operation, seed: &FixtureSeed) -> String {
    tokio::time::timeout(WAIT, async {
        loop {
            let receipt: Option<String> = sqlx::query_scalar(
                "SELECT id::text FROM applied_operations WHERE kind = 'vault' AND outcome = 'applied'",
            )
            .fetch_optional(pool)
            .await
            .unwrap();
            if let Some(receipt) = receipt
                && receipt_has_effect(pool, operation, seed, &receipt).await
            {
                break receipt;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("vault transaction and receipt committed before the network result is read")
}

async fn receipt_has_effect(pool: &PgPool, operation: Operation, seed: &FixtureSeed, receipt: &str) -> bool {
    if !operation.is_item() {
        return true;
    }
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM item_history_entries WHERE operation_id = $1::uuid AND item_id = $2::uuid AND kind = 'moved')",
    )
    .bind(receipt)
    .bind(&seed.changed_item)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn assert_committed_operation(pool: &PgPool, operation: Operation, seed: &FixtureSeed, receipt: &str) {
    assert_eq!(receipt_rows(pool).await, 1);
    assert_eq!(selected_position(pool).await, 1);
    assert_main_isolated(pool, seed).await;
    assert_committed_items(pool, operation, seed).await;
    assert_vault_receipt(pool, seed, receipt).await;
    assert_committed_effect(pool, operation, seed, receipt).await;
}

async fn assert_committed_items(pool: &PgPool, operation: Operation, seed: &FixtureSeed) {
    let mut expected_items = seed.before_items.clone();
    if matches!(operation, Operation::ItemWithdrawal) {
        let item = expected_items
            .iter_mut()
            .find(|item| item.0 == seed.changed_item)
            .unwrap();
        *item = (
            seed.changed_item.clone(),
            Some(seed.character_id),
            "inventory".into(),
            Some(0),
            None,
        );
    }
    if matches!(operation, Operation::ItemDeposit) {
        let item = expected_items
            .iter_mut()
            .find(|item| item.0 == seed.changed_item)
            .unwrap();
        *item = (
            seed.changed_item.clone(),
            None,
            "vault".into(),
            Some(0),
            Some(seed.extra_vault),
        );
    }
    expected_items.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(item_set(pool).await, expected_items);
    assert_eq!(item_options_set(pool).await, seed.before_options);
}

async fn assert_vault_receipt(pool: &PgPool, seed: &FixtureSeed, receipt: &str) {
    let row: (String, String, Vec<i64>, String, bool) = sqlx::query_as(
        "SELECT id::text, kind, character_ids, outcome, COALESCE(cardinality(created_items), 0) = 0 FROM applied_operations WHERE id = $1::uuid",
    )
    .bind(receipt)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(row.0, receipt);
    assert_eq!(row.1, "vault");
    assert_eq!(row.2, [seed.character_id]);
    assert_eq!(row.3, "applied");
    assert!(row.4);
}

async fn assert_committed_effect(pool: &PgPool, operation: Operation, seed: &FixtureSeed, receipt: &str) {
    match operation {
        Operation::ItemWithdrawal => assert_item_withdrawal(pool, seed, receipt).await,
        Operation::ItemDeposit => assert_item_deposit(pool, seed, receipt).await,
        Operation::ZenWithdrawal => assert_balances(pool, seed.character_id, seed.extra_vault, 1_049, 150).await,
        Operation::ZenDeposit => assert_balances(pool, seed.character_id, seed.extra_vault, 950, 250).await,
    }
    assert_eq!(
        item_history_rows(pool, &seed.changed_item).await,
        i64::from(operation.is_item())
    );
}

async fn assert_item_withdrawal(pool: &PgPool, seed: &FixtureSeed, receipt: &str) {
    let after = vault_item_row(pool, &seed.changed_item).await;
    assert_eq!(
        after,
        (
            seed.changed_item.clone(),
            Some(seed.character_id),
            "inventory".into(),
            Some(0),
            None,
            0,
            18
        )
    );
    assert_eq!(item_options(pool, &seed.changed_item).await, [("luck".into(), 1)]);
    assert_balances(pool, seed.character_id, seed.extra_vault, 999, 200).await;
    assert_withdrawal_history(pool, seed, receipt).await;
}

async fn assert_item_deposit(pool: &PgPool, seed: &FixtureSeed, receipt: &str) {
    let after = vault_item_row(pool, &seed.changed_item).await;
    assert_eq!(
        after,
        (
            seed.changed_item.clone(),
            None,
            "vault".into(),
            Some(0),
            Some(seed.extra_vault),
            0,
            18
        )
    );
    assert_eq!(item_options(pool, &seed.changed_item).await, [("luck".into(), 1)]);
    assert_balances(pool, seed.character_id, seed.extra_vault, 1_000, 200).await;
    assert_deposit_history(pool, seed, receipt).await;
}

async fn assert_withdrawal_history(pool: &PgPool, seed: &FixtureSeed, receipt: &str) {
    let history: HistoryRow = sqlx::query_as(
        "SELECT item_id::text, from_character_id, from_location, from_slot, from_vault_id,
                to_character_id, to_location, to_slot, to_vault_id
         FROM item_history_entries WHERE operation_id = $1::uuid",
    )
    .bind(receipt)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        (
            seed.changed_item.clone(),
            None,
            Some("vault".into()),
            Some(0),
            Some(seed.extra_vault),
            Some(seed.character_id),
            Some("inventory".into()),
            Some(0),
            None
        )
    );
}

async fn assert_deposit_history(pool: &PgPool, seed: &FixtureSeed, receipt: &str) {
    let history: HistoryRow = sqlx::query_as(
        "SELECT item_id::text, from_character_id, from_location, from_slot, from_vault_id,
                to_character_id, to_location, to_slot, to_vault_id
         FROM item_history_entries WHERE operation_id = $1::uuid",
    )
    .bind(receipt)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(
        history,
        (
            seed.changed_item.clone(),
            Some(seed.character_id),
            Some("inventory".into()),
            Some(0),
            None,
            None,
            Some("vault".into()),
            Some(0),
            Some(seed.extra_vault)
        )
    );
}

async fn assert_main_isolated(pool: &PgPool, seed: &FixtureSeed) {
    assert_eq!(vault_zen(pool, seed.main_vault).await, 17);
    let main_item: ItemRow = sqlx::query_as(
        "SELECT id::text, character_id, location, slot, vault_id, level, durability FROM items WHERE id = $1::uuid",
    )
    .bind(&seed.main_item)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(main_item.0, seed.main_item);
    assert_eq!(main_item.1, None);
    assert_eq!(main_item.2, "vault");
    assert_eq!(main_item.3, Some(5));
    assert_eq!(main_item.4, Some(seed.main_vault));
}

async fn assert_balances(pool: &PgPool, character: i64, vault: i64, carried: i64, vault_zen: i64) {
    let values: (i64, i64) = sqlx::query_as(
        "SELECT characters.zen, vaults.zen FROM characters JOIN vaults ON vaults.account_id = characters.account_id
         WHERE characters.id = $1 AND vaults.id = $2",
    )
    .bind(character)
    .bind(vault)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(values, (carried, vault_zen));
}

async fn vault_zen(pool: &PgPool, vault: i64) -> i64 {
    sqlx::query_scalar("SELECT zen FROM vaults WHERE id = $1")
        .bind(vault)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn vault_item_row(pool: &PgPool, id: &str) -> ItemRow {
    sqlx::query_as(
        "SELECT id::text, character_id, location, slot, vault_id, level, durability FROM items WHERE id = $1::uuid",
    )
    .bind(id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn item_set(pool: &PgPool) -> Vec<ItemIdentity> {
    sqlx::query_as("SELECT id::text, character_id, location, slot, vault_id FROM items ORDER BY id")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn item_options_set(pool: &PgPool) -> Vec<(String, String, i16)> {
    sqlx::query_as("SELECT item_id::text, definition, rank FROM item_options ORDER BY item_id, definition")
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn item_options(pool: &PgPool, id: &str) -> Vec<(String, i16)> {
    sqlx::query_as("SELECT definition, rank FROM item_options WHERE item_id = $1::uuid ORDER BY definition")
        .bind(id)
        .fetch_all(pool)
        .await
        .unwrap()
}

async fn receipt_rows(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'vault'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn item_history_rows(pool: &PgPool, item: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM item_history_entries WHERE item_id = $1::uuid")
        .bind(item)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn selected_position(pool: &PgPool) -> i16 {
    sqlx::query_scalar("SELECT selected_vault_position FROM accounts WHERE login_name = 'Player'")
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn wait_for_old_session_cleanup(pool: &PgPool) {
    tokio::time::timeout(WAIT, async {
        while session_count(pool).await != 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("old session is cleaned by the replacement run");
}

async fn wait_for_listener(running: &Running) {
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

fn kill_world(running: &mut Running) {
    running.child.kill().expect("kill only the fixture world");
    assert!(!wait_for_exit(running).success());
}

async fn stop_world(mut running: Running) {
    running.child.kill().expect("stop fixture world");
    let _ = wait_for_exit(&mut running);
}

#[sqlx::test]
async fn vault_item_process_cut_before_commit_preserves_state(pool: PgPool) {
    process_cut_before_commit(pool, false, Operation::ItemDeposit).await;
}

#[sqlx::test]
async fn vault_item_process_cut_after_commit_recovers_withdrawal(pool: PgPool) {
    process_cut_after_commit(pool, false, Operation::ItemWithdrawal).await;
}

#[sqlx::test]
async fn vault_zen_process_cut_before_commit_preserves_state(pool: PgPool) {
    process_cut_before_commit(pool, false, Operation::ZenDeposit).await;
}

#[sqlx::test]
async fn vault_zen_process_cut_after_commit_recovers_withdrawal(pool: PgPool) {
    process_cut_after_commit(pool, false, Operation::ZenWithdrawal).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_item_process_cut_before_commit_with_obfuscation(pool: PgPool) {
    process_cut_before_commit(pool, true, Operation::ItemDeposit).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_item_process_cut_after_commit_with_obfuscation(pool: PgPool) {
    process_cut_after_commit(pool, true, Operation::ItemWithdrawal).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_zen_process_cut_before_commit_with_obfuscation(pool: PgPool) {
    process_cut_before_commit(pool, true, Operation::ZenDeposit).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_zen_process_cut_after_commit_with_obfuscation(pool: PgPool) {
    process_cut_after_commit(pool, true, Operation::ZenWithdrawal).await;
}

#[sqlx::test]
async fn vault_item_withdrawal_process_cut_before_commit_preserves_state(pool: PgPool) {
    process_cut_before_commit(pool, false, Operation::ItemWithdrawal).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_item_withdrawal_process_cut_before_commit_preserves_state_with_obfuscation(pool: PgPool) {
    process_cut_before_commit(pool, true, Operation::ItemWithdrawal).await;
}

#[sqlx::test]
async fn vault_zen_withdrawal_process_cut_before_commit_preserves_state(pool: PgPool) {
    process_cut_before_commit(pool, false, Operation::ZenWithdrawal).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_zen_withdrawal_process_cut_before_commit_preserves_state_with_obfuscation(pool: PgPool) {
    process_cut_before_commit(pool, true, Operation::ZenWithdrawal).await;
}

#[sqlx::test]
async fn vault_item_deposit_process_cut_after_commit_recovers_deposit(pool: PgPool) {
    process_cut_after_commit(pool, false, Operation::ItemDeposit).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_item_deposit_process_cut_after_commit_recovers_deposit_with_obfuscation(pool: PgPool) {
    process_cut_after_commit(pool, true, Operation::ItemDeposit).await;
}

#[sqlx::test]
async fn vault_zen_deposit_process_cut_after_commit_recovers_deposit(pool: PgPool) {
    process_cut_after_commit(pool, false, Operation::ZenDeposit).await;
}

#[cfg(feature = "obfuscation")]
#[sqlx::test]
async fn vault_zen_deposit_process_cut_after_commit_recovers_deposit_with_obfuscation(pool: PgPool) {
    process_cut_after_commit(pool, true, Operation::ZenDeposit).await;
}

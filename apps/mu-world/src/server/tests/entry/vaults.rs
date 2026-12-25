use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use protocol::profiles::custom_1_02_09::game::{Inventory, MoveItem, MoveItemResult, VaultZenResult};
use protocol::profiles::custom_1_02_09::game::{Notice, VaultPinAction};
use protocol::{Kind, Packet};
use sqlx::PgPool;
use tokio::time::{Duration, timeout};

use crate::config::{Config, VaultFeeModuleConfig};

use super::reentry::{expect_lumen, select_knight};
use super::wire::Wire;
use super::{WAIT, example, login, receive, send, start, start_with_config};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

mod death;

const KNIGHT: &[u8; 10] = b"Knight\0\0\0\0";
const DEPOSIT_FIFTY_ZEN: &[u8; 8] = &[0xc1, 0x08, 0x81, 0x08, 0x86, 0x34, 0xab, 0xd8];
const WITHDRAW_ONE_ZEN: &[u8; 8] = &[0xc1, 0x08, 0x81, 0x09, 0xb4, 0x06, 0x99, 0xea];
const WITHDRAW_TWENTY_ZEN: &[u8; 8] = &[0xc1, 0x08, 0x81, 0x09, 0xa1, 0x13, 0x8c, 0xff];

#[sqlx::test]
async fn selected_vault_opens_only_at_the_reachable_vault_and_selection_waits_for_close(
    pool: PgPool,
) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.extra_count = 2;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;

    command(&mut traveler, "/vault 2").await?;
    expect_notice(&mut traveler, "Vault 2 selected.").await?;
    assert_eq!(selected_position(&pool).await?, 2);

    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    expect_vault_open(&mut traveler, 0).await?;
    assert_eq!(vault_count(&pool).await?, 1);

    command(&mut traveler, "/wh 1").await?;
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());
    assert_eq!(selected_position(&pool).await?, 2);

    send(&mut traveler, Packet::short(0x82, &[])?).await;
    assert_eq!(receive(&mut traveler).await.as_bytes(), [0xc1, 3, 0x82]);
    command(&mut traveler, "/wh 1").await?;
    expect_notice(&mut traveler, "Vault 1 selected.").await?;
    assert_eq!(selected_position(&pool).await?, 1);

    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    expect_vault_open(&mut traveler, 0).await?;
    assert_eq!(vault_count(&pool).await?, 2);

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_vault_pin_request_is_refused_while_the_player_state_stays_busy(pool: PgPool) -> TestResult<()> {
    use tokio::sync::oneshot;

    let mut config = example()?;
    config.database.acquire_seconds = 1.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 0, Some(4321)).await?;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    expect_vault_open(&mut traveler, 1).await?;
    let action = VaultPinAction {
        action: 0,
        pin: 4321,
        personal_code: vec![0; 10],
    };
    let (ready, active) = oneshot::channel();
    let (release, paused) = oneshot::channel();
    let presence = server.presence.clone();
    let pause = tokio::spawn(async move {
        presence.pause_active_character_for_test(ready, paused).await;
    });
    timeout(WAIT, active).await??;

    send(&mut traveler, action.write()?).await;
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());
    expect_notice(&mut traveler, "The database cannot check your account right now").await?;

    release.send(()).expect("the test still holds the player state");
    pause.await?;
    send(&mut traveler, action.write()?).await;
    assert_pin_reply(&mut traveler, 0x0c).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn malformed_and_unconfigured_vault_selectors_leave_the_account_selection_alone(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.extra_count = 1;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    select_knight(&mut traveler).await?;
    expect_lumen(&mut traveler).await;

    command(&mut traveler, "/vault 2").await?;
    expect_notice(&mut traveler, "That vault is not available.").await?;
    command(&mut traveler, "/wh nope").await?;
    expect_notice(&mut traveler, "Use /vault N or /wh N.").await?;
    command(&mut traveler, "/vault 1 extra").await?;
    expect_notice(&mut traveler, "Use /vault N or /wh N.").await?;
    assert_eq!(selected_position(&pool).await?, 0);
    assert_eq!(vault_count(&pool).await?, 0);

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_failed_vault_load_never_announces_an_empty_window(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &4_u16.to_be_bytes())?).await;
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());
    assert_eq!(vault_count(&pool).await?, 0);
    sqlx::query("DROP TABLE vaults CASCADE").execute(&pool).await?;

    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    let failure = receive_stage(&mut traveler, "database failure notice").await;
    assert_eq!(failure.code(), 0x0d);
    assert!(Notice::read(&failure, protocol::TextEncoding::Ascii)?.is_some());
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_extra_vault_has_its_own_balance_and_pin(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 50, Some(4321)).await?;
    open_test_vault_with_zen(&mut traveler, 50, 1).await?;
    send(&mut traveler, Packet::short(0x82, &[])?).await;
    assert_eq!(receive(&mut traveler).await.as_bytes(), [0xc1, 3, 0x82]);

    command(&mut traveler, "/vault 1").await?;
    expect_notice(&mut traveler, "Vault 1 selected.").await?;
    open_test_vault_with_zen(&mut traveler, 0, 0).await?;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_zen_deposit_only_changes_the_selected_extra_vault_balance(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    sqlx::query(
        "INSERT INTO vaults (account_id, position, zen)
         SELECT accounts.id, balances.position, balances.zen
         FROM accounts JOIN (VALUES ('Player', 0, 20), ('Player', 1, 30), ('Player', 2, 40), ('Other', 1, 60))
           AS balances(login_name, position, zen) ON accounts.login_name = balances.login_name",
    )
    .execute(&pool)
    .await?;
    enter_knight_at_test_vault(&mut traveler).await?;

    command(&mut traveler, "/vault 1").await?;
    expect_notice(&mut traveler, "Vault 1 selected.").await?;
    open_test_vault_with_balances(&mut traveler, 30, 100, 0).await?;
    traveler.write(DEPOSIT_FIFTY_ZEN).await?;
    assert_zen_reply(&mut traveler, 1, 80, 50).await?;

    let balances: Vec<(String, i16, i64)> = sqlx::query_as(
        "SELECT accounts.login_name, vaults.position, vaults.zen FROM vaults
         JOIN accounts ON accounts.id = vaults.account_id ORDER BY accounts.login_name, vaults.position",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(
        balances,
        [
            ("Other".into(), 1, 60),
            ("Player".into(), 0, 20),
            ("Player".into(), 1, 80),
            ("Player".into(), 2, 40)
        ]
    );
    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

#[sqlx::test]
async fn zen_deposits_and_withdrawals_use_the_selected_vault_and_charge_the_observed_fee(
    pool: PgPool,
) -> TestResult<()> {
    check_zen_withdrawal_fee(pool, example()?, 69).await
}

#[sqlx::test]
async fn a_fixed_vault_fee_replaces_the_level_based_zen_withdrawal_fee(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(7);
    check_zen_withdrawal_fee(pool, config, 63).await
}

#[sqlx::test]
async fn a_world_can_disable_the_zen_withdrawal_fee(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(0);
    check_zen_withdrawal_fee(pool, config, 70).await
}

#[sqlx::test]
async fn a_muna_rule_sets_the_zen_withdrawal_fee(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee.luau")?;
    check_zen_withdrawal_fee(pool, config, 63).await
}

#[sqlx::test]
async fn a_zen_withdrawal_rule_receives_the_documented_view(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee_view.luau")?;
    check_zen_withdrawal_fee(pool, config, 63).await
}

#[sqlx::test]
async fn a_zen_withdrawal_rule_receives_the_level_and_pin_fee_after_unlock(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("pin_vault_fee_view.luau")?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query("UPDATE characters SET level = 10, zen = 50 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    create_test_vault(&pool, 50, Some(4321)).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    open_test_vault_with_balances(&mut traveler, 50, 50, 1).await?;
    unlock_test_vault(&mut traveler).await?;

    withdraw_twenty_zen(&mut traveler, (1, 30, 40)).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (30, 40));

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

#[sqlx::test]
async fn the_bundled_fee_rule_loaded_relative_to_the_config_matches_the_default(pool: PgPool) -> TestResult<()> {
    let (config, _scratch) = crate::config::config_with_bundled_vault_fee();
    check_zen_withdrawal_fee(pool, config, 69).await
}

#[sqlx::test]
async fn a_muna_rule_waives_the_zen_fee_after_the_player_unlocks_a_pin_protected_vault(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee.luau")?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = open_fee_test_vault(address, &pool, true).await?;
    unlock_test_vault(&mut traveler).await?;
    deposit_fifty_zen(&mut traveler).await?;

    withdraw_twenty_zen(&mut traveler, (1, 30, 70)).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (30, 70));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn unlock_test_vault(traveler: &mut Wire) -> TestResult<()> {
    let unlock = VaultPinAction {
        action: 0,
        pin: 4321,
        personal_code: vec![0; 10],
    };
    send(traveler, unlock.write()?).await;
    assert_pin_reply(traveler, 0x0c).await
}

#[sqlx::test]
async fn an_invalid_muna_quote_refuses_withdrawal_but_keeps_deposits_free(pool: PgPool) -> TestResult<()> {
    let (server, simulation, mut traveler, vault_id) = start_invalid_fee_vault(&pool).await?;
    let item_id: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight' RETURNING id::text",
    )
    .fetch_one(&pool)
    .await?;
    let packets = select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    open_test_vault_with_balances(&mut traveler, 50, 50, 0).await?;

    withdraw_twenty_zen(&mut traveler, (0, 0, 0)).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_no_vault_receipt(&pool).await?;
    assert_eq!(test_vault_balances(&pool).await?, (50, 50));

    let inventory = Inventory::read(&packets[1])?.ok_or("expected the character inventory")?;
    let item = inventory
        .items
        .into_iter()
        .find(|item| item.slot == 12)
        .ok_or("expected the axe")?;
    let deposit = MoveItem {
        source_container: 0,
        source_slot: item.slot,
        item: item.item,
        target_container: 2,
        target_slot: 0,
    };
    send(&mut traveler, deposit.write()?).await;
    let reply = MoveItemResult::read(&receive_stage(&mut traveler, "free item deposit").await)?
        .ok_or("expected item move result")?;
    assert_eq!((reply.result, reply.slot, reply.item), (2, 0, deposit.item));
    assert_no_follow_up(&mut traveler).await;
    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_eq!(test_vault_balances(&pool).await?, (50, 50));

    traveler.write(DEPOSIT_FIFTY_ZEN).await?;
    assert_zen_reply(&mut traveler, 1, 100, 0).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (100, 0));

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

#[sqlx::test]
async fn an_item_withdrawal_whose_quote_fails_is_refused_without_a_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, mut traveler, vault_id) = start_invalid_fee_vault(&pool).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    let contents = open_test_vault_with_balances(&mut traveler, 50, 50, 0).await?;

    let result = withdraw_vault_item(&mut traveler, &contents).await?;
    assert_eq!(result.result, 0xff);
    assert_no_follow_up(&mut traveler).await;
    assert_no_vault_receipt(&pool).await?;
    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_eq!(test_vault_balances(&pool).await?, (50, 50));

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

async fn start_invalid_fee_vault(pool: &PgPool) -> TestResult<(super::Server, super::Simulation, Wire, i64)> {
    let (config, _generation) = with_fee_module("invalid_vault_fee.luau")?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, pool).await?;
    sqlx::query("UPDATE characters SET level = 10, zen = 50 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    let vault_id = create_test_vault(pool, 50, None).await?;
    Ok((server, simulation, traveler, vault_id))
}

#[sqlx::test]
async fn a_pin_locked_vault_refuses_a_zen_withdrawal_with_a_muna_fee_module_configured(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee.luau")?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = open_fee_test_vault(address, &pool, true).await?;
    deposit_fifty_zen(&mut traveler).await?;

    withdraw_twenty_zen(&mut traveler, (0, 0, 0)).await?;
    expect_notice(&mut traveler, "WareHouse").await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (50, 50));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

/// A copy of the generation whose scripts folder also holds one test rule.
struct FeeGeneration(PathBuf);

impl Drop for FeeGeneration {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn with_fee_module(file: &str) -> TestResult<(Config, FeeGeneration)> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    let copy = FeeGeneration(std::env::temp_dir().join(format!("mu-world-fee-{}-{number}", std::process::id())));
    let mut config = example()?;
    copy_folder(&config.world.generation, &copy.0)?;
    config.world.generation = copy.0.clone();
    let path = copy.0.join("scripts").join(file);
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shared/scripts");
    std::fs::copy(fixtures.join(file), &path)?;
    config.vaults.fee_module = Some(VaultFeeModuleConfig {
        path,
        memory_bytes: 4_194_304.try_into()?,
        execution_milliseconds: 2_000.try_into()?,
        concurrent_evaluations: 1.try_into()?,
    });
    Ok((config, copy))
}

fn copy_folder(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

async fn check_zen_withdrawal_fee(pool: PgPool, config: Config, expected_carried: u32) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = open_fee_test_vault(address, &pool, false).await?;
    deposit_fifty_zen(&mut traveler).await?;
    withdraw_twenty_zen(&mut traveler, (1, 30, expected_carried)).await?;
    assert_eq!(test_vault_balances(&pool).await?, (30, i64::from(expected_carried)));
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn open_fee_test_vault(address: SocketAddr, pool: &PgPool, has_pin: bool) -> TestResult<Wire> {
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    prepare_fee_test_balance(pool, has_pin).await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    let contents = open_test_vault_with_balances(&mut traveler, 0, 100, u8::from(has_pin)).await?;
    assert_empty_vault(&contents);
    Ok(traveler)
}

async fn prepare_fee_test_balance(pool: &PgPool, has_pin: bool) -> TestResult<()> {
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, zen = 100 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    if has_pin {
        sqlx::query("INSERT INTO vaults (account_id, pin) SELECT id, 4321 FROM accounts WHERE login_name = 'Player'")
            .execute(pool)
            .await?;
    }
    Ok(())
}

async fn deposit_fifty_zen(traveler: &mut Wire) -> TestResult<()> {
    traveler.write(DEPOSIT_FIFTY_ZEN).await?;
    assert_zen_reply(traveler, 1, 50, 50).await
}

async fn withdraw_twenty_zen(traveler: &mut Wire, expected: (u8, u32, u32)) -> TestResult<()> {
    let (result, vault, carried) = expected;
    traveler.write(WITHDRAW_TWENTY_ZEN).await?;
    assert_zen_reply(traveler, result, vault, carried).await
}

#[sqlx::test]
async fn a_free_muna_quote_allows_item_withdrawals_with_no_zen_or_pin(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee_view.luau")?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    let items = open_test_vault_with_zen(&mut traveler, 0, 0).await?;
    assert_eq!(items.as_bytes()[5], 1);
    let request = MoveItem {
        source_container: 2,
        source_slot: 0,
        item: items.as_bytes()[7..14].to_vec(),
        target_container: 0,
        target_slot: 12,
    };
    send(&mut traveler, request.write()?).await;
    let reply = MoveItemResult::read(&receive_stage(&mut traveler, "free item withdrawal").await)?
        .ok_or("expected item move result")?;
    assert_eq!((reply.result, reply.slot), (0, 12));
    assert_no_follow_up(&mut traveler).await;
    let state: (String, i64, i64) = sqlx::query_as(
        "SELECT items.location, characters.zen, vaults.zen FROM items JOIN characters ON characters.id = items.character_id JOIN vaults ON vaults.account_id = characters.account_id WHERE items.id = $1::uuid AND vaults.id = $2",
    )
    .bind(item_id)
    .bind(vault_id)
    .fetch_one(&pool)
    .await?;
    assert_eq!(state, ("inventory".into(), 0, 0));
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_charged_item_withdrawal_pays_the_fixed_fee(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(7);
    check_charged_item_withdrawal(pool, config).await
}

#[sqlx::test]
async fn a_charged_item_withdrawal_pays_the_muna_quote(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("seven_vault_fee.luau")?;
    check_charged_item_withdrawal(pool, config).await
}

async fn check_charged_item_withdrawal(pool: PgPool, config: Config) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    let item_id = prepare_charged_item_withdrawal(&mut traveler, &pool).await?;
    let contents = open_test_vault_with_balances(&mut traveler, 50, 50, 0).await?;

    let result = withdraw_vault_item(&mut traveler, &contents).await?;
    assert_eq!((result.result, result.slot), (0, 12));
    assert_zen_reply(&mut traveler, 1, 50, 43).await?;
    assert_charged_item_withdrawal_persisted(&pool, &item_id).await?;

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

async fn prepare_charged_item_withdrawal(traveler: &mut Wire, pool: &PgPool) -> TestResult<String> {
    create_knight_for_test_vault(traveler, pool).await?;
    sqlx::query("UPDATE characters SET zen = 50 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    let vault_id = create_test_vault(pool, 50, None).await?;
    let item_id = put_small_axe_in_vault(pool, vault_id).await?;
    enter_knight_at_test_vault(traveler).await?;
    Ok(item_id)
}

async fn assert_charged_item_withdrawal_persisted(pool: &PgPool, item_id: &str) -> TestResult<()> {
    assert_eq!(test_vault_balances(pool).await?, (50, 43));
    let location: String = sqlx::query_scalar(
        "SELECT items.location FROM items JOIN characters ON characters.id = items.character_id
         WHERE items.id = $1::uuid AND characters.name = 'Knight'",
    )
    .bind(item_id)
    .fetch_one(pool)
    .await?;
    assert_eq!(location, "inventory");
    assert_eq!(vault_receipt_count(pool).await?, 1);
    Ok(())
}

#[sqlx::test]
async fn an_unpayable_zen_withdrawal_fee_is_refused_with_the_original_notice(pool: PgPool) -> TestResult<()> {
    check_unpayable_zen_fee(pool, example()?, 1, "Usted necesita 1 zen para retirar items del bault").await
}

#[sqlx::test]
async fn an_unpayable_zen_withdrawal_shows_the_fixed_fee(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(7);
    check_unpayable_zen_fee(pool, config, 3, "Usted necesita 7 zen para retirar items del bault").await
}

#[sqlx::test]
async fn an_unpayable_zen_withdrawal_shows_the_muna_quote(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee.luau")?;
    check_unpayable_zen_fee(pool, config, 3, "Usted necesita 7 zen para retirar items del bault").await
}

async fn check_unpayable_zen_fee(pool: PgPool, config: Config, vault_zen: u32, notice: &str) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, i64::from(vault_zen), None).await?;
    assert_empty_vault(&open_test_vault_with_zen(&mut traveler, vault_zen, 0).await?);

    assert_zen_fee_refusal(&mut traveler, notice).await?;
    assert_eq!(test_vault_balances(&pool).await?, (i64::from(vault_zen), 0));
    assert_no_vault_receipt(&pool).await?;
    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

async fn assert_zen_fee_refusal(traveler: &mut Wire, notice: &str) -> TestResult<()> {
    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(traveler, 0, 0, 0).await?;
    expect_notice(traveler, notice).await?;
    assert_no_follow_up(traveler).await;
    Ok(())
}

#[sqlx::test]
async fn a_fixed_fee_does_not_add_a_notice_to_a_zen_withdrawal_from_an_empty_vault(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(7);
    check_empty_vault_zen_refusal(pool, config).await
}

#[sqlx::test]
async fn a_muna_fee_does_not_add_a_notice_to_a_zen_withdrawal_from_an_empty_vault(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("vault_fee.luau")?;
    check_empty_vault_zen_refusal(pool, config).await
}

async fn check_empty_vault_zen_refusal(pool: PgPool, config: Config) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    open_test_vault_with_zen(&mut traveler, 0, 0).await?;

    assert_empty_vault_zen_refusal(&mut traveler).await?;
    assert_eq!(test_vault_balances(&pool).await?, (0, 0));
    assert_no_vault_receipt(&pool).await?;

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

async fn assert_empty_vault_zen_refusal(traveler: &mut Wire) -> TestResult<()> {
    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(traveler, 0, 0, 0).await?;
    assert_no_follow_up(traveler).await;
    Ok(())
}

#[sqlx::test]
async fn an_unpayable_item_withdrawal_fee_is_refused_with_the_original_notice(pool: PgPool) -> TestResult<()> {
    check_unpayable_item_fee(pool, example()?, "Usted necesita 1 zen para retirar items del bault").await
}

#[sqlx::test]
async fn an_unpayable_item_withdrawal_shows_the_fixed_fee(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    config.vaults.withdrawal_fee_zen = Some(7);
    check_unpayable_item_fee(pool, config, "Usted necesita 7 zen para retirar items del bault").await
}

#[sqlx::test]
async fn an_unpayable_item_withdrawal_shows_the_muna_quote(pool: PgPool) -> TestResult<()> {
    let (config, _generation) = with_fee_module("seven_vault_fee.luau")?;
    check_unpayable_item_fee(pool, config, "Usted necesita 7 zen para retirar items del bault").await
}

async fn check_unpayable_item_fee(pool: PgPool, config: Config, notice: &str) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    let contents = open_test_vault_with_zen(&mut traveler, 0, 0).await?;
    assert_item_fee_refusal(&mut traveler, &contents, notice).await?;
    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_no_vault_receipt(&pool).await?;

    stop_vault_test(server, simulation, traveler).await;
    Ok(())
}

async fn assert_item_fee_refusal(traveler: &mut Wire, contents: &Packet, notice: &str) -> TestResult<()> {
    let result = withdraw_vault_item(traveler, contents).await?;
    assert_eq!(result.result, 0xff);
    expect_notice(traveler, notice).await?;
    assert_no_follow_up(traveler).await;
    Ok(())
}

async fn withdraw_vault_item(traveler: &mut Wire, contents: &Packet) -> TestResult<MoveItemResult> {
    send(
        traveler,
        MoveItem {
            source_container: 2,
            source_slot: 0,
            item: contents.as_bytes()[7..14].to_vec(),
            target_container: 0,
            target_slot: 12,
        }
        .write()?,
    )
    .await;
    Ok(
        MoveItemResult::read(&receive_stage(traveler, "vault item withdrawal").await)?
            .ok_or("expected item move result")?,
    )
}

async fn stop_vault_test(server: super::Server, simulation: super::Simulation, traveler: Wire) {
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn a_locked_zen_withdrawal_is_refused_with_the_original_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 4, Some(4321)).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    open_test_vault_with_zen(&mut traveler, 4, 1).await?;

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    expect_notice(&mut traveler, "WareHouse").await?;
    assert_no_follow_up(&mut traveler).await;

    assert_eq!(test_vault_balances(&pool).await?, (4, 0));
    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_no_vault_receipt(&pool).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_locked_item_withdrawal_prefers_the_locked_notice_over_the_unpayable_fee(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 1, Some(4321)).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    let contents = open_test_vault_with_zen(&mut traveler, 1, 1).await?;

    send(
        &mut traveler,
        MoveItem {
            source_container: 2,
            source_slot: 0,
            item: contents.as_bytes()[7..14].to_vec(),
            target_container: 0,
            target_slot: 12,
        }
        .write()?,
    )
    .await;
    let result = MoveItemResult::read(&receive_stage(&mut traveler, "vault item refusal").await)?
        .ok_or("expected item move result")?;
    assert_eq!(result.result, 0xff);
    expect_notice(&mut traveler, "WareHouse").await?;
    assert_no_follow_up(&mut traveler).await;

    assert_eq!(test_vault_balances(&pool).await?, (1, 0));
    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_no_vault_receipt(&pool).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_administratively_locked_zen_withdrawal_is_refused_without_a_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query("UPDATE characters SET has_items_locked = true WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    create_test_vault(&pool, 1, None).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    open_test_vault_with_zen(&mut traveler, 1, 0).await?;

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (1, 0));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_invalid_item_withdrawal_is_refused_without_a_fee_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    put_small_axe_in_vault(&pool, vault_id).await?;
    let contents = open_test_vault_with_zen(&mut traveler, 0, 0).await?;

    send(
        &mut traveler,
        MoveItem {
            source_container: 2,
            source_slot: 0,
            item: contents.as_bytes()[7..14].to_vec(),
            target_container: 0,
            target_slot: 5,
        }
        .write()?,
    )
    .await;
    let result = MoveItemResult::read(&receive_stage(&mut traveler, "vault item refusal").await)?
        .ok_or("expected item move result")?;
    assert_eq!(result.result, 0xff);
    assert_no_follow_up(&mut traveler).await;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_zen_withdrawal_above_the_vault_balance_is_refused_without_a_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    open_test_vault_with_zen(&mut traveler, 0, 0).await?;

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    assert_no_follow_up(&mut traveler).await;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_zen_withdrawal_without_an_open_vault_is_refused_without_a_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 1, None).await?;

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    assert_no_follow_up(&mut traveler).await;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_zen_deposit_into_a_locked_vault_is_accepted_without_a_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = open_fee_test_vault(address, &pool, true).await?;

    deposit_fifty_zen(&mut traveler).await?;
    assert_no_follow_up(&mut traveler).await;
    assert_eq!(test_vault_balances(&pool).await?, (50, 50));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_zen_withdrawal_fee_notice_quotes_the_fee_at_the_players_level(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query("UPDATE characters SET level = 10 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    create_test_vault(&pool, 1, None).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    open_test_vault_with_zen(&mut traveler, 1, 0).await?;

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    expect_notice(&mut traveler, "Usted necesita 4 zen para retirar items del bault").await?;
    assert_no_follow_up(&mut traveler).await;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn vault_pin_actions_unlock_and_set_pin_with_verified_personal_code(pool: PgPool) -> TestResult<()> {
    let mut config = example()?;
    super::delay_resource_updates(&mut config);
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    expect_vault_open(&mut traveler, 0).await?;

    send(
        &mut traveler,
        VaultPinAction {
            action: 0,
            pin: 1234,
            personal_code: vec![0; 10],
        }
        .write()?,
    )
    .await;
    assert_pin_reply(&mut traveler, 0).await?;
    send(
        &mut traveler,
        VaultPinAction {
            action: 1,
            pin: 4321,
            personal_code: b"7654321\0\0\0".to_vec(),
        }
        .write()?,
    )
    .await;
    assert_pin_reply(&mut traveler, 0x0d).await?;
    send(
        &mut traveler,
        VaultPinAction {
            action: 1,
            pin: 4321,
            personal_code: b"1234567\0\0\0".to_vec(),
        }
        .write()?,
    )
    .await;
    assert_pin_reply(&mut traveler, 0x0c).await?;
    let pin: Option<i16> = sqlx::query_scalar("SELECT pin FROM vaults JOIN accounts ON accounts.id = vaults.account_id WHERE accounts.login_name = 'Player' AND position = 0")
        .fetch_one(&pool)
        .await?;
    assert_eq!(pin, Some(4321));
    send(
        &mut traveler,
        VaultPinAction {
            action: 2,
            pin: 0,
            personal_code: b"1234567\0\0\0".to_vec(),
        }
        .write()?,
    )
    .await;
    assert_pin_reply(&mut traveler, 0).await?;
    let pin: Option<i16> = sqlx::query_scalar("SELECT pin FROM vaults JOIN accounts ON accounts.id = vaults.account_id WHERE accounts.login_name = 'Player' AND position = 0")
        .fetch_one(&pool)
        .await?;
    assert_eq!(pin, None);

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn assert_pin_reply(client: &mut Wire, result: u8) -> TestResult<()> {
    let packet = receive_stage(client, "vault PIN action").await;
    let reply =
        protocol::profiles::custom_1_02_09::game::VaultPinResult::read(&packet)?.ok_or("expected vault PIN result")?;
    assert_eq!(reply.result, result);
    Ok(())
}

#[sqlx::test]
async fn vault_item_withdrawal_keeps_the_uuid_validates_layout_and_charges_the_fee(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    let (account_id, character_id): (i64, i64) = sqlx::query_as(
        "SELECT accounts.id, characters.id FROM accounts JOIN characters ON characters.account_id = accounts.id WHERE accounts.login_name = 'Player' AND characters.name = 'Knight'",
    )
    .fetch_one(&pool)
    .await?;
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, level = 10 WHERE id = $1")
        .bind(character_id)
        .execute(&pool)
        .await?;
    let vault_id: i64 =
        sqlx::query_scalar("INSERT INTO vaults (account_id, position, zen) VALUES ($1, 0, 100) RETURNING id")
            .bind(account_id)
            .fetch_one(&pool)
            .await?;
    let item_id: String = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability, vault_id) VALUES (NULL, 'vault', 0, 'small_axe', 0, 18, $1) RETURNING id::text",
    )
    .bind(vault_id)
    .fetch_one(&pool)
    .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(&mut traveler, "vault window").await);
    let contents = receive_stage(&mut traveler, "vault contents").await;
    assert_eq!(contents.code(), 0x31);
    assert_eq!(contents.as_bytes()[5], 1);
    assert_eq!(contents.as_bytes()[6], 0);
    let item_bytes = contents.as_bytes()[7..14].to_vec();
    assert_vault_zen_state(&receive_stage(&mut traveler, "vault balances").await, 1, 100, 0)?;
    assert_vault_pin(&receive_stage(&mut traveler, "vault PIN state").await, 0);

    send(
        &mut traveler,
        MoveItem {
            source_container: 2,
            source_slot: 0,
            item: item_bytes.clone(),
            target_container: 0,
            target_slot: 12,
        }
        .write()?,
    )
    .await;
    let moved = receive_stage(&mut traveler, "vault item move").await;
    let moved = MoveItemResult::read(&moved)?.ok_or("expected item move result")?;
    assert_eq!(moved.result, 0);
    assert_eq!(moved.slot, 12);
    assert_eq!(moved.item, item_bytes);
    assert_zen_reply(&mut traveler, 1, 96, 0).await?;
    let item: (String, Option<i64>, Option<i16>, Option<i64>, i32) =
        sqlx::query_as("SELECT id::text, character_id, slot, vault_id, durability FROM items WHERE id = $1::uuid")
            .bind(&item_id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(item, (item_id.clone(), Some(character_id), Some(0), None, 18));

    send(
        &mut traveler,
        MoveItem {
            source_container: 0,
            source_slot: 12,
            item: item_bytes.clone(),
            target_container: 2,
            target_slot: 1,
        }
        .write()?,
    )
    .await;
    let deposited = MoveItemResult::read(&receive_stage(&mut traveler, "vault item deposit").await)?
        .ok_or("expected vault item deposit result")?;
    assert_eq!(
        (deposited.result, deposited.slot, deposited.item),
        (2, 1, item_bytes.clone())
    );
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());
    let item: (Option<i64>, Option<i16>, Option<i64>, i32) =
        sqlx::query_as("SELECT character_id, slot, vault_id, durability FROM items WHERE id = $1::uuid")
            .bind(&item_id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(item, (None, Some(1), Some(vault_id), 18));

    send(
        &mut traveler,
        MoveItem {
            source_container: 2,
            source_slot: 1,
            item: item_bytes.clone(),
            target_container: 2,
            target_slot: 2,
        }
        .write()?,
    )
    .await;
    let reposition = MoveItemResult::read(&receive_stage(&mut traveler, "unsupported vault reposition").await)?
        .ok_or("expected item move result")?;
    assert_eq!((reposition.result, reposition.slot), (0xff, 0));
    assert!(reposition.item.iter().all(|byte| *byte == 0));
    assert!(timeout(Duration::from_millis(150), traveler.next()).await.is_err());
    let item: (Option<i64>, Option<i16>, Option<i64>, i32) =
        sqlx::query_as("SELECT character_id, slot, vault_id, durability FROM items WHERE id = $1::uuid")
            .bind(&item_id)
            .fetch_one(&pool)
            .await?;
    assert_eq!(item, (None, Some(1), Some(vault_id), 18));

    send(
        &mut traveler,
        VaultPinAction {
            action: 1,
            pin: 4321,
            personal_code: b"1234567\0\0\0".to_vec(),
        }
        .write()?,
    )
    .await;
    assert_pin_reply(&mut traveler, 0x0c).await?;
    send(
        &mut traveler,
        MoveItem {
            source_container: 2,
            source_slot: 1,
            item: item_bytes.clone(),
            target_container: 0,
            target_slot: 13,
        }
        .write()?,
    )
    .await;
    let withdrawn_again = MoveItemResult::read(&receive_stage(&mut traveler, "vault item move with PIN").await)?
        .ok_or("expected item move result")?;
    assert_eq!((withdrawn_again.result, withdrawn_again.slot), (0, 13));
    assert_eq!(withdrawn_again.item, item_bytes);
    assert_zen_reply(&mut traveler, 1, 72, 0).await?;
    let vault_state: (i64, Option<i16>) = sqlx::query_as("SELECT zen, pin FROM vaults WHERE id = $1")
        .bind(vault_id)
        .fetch_one(&pool)
        .await?;
    assert_eq!(vault_state, (72, Some(4321)));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn pin_locked_vault_shows_items_and_blocks_withdrawal_until_unlocked(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    prepare_fee_test_balance(&pool, true).await?;
    sqlx::query(
        "INSERT INTO items (location, slot, definition, level, durability, vault_id)
         SELECT 'vault', 0, 'small_axe', 0, 18, vaults.id
         FROM vaults JOIN accounts ON accounts.id = vaults.account_id
         WHERE accounts.login_name = 'Player' AND vaults.position = 0",
    )
    .execute(&pool)
    .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(&mut traveler, "locked vault window").await);
    let contents = receive_stage(&mut traveler, "locked vault contents").await;
    assert_eq!(contents.code(), 0x31);
    assert_eq!(&contents.as_bytes()[5..7], &[1, 0]);
    let item = contents.as_bytes()[7..14].to_vec();
    assert_vault_zen_state(&receive_stage(&mut traveler, "locked vault balances").await, 1, 0, 100)?;
    assert_vault_pin(&receive_stage(&mut traveler, "locked vault PIN state").await, 1);

    let withdrawal = MoveItem {
        source_container: 2,
        source_slot: 0,
        item: item.clone(),
        target_container: 0,
        target_slot: 12,
    }
    .write()?;
    send(&mut traveler, withdrawal.clone()).await;
    let rejected = MoveItemResult::read(&receive_stage(&mut traveler, "locked vault withdrawal").await)?
        .ok_or("expected an item move result")?;
    assert_eq!(rejected.result, 0xff);
    expect_notice(&mut traveler, "WareHouse").await?;

    let unlock = VaultPinAction {
        action: 0,
        pin: 4321,
        personal_code: vec![0; 10],
    };
    send(&mut traveler, unlock.write()?).await;
    assert_pin_reply(&mut traveler, 0x0c).await?;
    send(&mut traveler, withdrawal).await;
    let moved = MoveItemResult::read(&receive_stage(&mut traveler, "unlocked vault withdrawal").await)?
        .ok_or("expected an item move result")?;
    assert_eq!((moved.result, moved.slot, moved.item), (0, 12, item));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_vault_does_not_reopen_while_the_carried_balance_is_undetermined(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    let open = Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?;

    server.presence.set_inventory_pending_for_test(true).await;
    send(&mut traveler, open.clone()).await;
    assert_no_follow_up(&mut traveler).await;

    server.presence.set_inventory_pending_for_test(false).await;
    send(&mut traveler, open).await;
    expect_vault_open(&mut traveler, 0).await?;

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_item_move_is_refused_while_a_background_write_holds_the_inventory(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await?;
    let packets = select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    let inventory = Inventory::read(&packets[1])?.ok_or("expected the character inventory")?;
    let item = inventory
        .items
        .into_iter()
        .find(|item| item.slot == 12)
        .ok_or("expected the axe")?;
    let request = MoveItem {
        source_container: 0,
        source_slot: 12,
        item: item.item,
        target_container: 0,
        target_slot: 13,
    }
    .write()?;

    let held = server.presence.active_inventory_for_test().await.hold().await;
    send(&mut traveler, request.clone()).await;
    let refused = MoveItemResult::read(&receive_stage(&mut traveler, "move while held").await)?
        .ok_or("expected item move result")?;
    assert_eq!(refused.result, 0xff);

    drop(held);
    send(&mut traveler, request).await;
    let moved = MoveItemResult::read(&receive_stage(&mut traveler, "move once free").await)?
        .ok_or("expected item move result")?;
    assert_eq!((moved.result, moved.slot), (0, 13));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn command(client: &mut Wire, text: &str) -> TestResult<()> {
    let mut body = KNIGHT.to_vec();
    body.extend_from_slice(text.as_bytes());
    body.push(0);
    send(client, Packet::short(0x00, &body)?).await;
    Ok(())
}

async fn expect_notice(client: &mut Wire, expected: &str) -> TestResult<()> {
    let packet = receive_stage(client, expected).await;
    let notice = Notice::read(&packet, protocol::TextEncoding::Ascii)?.ok_or("expected a notice")?;
    assert_eq!(notice.text, expected);
    Ok(())
}

async fn assert_no_follow_up(client: &mut Wire) {
    if let Ok(response) = timeout(Duration::from_millis(150), client.next()).await {
        panic!("expected no follow-up packet, got {response:?}");
    }
}

async fn receive_npc_view_if_present(client: &mut Wire) {
    if let Ok(Ok(Some(packet))) = timeout(Duration::from_millis(100), client.next()).await
        && packet.code() != 0x13
    {
        panic!("unexpected packet before the vault interaction: {packet:?}");
    }
}

pub(super) async fn expect_vault_open(client: &mut Wire, pin_result: u8) -> TestResult<()> {
    assert_vault_window(&receive_stage(client, "vault window").await);
    assert_empty_vault(&receive_stage(client, "vault contents").await);
    assert_vault_zen(&receive_stage(client, "vault balances").await)?;
    assert_vault_pin(&receive_stage(client, "vault PIN state").await, pin_result);
    Ok(())
}

async fn prepare_test_vault_balance(
    client: &mut Wire,
    pool: &PgPool,
    vault_zen: i64,
    pin: Option<i16>,
) -> TestResult<i64> {
    create_knight_for_test_vault(client, pool).await?;
    let vault_id = create_test_vault(pool, vault_zen, pin).await?;
    enter_knight_at_test_vault(client).await?;
    Ok(vault_id)
}

async fn create_knight_for_test_vault(client: &mut Wire, pool: &PgPool) -> TestResult<()> {
    send(client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, level = 1, zen = 0 WHERE name = 'Knight'")
        .execute(pool)
        .await?;
    Ok(())
}

async fn create_test_vault(pool: &PgPool, vault_zen: i64, pin: Option<i16>) -> TestResult<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO vaults (account_id, position, zen, pin) SELECT id, 0, $1, $2 FROM accounts WHERE login_name = 'Player' RETURNING id",
    )
    .bind(vault_zen)
    .bind(pin)
    .fetch_one(pool)
    .await?)
}

async fn enter_knight_at_test_vault(client: &mut Wire) -> TestResult<()> {
    select_knight(client).await?;
    receive_npc_view_if_present(client).await;
    Ok(())
}

async fn test_vault_balances(pool: &PgPool) -> TestResult<(i64, i64)> {
    Ok(sqlx::query_as(
        "SELECT vaults.zen, characters.zen FROM vaults JOIN characters ON characters.account_id = vaults.account_id WHERE vaults.position = 0 AND characters.name = 'Knight'",
    )
    .fetch_one(pool)
    .await?)
}

async fn put_small_axe_in_vault(pool: &PgPool, vault_id: i64) -> TestResult<String> {
    let item_id = sqlx::query_scalar(
        "INSERT INTO items (character_id, location, slot, definition, level, durability, vault_id) VALUES (NULL, 'vault', 0, 'small_axe', 0, 18, $1) RETURNING id::text",
    )
    .bind(vault_id)
    .fetch_one(pool)
    .await?;
    Ok(item_id)
}

async fn assert_item_still_in_vault(pool: &PgPool, item_id: &str, vault_id: i64) -> TestResult<()> {
    let location: (String, Option<i64>, Option<i16>) =
        sqlx::query_as("SELECT location::text, vault_id, slot FROM items WHERE id = $1::uuid")
            .bind(item_id)
            .fetch_one(pool)
            .await?;
    assert_eq!(location, ("vault".to_owned(), Some(vault_id), Some(0)));
    Ok(())
}

async fn open_test_vault_with_zen(client: &mut Wire, vault_zen: u32, pin_result: u8) -> TestResult<Packet> {
    open_test_vault_with_balances(client, vault_zen, 0, pin_result).await
}

async fn open_test_vault_with_balances(
    client: &mut Wire,
    vault_zen: u32,
    carried_zen: u32,
    pin_result: u8,
) -> TestResult<Packet> {
    send(client, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(client, "vault window").await);
    let contents = receive_stage(client, "vault contents").await;
    assert_eq!(contents.code(), 0x31);
    assert_vault_zen_state(
        &receive_stage(client, "vault balances").await,
        1,
        vault_zen,
        carried_zen,
    )?;
    assert_vault_pin(&receive_stage(client, "vault PIN state").await, pin_result);
    Ok(contents)
}

async fn assert_no_vault_receipt(pool: &PgPool) -> TestResult<()> {
    assert_eq!(vault_receipt_count(pool).await?, 0);
    Ok(())
}

async fn vault_receipt_count(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'vault'")
        .fetch_one(pool)
        .await
}

async fn assert_zen_reply(client: &mut Wire, result: u8, vault: u32, carried: u32) -> TestResult<()> {
    let packet = receive_stage(client, "vault Zen operation").await;
    assert_eq!(packet.kind(), Kind::C1);
    let reply = VaultZenResult::read(&packet)?.ok_or("expected a vault Zen reply")?;
    assert_eq!(
        (reply.result, reply.vault_zen, reply.character_zen),
        (result, vault, carried)
    );
    Ok(())
}

async fn receive_stage(client: &mut Wire, stage: &str) -> Packet {
    match timeout(WAIT, client.next()).await {
        Ok(Ok(Some(packet))) => packet,
        response => panic!("expected packet for {stage}, got {response:?}"),
    }
}

fn assert_vault_window(packet: &Packet) {
    assert_eq!(packet.as_bytes(), [0xc3, 8, 0x30, 2, 0, 0, 0, 0]);
}

fn assert_empty_vault(packet: &Packet) {
    assert_eq!(packet.as_bytes(), [0xc2, 0, 6, 0x31, 0, 0]);
}

fn assert_vault_zen(packet: &Packet) -> TestResult<()> {
    assert_vault_zen_state(packet, 1, 0, 0)
}

fn assert_vault_zen_state(packet: &Packet, result: u8, vault: u32, carried: u32) -> TestResult<()> {
    assert_eq!(packet.kind(), Kind::C1);
    assert_eq!(packet.code(), 0x81);
    assert_eq!(packet.as_bytes().len(), 12);
    assert_eq!(packet.as_bytes()[3], result);
    assert_eq!(u32::from_le_bytes(packet.as_bytes()[4..8].try_into()?), vault);
    assert_eq!(u32::from_le_bytes(packet.as_bytes()[8..12].try_into()?), carried);
    Ok(())
}

fn assert_vault_pin(packet: &Packet, result: u8) {
    assert_eq!(packet.as_bytes(), [0xc3, 4, 0x83, result]);
}

async fn selected_position(pool: &PgPool) -> Result<i16, sqlx::Error> {
    sqlx::query_scalar("SELECT selected_vault_position FROM accounts WHERE login_name = 'Player'")
        .fetch_one(pool)
        .await
}

async fn vault_count(pool: &PgPool) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT count(*) FROM vaults JOIN accounts ON accounts.id = vaults.account_id WHERE accounts.login_name = 'Player'",
    )
    .fetch_one(pool)
    .await
}

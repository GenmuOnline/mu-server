use protocol::profiles::custom_1_02_09::game::{MoveItem, MoveItemResult, VaultZenResult};
use protocol::profiles::custom_1_02_09::game::{Notice, VaultPinAction};
use protocol::{Kind, Packet};
use sqlx::PgPool;
use tokio::time::{Duration, timeout};

use super::reentry::select_knight;
use super::wire::Wire;
use super::{WAIT, example, login, receive, send, start, start_with_config};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

const KNIGHT: &[u8; 10] = b"Knight\0\0\0\0";
const WITHDRAW_ONE_ZEN: &[u8; 8] = &[0xc1, 0x08, 0x81, 0x09, 0xb4, 0x06, 0x99, 0xea];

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
async fn zen_deposits_and_withdrawals_use_the_selected_vault_and_charge_the_observed_fee(
    pool: PgPool,
) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    send(&mut traveler, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut traveler).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145, zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(&mut traveler, "vault window").await);
    assert_empty_vault(&receive_stage(&mut traveler, "vault contents").await);
    assert_vault_zen_state(&receive_stage(&mut traveler, "vault balances").await, 1, 0, 100)?;
    assert_vault_pin(&receive_stage(&mut traveler, "vault PIN state").await, 0);

    traveler
        .write(&[0xc1, 0x08, 0x81, 0x08, 0x86, 0x34, 0xab, 0xd8])
        .await?;
    assert_zen_reply(&mut traveler, 1, 50, 50).await?;
    traveler
        .write(&[0xc1, 0x08, 0x81, 0x09, 0xa1, 0x13, 0x8c, 0xff])
        .await?;
    assert_zen_reply(&mut traveler, 1, 30, 69).await?;
    let balances: (i64, i64) = sqlx::query_as(
        "SELECT vaults.zen, characters.zen FROM vaults JOIN accounts ON accounts.id = vaults.account_id JOIN characters ON characters.account_id = accounts.id WHERE accounts.login_name = 'Player' AND vaults.position = 0 AND characters.name = 'Knight'",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(balances, (30, 69));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_unpayable_zen_withdrawal_fee_is_refused_with_the_original_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    prepare_test_vault_balance(&mut traveler, &pool, 1, None).await?;
    assert_empty_vault(&open_test_vault_with_zen(&mut traveler, 1, 0).await?);

    traveler.write(WITHDRAW_ONE_ZEN).await?;
    assert_zen_reply(&mut traveler, 0, 0, 0).await?;
    expect_notice(&mut traveler, "Usted necesita 1 zen para retirar items del bault").await?;
    assert_no_follow_up(&mut traveler).await;

    assert_eq!(test_vault_balances(&pool).await?, (1, 0));
    assert_no_vault_receipt(&pool).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_unpayable_item_withdrawal_fee_is_refused_with_the_original_notice(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut traveler = login(address, "Player", 1).await;
    let vault_id = prepare_test_vault_balance(&mut traveler, &pool, 0, None).await?;
    let item_id = put_small_axe_in_vault(&pool, vault_id).await?;
    let contents = open_test_vault_with_zen(&mut traveler, 0, 0).await?;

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
    expect_notice(&mut traveler, "Usted necesita 1 zen para retirar items del bault").await?;
    assert_no_follow_up(&mut traveler).await;

    assert_item_still_in_vault(&pool, &item_id, vault_id).await?;
    assert_no_vault_receipt(&pool).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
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
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await?;
    create_test_vault(&pool, 0, Some(4321)).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(&mut traveler, "vault window").await);
    assert_empty_vault(&receive_stage(&mut traveler, "vault contents").await);
    assert_vault_zen_state(&receive_stage(&mut traveler, "vault balances").await, 1, 0, 100)?;
    assert_vault_pin(&receive_stage(&mut traveler, "vault PIN state").await, 1);

    traveler
        .write(&[0xc1, 0x08, 0x81, 0x08, 0x86, 0x34, 0xab, 0xd8])
        .await?;
    assert_zen_reply(&mut traveler, 1, 50, 50).await?;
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
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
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

async fn expect_vault_open(client: &mut Wire, pin_result: u8) -> TestResult<()> {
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
    send(client, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(client, "vault window").await);
    let contents = receive_stage(client, "vault contents").await;
    assert_eq!(contents.code(), 0x31);
    assert_vault_zen_state(&receive_stage(client, "vault balances").await, 1, vault_zen, 0)?;
    assert_vault_pin(&receive_stage(client, "vault PIN state").await, pin_result);
    Ok(contents)
}

async fn assert_no_vault_receipt(pool: &PgPool) -> TestResult<()> {
    let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'vault'")
        .fetch_one(pool)
        .await?;
    assert_eq!(receipts, 0);
    Ok(())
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

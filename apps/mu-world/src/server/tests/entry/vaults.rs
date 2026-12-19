use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::Notice;
use sqlx::PgPool;
use tokio::time::{Duration, timeout};

use super::reentry::select_knight;
use super::wire::Wire;
use super::{WAIT, example, login, receive, send, start, start_with_config};

type TestResult<T> = Result<T, Box<dyn std::error::Error>>;

const KNIGHT: &[u8; 10] = b"Knight\0\0\0\0";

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
    sqlx::query("DROP TABLE vaults").execute(&pool).await?;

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

async fn receive_stage(client: &mut Wire, stage: &str) -> Packet {
    match timeout(WAIT, client.next()).await {
        Ok(Ok(Some(packet))) => packet,
        _ => panic!("expected packet for {stage}"),
    }
}

fn assert_vault_window(packet: &Packet) {
    assert_eq!(packet.as_bytes(), [0xc3, 8, 0x30, 2, 0, 0, 0, 0]);
}

fn assert_empty_vault(packet: &Packet) {
    assert_eq!(packet.as_bytes(), [0xc2, 0, 6, 0x31, 0, 0]);
}

fn assert_vault_zen(packet: &Packet) -> TestResult<()> {
    assert_eq!(packet.code(), 0x81);
    assert_eq!(packet.as_bytes().len(), 12);
    assert_eq!(u32::from_le_bytes(packet.as_bytes()[4..8].try_into()?), 0);
    assert_eq!(u32::from_le_bytes(packet.as_bytes()[8..12].try_into()?), 0);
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

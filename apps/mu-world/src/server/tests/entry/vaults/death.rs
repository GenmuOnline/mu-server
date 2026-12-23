//! Vault deposits that PostgreSQL confirms after the depositor has already fallen.

use super::*;

/// Held by the test so that a vault write is checked but cannot commit yet.
const RECEIPT_GATE: i64 = 7_340_001;
const CARRIED_AFTER_CHARGE: i64 = 9_900;

#[sqlx::test]
async fn a_zen_deposit_confirmed_after_a_death_does_not_block_its_charge(pool: PgPool) -> TestResult<()> {
    // 50 leave with the deposit; hero takes 1 % of the 10 000 that stay.
    let (server, simulation, mut traveler) = enter_vault_carrying(&pool, 10_050).await?;
    open_test_vault_with_balances(&mut traveler, 0, 10_050, 0).await?;
    die_before_the_commit(&server, &pool, &mut traveler, DEPOSIT_FIFTY_ZEN).await?;

    wait_for_balances(&pool, (50, CARRIED_AFTER_CHARGE)).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_item_deposit_confirmed_after_a_death_does_not_block_its_charge(pool: PgPool) -> TestResult<()> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, quick_retries()?).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, &pool).await?;
    create_test_vault(&pool, 0, None).await?;
    sqlx::query(
        "INSERT INTO items (character_id, location, slot, definition, level, durability)
         SELECT id, 'inventory', 0, 'small_axe', 0, 18 FROM characters WHERE name = 'Knight'",
    )
    .execute(&pool)
    .await?;
    qualify_for_a_charge(&pool, 10_000).await?;
    let packets = select_knight(&mut traveler).await?;
    receive_npc_view_if_present(&mut traveler).await;
    let inventory = Inventory::read(&packets[1])?.ok_or("expected the character inventory")?;
    let axe = inventory
        .items
        .into_iter()
        .find(|item| item.slot == 12)
        .ok_or("expected the axe")?;
    send(&mut traveler, Packet::encrypted_short(0x30, &2_u16.to_be_bytes())?).await;
    assert_vault_window(&receive_stage(&mut traveler, "vault window").await);
    for stage in ["vault contents", "vault balances", "vault PIN state"] {
        receive_stage(&mut traveler, stage).await;
    }
    let deposit = MoveItem {
        source_container: 0,
        source_slot: 12,
        item: axe.item,
        target_container: 2,
        target_slot: 0,
    }
    .write()?;
    let deposit = traveler.encode(deposit)?;

    die_before_the_commit(&server, &pool, &mut traveler, deposit.as_bytes()).await?;

    wait_for_balances(&pool, (0, CARRIED_AFTER_CHARGE)).await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_respawn_reads_no_balance_while_a_movement_is_unresolved(pool: PgPool) -> TestResult<()> {
    let (server, simulation, traveler) = enter_vault_carrying(&pool, 10_000).await?;
    // The entry is published by the world; wait until the connection owns it.
    timeout(WAIT, async {
        while server.presence.trade_connection_for_test("Knight").await.is_none() {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    assert_eq!(server.presence.death_balance_for_test().await, Some(10_000));

    server.presence.set_inventory_pending_for_test(true).await;
    assert_eq!(server.presence.death_balance_for_test().await, None);
    server.presence.set_inventory_pending_for_test(false).await;

    // A pending drop moves an item, never Zen: it must not keep a fallen character down.
    assert!(server.presence.set_ground_pending_for_test("Knight", true).await);
    assert_eq!(server.presence.death_balance_for_test().await, Some(10_000));
    assert!(server.presence.set_ground_pending_for_test("Knight", false).await);
    assert_eq!(server.presence.death_balance_for_test().await, Some(10_000));

    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn the_zen_a_death_takes_cannot_be_deposited_while_its_charge_is_unwritten(pool: PgPool) -> TestResult<()> {
    let (server, simulation, mut traveler) = enter_vault_carrying(&pool, 10_000).await?;
    open_test_vault_with_balances(&mut traveler, 0, 10_000, 0).await?;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("expected the Knight")?;
    // Only the charge writes a receipt here, and it cannot commit while the gate is held.
    sqlx::raw_sql(
        "CREATE FUNCTION hold_receipt() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_advisory_xact_lock_shared(7340001);
             RETURN NEW;
         END;
         $$;
         CREATE CONSTRAINT TRIGGER hold_receipt AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW EXECUTE FUNCTION hold_receipt();",
    )
    .execute(&pool)
    .await?;
    let mut gate = pool.begin().await?;
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock($1)")
        .bind(RECEIPT_GATE)
        .fetch_one(&mut *gate)
        .await?;
    server.presence.kill_for_test(player).await?;
    wait_until_blocked_by(&pool, blocker).await?;

    assert_eq!(server.presence.death_balance_for_test().await, None);
    traveler.write(DEPOSIT_FIFTY_ZEN).await?;
    loop {
        let packet = receive_stage(&mut traveler, "refused deposit").await;
        if packet.code() == 0x81 {
            let reply = VaultZenResult::read(&packet)?.ok_or("expected a vault Zen reply")?;
            assert_eq!(reply.result, 0);
            break;
        }
    }
    gate.commit().await?;

    wait_for_balances(&pool, (0, CARRIED_AFTER_CHARGE)).await?;
    timeout(WAIT, async {
        while server.presence.death_balance_for_test().await != Some(9_900) {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    drop(traveler);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wait_until_blocked_by(pool: &PgPool, blocker: i32) -> TestResult<()> {
    timeout(WAIT, async {
        loop {
            let waiting: i64 =
                sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))")
                    .bind(blocker)
                    .fetch_one(pool)
                    .await?;
            if waiting > 0 {
                return Ok::<_, sqlx::Error>(());
            }
            tokio::task::yield_now().await;
        }
    })
    .await??;
    Ok(())
}

/// A pending charge is retried every renewal, so the test does not wait for the default one.
fn quick_retries() -> TestResult<Config> {
    let mut config = example()?;
    config.registry.renew_seconds = 1.try_into()?;
    Ok(config)
}

async fn qualify_for_a_charge(pool: &PgPool, carried: i64) -> TestResult<()> {
    sqlx::query("UPDATE characters SET level = 50, zen = $1 WHERE name = 'Knight'")
        .bind(carried)
        .execute(pool)
        .await?;
    Ok(())
}

async fn enter_vault_carrying(
    pool: &PgPool,
    carried: i64,
) -> TestResult<(super::super::Server, super::super::Simulation, Wire)> {
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, quick_retries()?).await?;
    let mut traveler = login(address, "Player", 1).await;
    create_knight_for_test_vault(&mut traveler, pool).await?;
    create_test_vault(pool, 0, None).await?;
    qualify_for_a_charge(pool, carried).await?;
    enter_knight_at_test_vault(&mut traveler).await?;
    Ok((server, simulation, traveler))
}

/// Sends `deposit`, kills the character once the write is checked, and only then lets it commit.
async fn die_before_the_commit(
    server: &super::super::Server,
    pool: &PgPool,
    traveler: &mut Wire,
    deposit: &[u8],
) -> TestResult<()> {
    // Read before the request holds the connection's own lock.
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("expected the Knight")?;
    sqlx::raw_sql(
        "CREATE FUNCTION hold_vault_receipt() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
             PERFORM pg_advisory_xact_lock_shared(7340001);
             RETURN NEW;
         END;
         $$;
         CREATE CONSTRAINT TRIGGER hold_vault_receipt AFTER INSERT ON applied_operations
             DEFERRABLE INITIALLY DEFERRED
             FOR EACH ROW WHEN (NEW.kind = 'vault') EXECUTE FUNCTION hold_vault_receipt();",
    )
    .execute(pool)
    .await?;
    let mut gate = pool.begin().await?;
    let blocker: i32 = sqlx::query_scalar("SELECT pg_backend_pid() FROM pg_advisory_xact_lock($1)")
        .bind(RECEIPT_GATE)
        .fetch_one(&mut *gate)
        .await?;

    traveler.write(deposit).await?;
    wait_until_blocked_by(pool, blocker).await?;
    server.presence.kill_for_test(player).await?;
    gate.commit().await?;
    Ok(())
}

async fn wait_for_balances(pool: &PgPool, expected: (i64, i64)) -> TestResult<()> {
    let mut latest = test_vault_balances(pool).await?;
    let reached = timeout(WAIT, async {
        while latest != expected {
            tokio::time::sleep(Duration::from_millis(50)).await;
            latest = test_vault_balances(pool).await?;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })
    .await;
    match reached {
        Ok(result) => result,
        Err(_) => Err(format!("vault and carried Zen stayed at {latest:?}, expected {expected:?}").into()),
    }
}

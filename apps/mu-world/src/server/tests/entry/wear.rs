use std::net::SocketAddr;

use protocol::Packet;
use sqlx::PgPool;
use tokio::time::timeout;

use super::reentry::{back_to_the_selection, expect_lumen, select_knight};
use super::wire::Wire;
use super::{WAIT, example, login, receive, send, start, start_with_config};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const REFUSED: [u8; 8] = [0xc1, 8, 0x34, 0, 0, 0, 0, 0];
const ZEN: i64 = 1_000_000;

#[sqlx::test]
async fn a_fallen_character_cannot_spend_on_self_repair(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = armed(&pool, address).await?;
    let death = server.presence.active_death_for_test().await;
    let charges = death.hold_charges_for_test().await;
    death.die_for_test();

    assert_eq!(self_repair(&mut client).await?.as_bytes(), REFUSED);
    assert_eq!(stored(&pool).await?, (ZEN, 12));

    drop(charges);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_repair_is_refused_while_another_writer_holds_the_inventory(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let mut client = armed(&pool, address).await?;
    let inventory = server.presence.active_inventory_for_test().await;
    let held = inventory.hold().await;

    assert_eq!(self_repair(&mut client).await?.as_bytes(), REFUSED);
    assert_eq!(stored(&pool).await?, (ZEN, 12));

    drop(held);
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn a_death_charge_does_not_take_twice_the_wear_of_a_save_that_lost_its_answer(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let client = armed(&pool, address).await?;
    server.presence.set_live_zen_for_test(1_000_000).await;
    server.presence.wear_weapon_for_test().await;
    // The row already holds the unit, but this session never heard so.
    set_durability(&pool, 11).await?;

    server.presence.active_death_for_test().await.die_for_test();
    timeout(WAIT, async {
        while stored(&pool).await?.0 == ZEN {
            tokio::task::yield_now().await;
        }
        Ok::<_, sqlx::Error>(())
    })
    .await??;
    let inventory = server.presence.active_inventory_for_test().await;
    drop(inventory.hold().await);
    assert_eq!(server.presence.weapon_durability_for_test().await, 11);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn wear_refused_for_a_rotated_token_is_saved_under_the_current_one(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let client = armed(&pool, address).await?;
    server.presence.wear_weapon_for_test().await;
    sqlx::raw_sql(
        "CREATE TABLE current_token AS SELECT token FROM account_sessions;
         UPDATE account_sessions SET token = gen_random_uuid();",
    )
    .execute(&pool)
    .await?;
    assert!(!server.presence.flush_active_wear_for_test().await);
    assert_eq!(stored(&pool).await?.1, 12);

    sqlx::query("UPDATE account_sessions SET token = (SELECT token FROM current_token)")
        .execute(&pool)
        .await?;
    assert!(server.presence.flush_active_wear_for_test().await);
    assert_eq!(stored(&pool).await?.1, 11);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn wear_refused_for_changed_rows_is_saved_over_what_they_hold(pool: PgPool) -> TestResult {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await?;
    let client = armed(&pool, address).await?;
    server.presence.wear_weapon_for_test().await;
    set_durability(&pool, 15).await?;

    assert!(!server.presence.flush_active_wear_for_test().await);
    assert!(server.presence.flush_active_wear_for_test().await);
    assert_eq!(stored(&pool).await?.1, 14);

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn exiting_saves_a_unit_banked_during_an_inventory_write(pool: PgPool) -> TestResult {
    leave_with_banked_wear(&pool, false).await
}

#[sqlx::test]
async fn exiting_resolves_an_abandoned_inventory_mark_before_saving_banked_wear(pool: PgPool) -> TestResult {
    leave_with_banked_wear(&pool, true).await
}

#[sqlx::test]
async fn banked_exit_wear_persists_once_after_an_uncertain_reservation_clears(pool: PgPool) -> TestResult {
    let (server, simulation, mut client) = wear_exit_world(&pool).await?;
    freeze_exit_with_banked_wear(&server, &simulation, true).await?;
    assert!(server.presence.set_ground_pending_for_test("Knight", true).await);
    assert!(matches!(
        server.presence.settle_wear_exit_for_test(false).await,
        Err(storage::StorageError::Unavailable(_))
    ));
    let inventory = server.presence.active_inventory_for_test().await;
    {
        let state = inventory.state.lock().unwrap();
        assert!(state.pending.is_some());
        assert!(state.wear.has_banked());
    }
    assert_eq!(stored(&pool).await?, (ZEN, 12));

    assert!(server.presence.set_ground_pending_for_test("Knight", false).await);
    assert_returned_wear(&pool, &server, &mut client).await?;
    timeout(WAIT, back_to_the_selection(&mut client)).await??;
    assert_eq!(stored(&pool).await?, (ZEN, 11));
    let writes: i64 = sqlx::query_scalar("SELECT count(*) FROM applied_operations WHERE kind = 'inventory'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(writes, 1, "only one wear receipt");

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

#[sqlx::test]
async fn an_exit_blocked_by_an_inventory_id_conflict_can_give_up_its_death_debt(pool: PgPool) -> TestResult {
    let (server, simulation, client) = wear_exit_world(&pool).await?;
    freeze_exit_with_banked_wear(&server, &simulation, true).await?;
    let inventory = server.presence.active_inventory_for_test().await;
    let starter: sqlx::types::Uuid =
        sqlx::query_scalar("SELECT id FROM applied_operations WHERE kind = 'starter_items'")
            .fetch_one(&pool)
            .await?;
    let conflict = storage::OperationId::from_u128(starter.as_u128());
    inventory.state.lock().unwrap().pending.as_mut().unwrap().id = conflict;
    assert!(server.presence.owe_zen_for_test("Knight").await);

    assert!(matches!(
        server.presence.settle_wear_exit_for_test(false).await,
        Err(storage::StorageError::Unavailable(_))
    ));
    let death = server.presence.active_death_for_test().await;
    let ledger = death.hold_charges_for_test().await;
    assert!(matches!(
        timeout(WAIT, server.presence.settle_wear_exit_for_test(true)).await?,
        Err(storage::StorageError::Unavailable(_))
    ));
    drop(ledger);
    assert!(server.presence.settle_wear_exit_for_test(false).await?);
    {
        let state = inventory.state.lock().unwrap();
        assert_eq!(state.pending.as_ref().unwrap().id, conflict);
        assert!(state.wear.has_banked());
    }
    assert_eq!(stored(&pool).await?, (ZEN, 12));

    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn leave_with_banked_wear(pool: &PgPool, abandoned: bool) -> TestResult {
    let (server, simulation, mut client) = wear_exit_world(pool).await?;
    freeze_exit_with_banked_wear(&server, &simulation, abandoned).await?;
    assert_returned_wear(pool, &server, &mut client).await?;
    drop(client);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    Ok(())
}

async fn wear_exit_world(
    pool: &PgPool,
) -> Result<(super::Server, super::Simulation, Wire), Box<dyn std::error::Error>> {
    let mut config = example()?;
    config.presence.leave_seconds = 1.try_into()?;
    config.presence.save_interval_seconds = 3600.try_into()?;
    let (server, simulation, address, _) = start_with_config(pool.clone(), 65_536, config).await?;
    let client = armed(pool, address).await?;
    Ok((server, simulation, client))
}

async fn freeze_exit_with_banked_wear(
    server: &super::Server,
    simulation: &super::Simulation,
    abandoned: bool,
) -> TestResult {
    let inventory = server.presence.active_inventory_for_test().await;
    let (player, _, _) = server
        .presence
        .trade_connection_for_test("Knight")
        .await
        .ok_or("the knight is playing")?;
    let operation = if abandoned {
        Some(server.presence.trade_operation_id_for_test().await)
    } else {
        None
    };
    let write = inventory.hold().await;
    let held = bank_exit_wear(&inventory, operation)?;
    assert_eq!(server.presence.weapon_durability_for_test().await, 12);
    // Freeze the world before releasing the write so that only the final save can settle this unit.
    assert!(simulation.handle.stop_for_exit(player).await.is_some());
    drop(held);
    drop(write);

    Ok(())
}

async fn assert_returned_wear(pool: &PgPool, server: &super::Server, client: &mut Wire) -> TestResult {
    timeout(WAIT, back_to_the_selection(client)).await??;
    select_knight(client).await?;

    assert_eq!(stored(pool).await?.1, 11);
    assert_eq!(server.presence.weapon_durability_for_test().await, 11);
    Ok(())
}

fn bank_exit_wear(
    inventory: &crate::character_inventory::SharedInventory,
    operation: Option<storage::OperationId>,
) -> Result<crate::wear::Hold, &'static str> {
    let mut state = inventory.state.lock().map_err(|_| "inventory lock poisoned")?;
    let held = state.wear.hold();
    let item = &state.slots[&0];
    let (id, durability) = (item.id, item.instance.durability);
    state.pending = operation.map(|operation| storage::InventoryOperation {
        id: operation,
        changes: vec![storage::InventoryChange::Move(storage::ItemMove {
            id,
            from: storage::ItemPosition {
                character: inventory.character,
                slot: storage::ItemSlot::Equipment(0),
            },
            to: storage::ItemPosition {
                character: inventory.character,
                slot: storage::ItemSlot::Inventory(0),
            },
        })],
    });
    let limit = inventory.rules.as_ref().ok_or("wear rules")?.wear.normal_weapon_limit;
    state.wear.bank(id, durability, limit.saturating_add(1), limit);
    Ok(held)
}

/// A level 50 knight in the world with a damaged axe in hand.
async fn armed(pool: &PgPool, address: SocketAddr) -> Result<Wire, Box<dyn std::error::Error>> {
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10")?).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET level = 50, strength = 100, zen = $1 WHERE name = 'Knight'")
        .bind(ZEN)
        .execute(pool)
        .await?;
    // Creation already puts an axe in hand, so the test adjusts that one.
    let axe = sqlx::query(
        "UPDATE items SET level = 0, durability = 12
         WHERE location = 'equipment' AND slot = 0 AND definition = 'small_axe'
           AND character_id = (SELECT id FROM characters WHERE name = 'Knight')",
    )
    .execute(pool)
    .await?;
    assert_eq!(axe.rows_affected(), 1);
    select_knight(&mut client).await?;
    expect_lumen(&mut client).await;
    Ok(client)
}

async fn self_repair(client: &mut Wire) -> Result<Packet, protocol::PacketError> {
    send(client, Packet::encrypted_short(0x34, &[0, 1])?).await;
    loop {
        let packet = receive(client).await;
        if packet.code() == 0x34 {
            return Ok(packet);
        }
    }
}

async fn set_durability(pool: &PgPool, units: i32) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE items SET durability = $1")
        .bind(units)
        .execute(pool)
        .await?;
    Ok(())
}

/// Carried Zen and durability of the axe.
async fn stored(pool: &PgPool) -> Result<(i64, i32), sqlx::Error> {
    sqlx::query_as(
        "SELECT c.zen, i.durability::int4 FROM characters c JOIN items i ON i.character_id = c.id
         WHERE c.name = 'Knight'",
    )
    .fetch_one(pool)
    .await
}

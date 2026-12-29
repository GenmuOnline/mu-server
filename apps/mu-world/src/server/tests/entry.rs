use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use protocol::Packet;
use runtime::Stats;
use tokio::sync::{oneshot, watch};
use tokio::time::timeout;

use super::{Server, Services, announced_world, example};
use crate::registry::Presence;
use crate::session::GameServices;
use crate::simulation::Simulation;
use crate::world_thread::WorldHandle;

#[path = "../../../tests/shared/credentials.rs"]
pub(crate) mod credentials;
#[path = "../../../tests/shared/wire.rs"]
pub(crate) mod wire;

mod admission;
mod ammunition;
mod creation;
mod death;
mod death_drop;
mod death_receipts;
mod facing;
mod loot;
mod moves;
mod periodic;
mod reconcile;
pub(crate) mod reentry;
mod scrolls;
mod staff;
mod stat_points;
mod vaults;
mod wear;

const WAIT: Duration = Duration::from_secs(10);
// The town shop (key 1, class 251) and Lumen (key 7, class 255), seen together from around (116, 141).
const TOWN_VIEW: [u8; 37] = [
    0xc2, 0, 37, 0x13, 2, 0, 1, 0, 251, 0, 0, 0, 0, 116, 141, 116, 141, 0x30, 0, 0, 0, 0, 7, 0, 255, 0, 0, 0, 0, 123,
    133, 123, 133, 0x10, 0, 0, 0,
];

#[sqlx::test]
async fn ordinary_trade_invitation_can_be_declined_or_accepted_and_cancelled(pool: sqlx::PgPool) {
    let mut config = example().unwrap();
    config.world.max_players = 2.try_into().unwrap();
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry)
        .await
        .unwrap();
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET map_number = 0, position_x = 116, position_y = 141 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    reentry::select_knight(&mut first).await.unwrap();
    assert_eq!(receive(&mut first).await.as_bytes(), TOWN_VIEW);
    let mut second = login(address, "Other", 1).await;
    send(&mut second, Packet::short(0xf3, b"\x01Squire\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET map_number = 0, position_x = 119, position_y = 141 WHERE name = 'Squire'")
        .execute(&pool)
        .await
        .unwrap();
    send(&mut second, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut second).await.as_bytes()[3..5], &[0xf3, 0x10]);
    reentry::expect_no_skills(&mut second).await;
    assert_eq!(receive(&mut second).await.as_bytes(), TOWN_VIEW);
    let view = receive_code(&mut first, 0x12).await;
    let target = u16::from_be_bytes([view.as_bytes()[5] & 0x7f, view.as_bytes()[6]]);
    let (bob, connection, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    send(&mut first, Packet::encrypted_short(0x30, &[0, 1]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x30).await.as_bytes()[3], 0);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    assert!(
        timeout(Duration::from_millis(300), receive_code(&mut second, 0x36))
            .await
            .is_err()
    );
    send(&mut first, Packet::short(0x31, &[]).unwrap()).await;
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    assert!(
        timeout(Duration::from_millis(300), receive_code(&mut second, 0x36))
            .await
            .is_err()
    );
    let identity = crate::world_thread::ConnectionIdentity {
        player: bob,
        index: connection,
    };
    let destination = simulation.handle.online_target(identity, None).await.unwrap().unwrap();
    assert!(
        simulation
            .handle
            .relocate(destination, game::MapNumber(0), game::Cell { x: 118, y: 141 }, None)
            .await
            .unwrap()
    );
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    let invitation = receive_code(&mut second, 0x36).await;
    assert_eq!(&invitation.as_bytes()[3..9], b"Knight");
    send(&mut second, Packet::short(0x37, &[0]).unwrap()).await;
    let answer = receive_code(&mut first, 0x37).await;
    assert_eq!(answer.as_bytes()[3], 0);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    assert_eq!(&receive_code(&mut second, 0x36).await.as_bytes()[3..9], b"Knight");
    send(&mut second, Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x37).await.as_bytes()[3], 1);
    assert_eq!(receive_code(&mut second, 0x37).await.as_bytes()[3], 1);
    send(&mut first, Packet::short(0x18, &[3, 0x7a]).unwrap()).await;
    assert!(
        timeout(Duration::from_millis(300), receive_code(&mut second, 0x18))
            .await
            .is_err()
    );
    send(&mut second, Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x3d).await.as_bytes()[3], 0);
    assert_eq!(receive_code(&mut second, 0x3d).await.as_bytes()[3], 0);
    send(&mut first, Packet::short(0x18, &[3, 0x7a]).unwrap()).await;
    receive_code(&mut second, 0x18).await;
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    receive_code(&mut second, 0x36).await;
    simulation
        .handle
        .send(crate::world_thread::ToWorld::Time(Duration::from_secs(100)))
        .unwrap();
    assert_eq!(receive_code(&mut first, 0x3d).await.as_bytes()[3], 3);
    assert_eq!(receive_code(&mut second, 0x3d).await.as_bytes()[3], 3);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    receive_code(&mut second, 0x36).await;
    send(&mut second, Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x37).await.as_bytes()[3], 1);
    assert_eq!(receive_code(&mut second, 0x37).await.as_bytes()[3], 1);
    send(&mut first, Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x3d).await.as_bytes()[3], 0);
    assert_eq!(receive_code(&mut second, 0x3d).await.as_bytes()[3], 0);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    receive_code(&mut second, 0x36).await;
    drop(second);
    assert_eq!(receive_code(&mut first, 0x3d).await.as_bytes()[3], 0);
    let mut returned = login(address, "Other", 1).await;
    send(&mut returned, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut returned).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut returned).await.as_bytes()[3..5], &[0xf3, 0x10]);
    reentry::expect_no_skills(&mut returned).await;
    assert_eq!(receive(&mut returned).await.as_bytes(), TOWN_VIEW);
    let (_, reconnected, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    assert_ne!(reconnected, target);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    receive_code(&mut returned, 0x36).await;
    send(&mut returned, Packet::short(0x37, &[0]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x37).await.as_bytes()[3], 0);
    drop(returned);
    drop(first);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn receive_code(client: &mut wire::Wire, code: u8) -> Packet {
    loop {
        let packet = receive(client).await;
        if packet.code() == code {
            return packet;
        }
    }
}

#[sqlx::test]
async fn accepted_trade_reservation_releases_both_current_selections(pool: sqlx::PgPool) {
    let mut config = example().unwrap();
    config.world.max_players = 2.try_into().unwrap();
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry.clone())
        .await
        .unwrap();
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    sqlx::query("UPDATE characters SET zen = 100 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE items SET durability = 12 WHERE location = 'equipment' AND slot = 0
         AND character_id = (SELECT id FROM characters WHERE name = 'Knight')",
    )
    .execute(&pool)
    .await
    .unwrap();
    reentry::select_knight(&mut first).await.unwrap();
    reentry::expect_lumen(&mut first).await;
    let mut second = login(address, "Other", 1).await;
    send(&mut second, Packet::short(0xf3, b"\x01Squire\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    send(&mut second, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut second).await.as_bytes()[3..5], &[0xf3, 0x10]);
    reentry::expect_no_skills(&mut second).await;
    reentry::expect_lumen(&mut second).await;
    let (alice, a_index, a_outbox) = server.presence.trade_connection_for_test("Knight").await.unwrap();
    let (bob, b_index, b_outbox) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    let world = &simulation.handle;
    assert!(
        world
            .invite_trade_bound(alice, a_index, a_outbox.clone(), b_index)
            .await
    );
    assert!(server.presence.set_ground_pending_for_test("Squire", true).await);
    let peers = world.trade_peers(bob, b_index, b_outbox.clone()).await.unwrap();
    assert!(peers.reserve(WAIT).await.is_none());
    assert_eq!(server.presence.trade_reserved_for_test("Knight").await, Some(false));
    assert!(server.presence.set_ground_pending_for_test("Squire", false).await);
    let peers = world.trade_peers(bob, b_index, b_outbox.clone()).await.unwrap();
    let stale_reservation = peers.reserve(WAIT).await.unwrap();
    assert!(world.cancel_trade_bound(alice, a_index, a_outbox.clone()).await);
    assert!(
        world
            .invite_trade_bound(alice, a_index, a_outbox.clone(), b_index)
            .await
    );
    assert!(
        !world
            .accept_reserved_trade(bob, b_index, b_outbox.clone(), stale_reservation)
            .await
    );
    assert_eq!(server.presence.trade_reserved_for_test("Knight").await, Some(false));
    let peers = world.trade_peers(alice, a_index, a_outbox.clone()).await.unwrap();
    let publication = peers.reserve(WAIT).await.unwrap();
    assert!(
        world
            .publish_trade_invite(alice, a_index, a_outbox.clone(), publication)
            .await
    );
    let peers = world.trade_peers(bob, b_index, b_outbox.clone()).await.unwrap();
    let reservation = peers.reserve(WAIT).await.unwrap();
    assert_eq!(server.presence.trade_reserved_for_test("Knight").await, Some(true));
    assert_eq!(server.presence.trade_reserved_for_test("Squire").await, Some(true));
    assert!(
        world
            .accept_reserved_trade(bob, b_index, b_outbox.clone(), reservation)
            .await
    );
    let peers = world.trade_peers(alice, a_index, a_outbox.clone()).await.unwrap();
    let candidate = peers
        .item_for_offer(alice, 12, &[0, 0, 20, 0, 0, 0, 0], WAIT)
        .await
        .unwrap();
    let original_item_id = candidate.id;
    let offer = game::trade::Offer {
        items: vec![game::trade::OfferedItem {
            id: candidate.id,
            state: candidate.snapshot,
            position: game::Position { x: 0, y: 0 },
            size: candidate.size,
        }],
        zen: 10,
    };
    let empty = game::trade::Offer { items: vec![], zen: 0 };
    let plan = game::trade::TradePlan {
        id: peers.id,
        players: peers.players,
        offers: [offer, empty],
        revision: 2,
    };
    let operation_id = server.presence.trade_operation_id_for_test().await;
    for name in ["Knight", "Squire"] {
        assert_eq!(
            server.presence.wear_held_for_test(name).await,
            Some(false),
            "open window"
        );
    }
    let prepared = peers
        .prepare_operation(&plan, operation_id, 2_000_000_000, WAIT)
        .await
        .unwrap();
    assert_eq!(prepared.operation.changes.len(), 6);
    assert_eq!(prepared.participants.len(), 2);
    let mut stored = server.presence.trade_inventories_for_test(&prepared.participants).await;
    assert!(prepared.matches(&stored));
    stored[0].zen += 1;
    assert!(!prepared.matches(&stored));
    assert!(matches!(
        prepared.operation.changes[0],
        storage::InventoryChange::CheckVersion { .. }
    ));
    assert!(matches!(
        prepared.operation.changes[1],
        storage::InventoryChange::CheckVersion { .. }
    ));
    assert!(matches!(
        prepared.operation.changes[2],
        storage::InventoryChange::CheckItem(_)
    ));
    assert!(
        matches!(prepared.operation.changes[3], storage::InventoryChange::Move(change) if change.id.as_u128() == original_item_id && change.from.slot == storage::ItemSlot::Inventory(0) && change.to.slot == storage::ItemSlot::Inventory(0))
    );
    assert!(
        matches!(prepared.operation.changes[4], storage::InventoryChange::SetZen(change) if change.expected == 100 && change.balance == 90)
    );
    assert!(
        matches!(prepared.operation.changes[5], storage::InventoryChange::SetZen(change) if change.expected == 0 && change.balance == 10)
    );
    let mut changed = plan.clone();
    changed.offers[0].items[0].state.instance.durability -= 1;
    assert!(
        peers
            .prepare_operation(&changed, operation_id, 2_000_000_000, WAIT)
            .await
            .is_err()
    );
    for name in ["Knight", "Squire"] {
        assert_eq!(server.presence.wear_held_for_test(name).await, Some(true), "settling");
    }
    drop(prepared);
    for name in ["Knight", "Squire"] {
        assert_eq!(server.presence.wear_held_for_test(name).await, Some(false), "settled");
    }
    send(&mut first, Packet::encrypted_short(0x23, &[133, 127, 12]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x23).await.as_bytes()[3], 0);
    assert_eq!(move_kris(&mut first).await, 0xff);
    assert!(world.cancel_trade_bound(alice, a_index, a_outbox).await);
    assert_eq!(move_kris(&mut first).await, 0);
    assert_eq!(server.presence.trade_reserved_for_test("Knight").await, Some(false));
    assert_eq!(server.presence.trade_reserved_for_test("Squire").await, Some(false));
    let (_, _, alice_outbox) = server.presence.trade_connection_for_test("Knight").await.unwrap();
    let (_, _, bob_outbox) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    assert!(
        world
            .invite_trade_bound(alice, a_index, alice_outbox.clone(), b_index)
            .await
    );
    let publication = world
        .trade_peers(alice, a_index, alice_outbox.clone())
        .await
        .unwrap()
        .reserve(WAIT)
        .await
        .unwrap();
    assert!(
        world
            .publish_trade_invite(alice, a_index, alice_outbox.clone(), publication)
            .await
    );
    let peers = world.trade_peers(bob, b_index, bob_outbox.clone()).await.unwrap();
    let reservation = peers.clone().reserve(WAIT).await.unwrap();
    assert!(
        world
            .accept_reserved_trade(bob, b_index, bob_outbox.clone(), reservation)
            .await
    );
    let peers = world.trade_peers(bob, b_index, bob_outbox).await.unwrap();
    let candidate = peers
        .item_for_offer(alice, 13, &[0, 0, 20, 0, 0, 0, 0], WAIT)
        .await
        .unwrap();
    let id = candidate.id;
    let offer = game::trade::Offer {
        items: vec![game::trade::OfferedItem {
            id,
            state: candidate.snapshot,
            position: game::Position { x: 0, y: 0 },
            size: candidate.size,
        }],
        zen: 10,
    };
    let plan = game::trade::TradePlan {
        id: peers.id,
        players: peers.players,
        offers: [offer, game::trade::Offer { items: vec![], zen: 0 }],
        revision: 2,
    };
    {
        let op_id = server.presence.trade_operation_id_for_test().await;
        let operation = peers
            .prepare_operation(&plan, op_id, 2_000_000_000, WAIT)
            .await
            .unwrap();
        let mut held = pool.begin().await.unwrap();
        let pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
            .fetch_one(&mut *held)
            .await
            .unwrap();
        sqlx::query("SELECT id FROM characters WHERE name = 'Knight' FOR UPDATE")
            .fetch_one(&mut *held)
            .await
            .unwrap();
        let submission = peers.submit_once(&operation, WAIT);
        tokio::pin!(submission);
        tokio::select! {
            _ = &mut submission => panic!("trade must wait for the owner lock"),
            result = timeout(WAIT, async {
                loop {
                    let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid))").bind(pid).fetch_one(&pool).await.unwrap();
                    if waiting > 0 { break; }
                    tokio::task::yield_now().await;
                }
            }) => result.expect("the trade waits for PostgreSQL"),
        }
        registry.send_modify(|state| state.is_accepting_players = false);
        held.commit().await.unwrap();
        let crate::presence::TradeSubmission::Resolved(receipt) = submission.await else {
            panic!("a closed economy must produce a durable rejection");
        };
        assert!(!receipt.is_applied(), "the closed economy must not commit the trade");
        let unchanged = server
            .presence
            .trade_inventories_for_test(&operation.participants)
            .await;
        assert!(operation.matches(&unchanged));
    }
    registry.send_modify(|state| state.is_accepting_players = true);
    let op_id = server.presence.trade_operation_id_for_test().await;
    let operation = peers
        .prepare_operation(&plan, op_id, 2_000_000_000, WAIT)
        .await
        .unwrap();
    let result = peers.submit_once(&operation, WAIT).await;
    let crate::presence::TradeSubmission::Resolved(receipt) = result else {
        panic!("the exchange must be committed and reconciled");
    };
    assert!(receipt.is_applied());
    assert!(matches!(
        peers.submit_once(&operation, WAIT).await,
        crate::presence::TradeSubmission::Conflict
    ));
    let packets = operation.install_banking_weapon_wear_for_test(receipt).unwrap();
    assert_eq!(packets[0][1].code(), 0x3d);
    assert_eq!(packets[1][1].code(), 0x3d);
    let result = peers.recover_operation(&operation, WAIT).await;
    let crate::presence::TradeSubmission::Resolved(repeated) = result else {
        panic!("the exact receipt must be recoverable");
    };
    assert!(repeated.is_applied());
    assert!(operation.install(repeated).is_none());
    let rows = server
        .presence
        .trade_inventories_for_test(&operation.participants)
        .await;
    let receiver = rows
        .iter()
        .find(|row| row.character == operation.participants[1].character)
        .unwrap();
    assert!(receiver.items.iter().any(|item| item.id.as_u128() == id));
    assert_eq!(receiver.zen, 10);
    operation.release_fixture_trade();

    drop(first);
    drop(second);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
    let durability: i32 = sqlx::query_scalar(
        "SELECT durability FROM items WHERE location = 'equipment' AND slot = 0
         AND character_id = (SELECT id FROM characters WHERE name = 'Knight')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(durability, 11);
}

async fn move_kris(client: &mut wire::Wire) -> u8 {
    let body = [0, 12, 0, 0, 20, 0, 0, 0, 0, 0, 13];
    send(
        client,
        Packet::encrypted_short(0x24, &body).unwrap_or_else(|error| panic!("invalid item move: {error}")),
    )
    .await;
    loop {
        let packet = receive(client).await;
        if packet.code() == 0x24 {
            return packet.as_bytes()[3];
        }
    }
}

#[sqlx::test]
async fn losing_the_connection_after_the_entry_packet_keeps_the_last_place(pool: sqlx::PgPool) {
    let (server, simulation, address, _) = start(pool.clone(), 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    let create = Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap();
    send(&mut client, create).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);

    sqlx::query("UPDATE characters SET unspent_stat_points = 1")
        .execute(&pool)
        .await
        .unwrap();

    let resume = pause_count_update(&simulation.handle).await;
    let select = Packet::short(0xf3, b"\x03Knight\0\0\0\0").unwrap();
    send(&mut client, select.clone()).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..4], &[0xf3, 3]);
    drop(client);
    timeout(WAIT, async {
        while !server.clients.outboxes().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    resume.send(()).expect("the world must still be paused");

    let turn = simulation.handle.turns();
    timeout(WAIT, async {
        while simulation.handle.turns() == turn {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(simulation.handle.players(), ["Knight"]);
    drop(login(address, "Other", 4).await);
    let mut returned = login(address, "Player", 1).await;
    send(&mut returned, select).await;
    assert_eq!(&receive(&mut returned).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut returned).await.as_bytes()[3..5], &[0xf3, 0x10]);
    reentry::expect_no_skills(&mut returned).await;
    assert_eq!(simulation.handle.players(), ["Knight"]);
    send(&mut returned, Packet::short(0xf3, &[6, 0]).unwrap()).await;
    let answer = timeout(WAIT, async {
        loop {
            let packet = receive(&mut returned).await;
            if packet.as_bytes()[2..4] == [0xf3, 6] {
                break packet;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(
        answer.as_bytes()[4],
        0x10,
        "the free point can be spent after returning"
    );
    let spent = "SELECT strength, unspent_stat_points FROM characters WHERE name = 'Knight'";
    timeout(WAIT, async {
        while sqlx::query_as::<_, (i32, i32)>(spent).fetch_one(&pool).await.unwrap() != (29, 0) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    drop(returned);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

#[sqlx::test]
async fn an_entry_without_room_for_the_inventory_does_not_keep_the_place(pool: sqlx::PgPool) {
    // The entry alone fits in 52 bytes, but the knight's inventory needs another 14.
    let (server, simulation, address, _) = start(pool.clone(), 52).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    send(&mut client, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    send(&mut client, Packet::short(0xf3, b"\x03Knight\0\0\0\0").unwrap()).await;
    assert!(timeout(WAIT, client.next()).await.unwrap().unwrap().is_none());
    timeout(WAIT, async {
        while sqlx::query_scalar::<_, bool>("SELECT EXISTS (SELECT 1 FROM account_sessions)")
            .fetch_one(&pool)
            .await
            .unwrap()
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(simulation.handle.players().is_empty());
    drop(login(address, "Other", 1).await);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

async fn pause_count_update(world: &WorldHandle) -> std::sync::mpsc::Sender<()> {
    let count = world.subscribe_player_count();
    let (pause, paused) = oneshot::channel();
    let (resume, resumed) = std::sync::mpsc::channel();
    tokio::task::spawn_blocking(move || {
        // Hold the world before it can reply to the selection handler.
        let _guard = count.borrow();
        let _ = pause.send(());
        let _ = resumed.recv_timeout(WAIT);
    });
    assert!(paused.await.is_ok());
    resume
}

pub(crate) async fn send(client: &mut wire::Wire, request: Packet) {
    let packet = client
        .encode(request)
        .unwrap_or_else(|e| panic!("encoding the request failed: {e}"));
    assert!(client.write(packet.as_bytes()).await.is_ok());
}

pub(crate) async fn receive(client: &mut wire::Wire) -> Packet {
    match timeout(WAIT, client.next()).await {
        Ok(Ok(Some(packet))) => packet,
        response => panic!("expected a world packet, got {response:?}"),
    }
}

pub(crate) async fn login(address: SocketAddr, name: &str, result: u8) -> wire::Wire {
    let mut client = wire::Wire::connect(address, true, None)
        .await
        .unwrap_or_else(|e| panic!("connection failed: {e}"));
    assert_eq!(receive(&mut client).await.code(), 0xf1);
    let request = wire::login_packet(name, credentials::PASSWORD, b"10209", true);
    send(&mut client, request).await;
    assert_eq!(receive(&mut client).await.as_bytes(), [0xc1, 5, 0xf1, 1, result]);
    client
}

fn delay_resource_updates(config: &mut super::Config) {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/shared/delayed-resources.toml");
    config.world.content_settings = Some(file);
}

async fn start(
    pool: sqlx::PgPool,
    outbox_bytes: usize,
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    start_with_config(pool, outbox_bytes, example()?).await
}

async fn start_with_config(
    pool: sqlx::PgPool,
    outbox_bytes: usize,
    mut config: super::Config,
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    config.world.max_players = std::num::NonZeroU32::MIN;
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    start_with_admission(pool, outbox_bytes, config, registry).await
}

async fn start_with_admission(
    pool: sqlx::PgPool,
    outbox_bytes: usize,
    config: super::Config,
    registry: watch::Sender<Presence>,
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    start_arranged(pool, outbox_bytes, config, registry, |_| {}).await
}

/// Like `start_with_admission`, letting a test rearrange the content before the world starts.
async fn start_arranged(
    pool: sqlx::PgPool,
    outbox_bytes: usize,
    mut config: super::Config,
    registry: watch::Sender<Presence>,
    arrange: impl FnOnce(&mut content::Generation),
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    config.limits.outbox_bytes = outbox_bytes;
    if config.world.content_settings.is_none() {
        delay_resource_updates(&mut config);
    }
    assert!(config.client.obfuscation);
    config.client.listen = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let (database, run) = announced_world(&pool, &config).await?;
    let mut generation = config.load_database_generation()?;
    let layouts: Vec<_> = generation
        .items()
        .definitions()
        .map(|item| storage::InventoryCatalogLayout {
            definition: &item.key.0,
            size: item.size,
            client_group: item.client.group,
            client_number: item.client.number,
            client_level: item.client.level,
        })
        .collect();
    database.register_inventory_catalog(&layouts).await?;
    let storage::NewAccount::Created(account) = database
        .create_account("Player", credentials::PASSWORD_HASH, credentials::PERSONAL_CODE_HASH)
        .await?
    else {
        return Err("expected a new player account".into());
    };
    database
        .create_account("Other", credentials::PASSWORD_HASH, credentials::PERSONAL_CODE_HASH)
        .await?;
    let rules = GameServices::prepare_rules(&config, &generation)?;
    // Make the walking acknowledgement mark a completed step.
    for map in generation.maps.values_mut() {
        map.step = Duration::ZERO;
    }
    arrange(&mut generation);
    let simulation = Simulation::start(&config, &mut generation, rules.experience_rule())?;
    let world = simulation.handle.clone();
    let game = GameServices::new(&config, &generation, database.clone(), world.clone(), rules)?;
    let services = Services::new(&config, registry, database, (world, run), Arc::new(game));
    let server = Server::start(&config, services, Stats::default())?;
    Ok((server, simulation, config.client.listen, account))
}

#[sqlx::test]
async fn vault_window_and_player_trade_exclude_each_other_over_tcp(pool: sqlx::PgPool) {
    let mut config = example().unwrap();
    config.world.max_players = 2.try_into().unwrap();
    let registry = watch::channel(Presence {
        player_count: 0,
        is_accepting_players: true,
    })
    .0;
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry)
        .await
        .unwrap();
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 147, position_y = 145 WHERE name = 'Knight'")
        .execute(&pool)
        .await
        .unwrap();
    reentry::select_knight(&mut first).await.unwrap();
    let mut second = login(address, "Other", 1).await;
    send(&mut second, Packet::short(0xf3, b"\x01Squire\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("UPDATE characters SET position_x = 148, position_y = 145 WHERE name = 'Squire'")
        .execute(&pool)
        .await
        .unwrap();
    send(&mut second, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut second).await.as_bytes()[3..5], &[0xf3, 0x10]);
    reentry::expect_no_skills(&mut second).await;
    let (_, target, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    send(&mut first, Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap()).await;
    let window = receive_code(&mut first, 0x30).await;
    assert_eq!(window.as_bytes(), [0xc3, 8, 0x30, 2, 0, 0, 0, 0]);
    assert_eq!(receive(&mut first).await.code(), 0x31);
    assert_eq!(receive(&mut first).await.code(), 0x81);
    assert_eq!(receive(&mut first).await.code(), 0x83);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    assert!(
        timeout(Duration::from_millis(300), receive_code(&mut second, 0x36))
            .await
            .is_err()
    );
    send(&mut first, Packet::short(0x82, &[]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x82).await.as_bytes(), [0xc1, 3, 0x82]);
    send(
        &mut first,
        Packet::encrypted_short(0x36, &target.to_be_bytes()).unwrap(),
    )
    .await;
    receive_code(&mut second, 0x36).await;
    send(&mut second, Packet::short(0x37, &[1]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x37).await.as_bytes()[3], 1);
    assert_eq!(receive_code(&mut second, 0x37).await.as_bytes()[3], 1);
    send(&mut first, Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap()).await;
    assert!(
        timeout(Duration::from_millis(300), receive_code(&mut first, 0x30))
            .await
            .is_err()
    );
    send(&mut first, Packet::encrypted_short(0x3d, &[]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x3d).await.as_bytes()[3], 0);
    assert_eq!(receive_code(&mut second, 0x3d).await.as_bytes()[3], 0);
    send(&mut first, Packet::encrypted_short(0x30, &2_u16.to_be_bytes()).unwrap()).await;
    vaults::expect_vault_open(&mut first, 0).await.unwrap();
    drop(first);
    drop(second);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
}

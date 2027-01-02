#[path = "../src/test_monsters.rs"]
#[allow(dead_code, reason = "the fixture is also shared with library tests")]
mod test_monsters;

use std::net::SocketAddr;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, MapNumber, MapRules, MonsterKind, MonsterRules, Path,
    PlayerId, Spawn, SpawnFacing, SummonRules, Terrain, World, path,
};
use mu_world::world_thread::{
    AttackRequest, ConnectionIdentity, GroundDropCompletion, Jump, PlayerPosition, PublishedGroundItem, ToWorld,
    WorldHandle, WorldLimits, spawn_world,
};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{CloseReason, Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

const WAIT: Duration = Duration::from_secs(3);

#[tokio::test]
async fn trade_reserves_both_players_until_expiry_or_disconnect() {
    let mut server = Server::start().await;
    let (alice, _alice_socket, alice_outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, _bob_socket, bob_outbox) = server.enter_with_outbox("Bobby", 2).await;
    assert!(
        !server
            .world
            .invite_trade_bound(alice, 99, alice_outbox.clone(), 2)
            .await
    );
    assert!(server.world.invite_trade_bound(alice, 1, alice_outbox.clone(), 2).await);
    assert!(!server.world.invite_trade_bound(bob, 2, bob_outbox.clone(), 1).await);
    assert!(
        server
            .world
            .reserve_ground_drop(bob, 2, 42, Cell { x: 141, y: 74 })
            .await
            .is_none()
    );
    server.world.send(ToWorld::Time(Duration::from_secs(5))).unwrap();
    assert!(server.world.invite_trade_bound(bob, 2, bob_outbox.clone(), 1).await);
    assert!(server.world.detach(bob).await.is_some());
    assert!(!server.world.accept_trade_bound(alice, 1, alice_outbox.clone()).await);
    server.stop().await;
}

#[tokio::test]
async fn stale_trade_request_cannot_use_a_reused_connection_index() {
    let mut server = Server::start().await;
    let (alice, _old_socket, old_outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, _bob_socket, bob_outbox) = server.enter_with_outbox("Bobby", 2).await;
    assert!(server.world.detach(alice).await.is_some());
    let (_new_socket, new_outbox) = server.connect().await;
    assert!(
        server
            .world
            .reattach(alice, 1, new_outbox.clone(), |_, _| true)
            .await
            .is_some()
    );
    assert!(!server.world.invite_trade_bound(alice, 1, old_outbox.clone(), 2).await);
    assert!(server.world.invite_trade_bound(alice, 1, new_outbox.clone(), 2).await);
    assert!(server.world.accept_trade_bound(bob, 2, bob_outbox).await);
    assert!(!server.world.cancel_trade_bound(alice, 1, old_outbox).await);
    assert!(server.world.cancel_trade_bound(alice, 1, new_outbox).await);
    server.stop().await;
}

#[tokio::test]
async fn ground_reservation_prevents_a_trade_invitation() {
    let mut server = Server::start().await;
    let (alice, _alice_socket, alice_outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, _bob_socket, _bob_outbox) = server.enter_with_outbox("Bobby", 2).await;
    let held = server
        .world
        .reserve_ground_drop(bob, 2, 42, Cell { x: 141, y: 74 })
        .await
        .unwrap();
    assert!(!server.world.invite_trade_bound(alice, 1, alice_outbox.clone(), 2).await);
    server.world.release_ground_movement(bob, held.movement).unwrap();
    assert_eq!(
        server.world.finish_ground_drop(held.reservation, None).await,
        Some(GroundDropCompletion::Cancelled)
    );
    assert!(server.world.invite_trade_bound(alice, 1, alice_outbox.clone(), 2).await);
    server.stop().await;
}

#[tokio::test]
async fn travel_reservation_and_trade_invitation_cannot_overlap() {
    let mut server = Server::start().await;
    let (alice, _alice_socket, alice_outbox) = server.enter_with_outbox("Alice", 1).await;
    let (_bob, _bob_socket) = server.enter("Bobby", 2).await;
    let identity = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let travel = server.world.online_target(identity, None).await.unwrap().unwrap();
    assert!(!server.world.invite_trade_bound(alice, 1, alice_outbox.clone(), 2).await);
    drop(travel);
    assert!(server.world.invite_trade_bound(alice, 1, alice_outbox, 2).await);
    assert!(server.world.online_target(identity, None).await.unwrap().is_none());
    server.stop().await;
}

#[tokio::test]
async fn accepted_trade_blocks_movement_until_cancelled() {
    let mut server = Server::start().await;
    let (alice, _alice_socket, alice_outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, _bob_socket, bob_outbox) = server.enter_with_outbox("Bobby", 2).await;
    assert!(server.world.invite_trade_bound(alice, 1, alice_outbox.clone(), 2).await);
    assert!(!server.world.accept_trade_bound(alice, 1, alice_outbox.clone()).await);
    assert!(!server.world.accept_trade_bound(bob, 3, bob_outbox.clone()).await);
    assert!(server.world.accept_trade_bound(bob, 2, bob_outbox.clone()).await);
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::South,
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::NorthEast);
    assert!(!server.world.cancel_trade_bound(alice, 3, alice_outbox.clone()).await);
    assert!(server.world.cancel_trade_bound(alice, 1, alice_outbox.clone()).await);
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::South,
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::South);
    server.stop().await;
}

#[tokio::test]
async fn a_ground_reservation_holds_only_its_players_movement_until_released() {
    let mut server = Server::start().await;
    let (alice, _alice_socket) = server.enter("Alice", 1).await;
    let (bob, _bob_socket) = server.enter("Bobby", 2).await;
    let held = server
        .world
        .reserve_ground_drop(alice, 1, 42, Cell { x: 141, y: 74 })
        .await
        .unwrap();
    for (player, player_index) in [(alice, 1), (bob, 2)] {
        server
            .world
            .send(ToWorld::TurnFrom {
                player,
                player_index,
                facing: Direction::South,
            })
            .unwrap();
    }
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::NorthEast);
    let position = timeout(Duration::from_secs(1), server.world.position(bob))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(position.facing, Direction::South);
    server.world.release_ground_movement(alice, held.movement).unwrap();
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::South,
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::South);
    assert_eq!(
        server.world.finish_ground_drop(held.reservation, None).await,
        Some(GroundDropCompletion::Cancelled)
    );
    server.stop().await;
}

#[tokio::test]
async fn ground_packets_follow_confirmed_drop_and_pickup() {
    let mut server = Server::start().await;
    let (alice, mut alice_socket) = server.enter("Alice", 1).await;
    let (_bob, mut bob_socket) = server.enter("Bobby", 2).await;
    read_bytes(&mut alice_socket, 49).await;
    read_bytes(&mut bob_socket, 49).await;
    let drop = server
        .world
        .reserve_ground_drop(alice, 1, 42, Cell { x: 141, y: 74 })
        .await
        .unwrap();
    assert!(timeout(Duration::from_millis(100), bob_socket.read_u8()).await.is_err());
    let instance = game::items::ItemInstance {
        definition: game::items::ItemKey("kris".into()),
        level: 0,
        durability: 20,
        options: Default::default(),
    };
    let item = PublishedGroundItem::new([1; 7], instance, CancellationToken::new(), Duration::from_secs(120));
    assert!(matches!(
        server.world.finish_ground_drop(drop.reservation, Some(item)).await,
        Some(GroundDropCompletion::Published(_))
    ));
    let appearance = read_bytes(&mut bob_socket, 16).await;
    assert_eq!(&appearance[..9], &[0xc2, 0, 16, 0x20, 1, 0x80, 0, 141, 74]);
    read_bytes(&mut alice_socket, 16).await;
    server.world.release_ground_movement(alice, drop.movement).unwrap();
    let pickup = server
        .world
        .reserve_ground_pickup(alice, 1, drop.reservation.key)
        .await
        .unwrap();
    assert!(server.world.finish_ground_pickup(pickup.reservation, true).await);
    let disappearance = read_bytes(&mut bob_socket, 7).await;
    assert_eq!(disappearance, [0xc2, 0, 7, 0x21, 1, 0, 0]);
    server.world.release_ground_movement(alice, pickup.movement).unwrap();
    server.stop().await;
}

#[tokio::test]
async fn an_invalid_ground_key_does_not_stop_a_walk() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    server
        .world
        .send(ToWorld::Walk {
            player: alice,
            path: Path {
                from: Cell { x: 141, y: 74 },
                facing: Direction::East,
                steps: vec![Direction::East, Direction::East],
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    read_bytes(&mut socket, 8).await;
    assert!(server.world.reserve_ground_pickup(alice, 1, 999).await.is_none());
    server.world.send(ToWorld::Time(Duration::from_millis(300))).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().cell, Cell { x: 142, y: 74 });
    server.stop().await;
}

#[tokio::test]
async fn a_valid_ground_reservation_tells_the_walker_where_it_stopped() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    server
        .world
        .send(ToWorld::Walk {
            player: alice,
            path: Path {
                from: Cell { x: 141, y: 74 },
                facing: Direction::East,
                steps: vec![Direction::East, Direction::East],
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    read_bytes(&mut socket, 8).await;
    let lease = server
        .world
        .reserve_ground_drop(alice, 1, 42, Cell { x: 141, y: 74 })
        .await
        .unwrap();
    assert_eq!(read_bytes(&mut socket, 8).await, movement(1, 0x30));
    server.world.release_ground_movement(alice, lease.movement).unwrap();
    assert_eq!(
        server.world.finish_ground_drop(lease.reservation, None).await,
        Some(GroundDropCompletion::Cancelled)
    );
    server.stop().await;
}

#[tokio::test]
async fn standing_turns_and_walks_share_the_pending_movement_budget() {
    let mut server = Server::start().await;
    let (alice, _socket, outbox) = server.enter_with_outbox("Alice", 1).await;
    let turn = || ToWorld::TurnFrom {
        player: alice,
        player_index: 1,
        facing: Direction::West,
    };

    server.world.send(turn()).unwrap();
    server.walk(alice, Direction::East);
    assert!(!outbox.is_closed());
    server.world.send(turn()).unwrap();
    assert!(outbox.is_closed());
    server.stop().await;
}

fn attack(player: PlayerId, player_index: u16) -> ToWorld {
    ToWorld::Attack(AttackRequest {
        player,
        player_index,
        target: 5,
        action: 0x78,
        facing: Direction::West,
        received: std::time::Instant::now(),
        aimed: None,
        weapon: game::WeaponReach::Hand,
        projectile: None,
        hold: None,
        emptied: None,
    })
}

#[tokio::test]
async fn attacks_and_walks_share_the_pending_movement_budget() {
    let mut server = Server::start().await;
    let (alice, _socket, outbox) = server.enter_with_outbox("Alice", 1).await;

    server.world.send(attack(alice, 1)).unwrap();
    server.walk(alice, Direction::East);
    assert!(!outbox.is_closed());
    server.world.send(attack(alice, 1)).unwrap();
    assert!(outbox.is_closed());
    server.stop().await;
}

#[tokio::test]
async fn attacks_of_another_connection_take_no_room_in_the_queue() {
    let mut server = Server::start().await;
    let (alice, _socket, outbox) = server.enter_with_outbox("Alice", 1).await;

    for _ in 0..3 {
        server.world.send(attack(alice, 2)).unwrap();
    }

    assert!(!outbox.is_closed());
    server.stop().await;
}

#[tokio::test]
async fn a_previous_connection_cannot_turn_a_reattached_player() {
    let mut server = Server::start().await;
    let (alice, mut old_socket) = server.enter("Alice", 1).await;
    let (_, mut observer) = server.enter("Bobby", 2).await;
    read_bytes(&mut old_socket, 49).await;
    read_bytes(&mut observer, 49).await;
    server.world.detach(alice).await.unwrap();
    let (mut returned_socket, outbox) = server.connect().await;
    server.world.reattach(alice, 3, outbox, |_, _| true).await.unwrap();
    read_bytes(&mut returned_socket, 49).await;

    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::West,
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::NorthEast);
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 3,
            facing: Direction::South,
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();

    assert_eq!(read_bytes(&mut observer, 7).await, [0xc1, 7, 0x18, 0, 1, 5, 0x7a]);
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::South);
    server.stop().await;
}

#[tokio::test]
async fn a_standing_turn_keeps_its_order_before_a_queued_walk() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    let (_, mut observer) = server.enter("Bobby", 2).await;
    read_bytes(&mut socket, 49).await;
    read_bytes(&mut observer, 49).await;
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::South,
        })
        .unwrap();
    server.walk(alice, Direction::East);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();

    assert_eq!(read_bytes(&mut observer, 7).await, [0xc1, 7, 0x18, 0, 1, 5, 0x7a]);
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::South);
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();
    assert_eq!(read_bytes(&mut observer, 8).await, movement(1, 0x30));
    server.stop().await;
}

#[tokio::test]
async fn a_player_gets_at_most_its_share_of_messages_per_turn() {
    let mut server = Server::start().await;
    let (alice, mut alice_socket) = server.enter("Alice", 1).await;
    let (bob, _bob_socket) = server.enter("Bobby", 2).await;
    read_bytes(&mut alice_socket, 49).await;

    server.walk(alice, Direction::East);
    server.walk(alice, Direction::South);
    server.walk(bob, Direction::West);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    let mut first_turn = [
        read_bytes(&mut alice_socket, 8).await,
        read_bytes(&mut alice_socket, 8).await,
    ];
    first_turn.sort_unstable();
    assert_eq!(first_turn, [movement(1, 0x30), movement(2, 0x70)]);
    wait_for_turn(&server.world, 1).await;
    assert_eq!(server.world.turns(), 1);
    assert!(
        timeout(Duration::from_millis(100), alice_socket.read_u8())
            .await
            .is_err(),
        "Alice received another byte before the next turn"
    );

    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();
    assert_eq!(read_bytes(&mut alice_socket, 8).await, movement(1, 0x50));
    let world = server.world.clone();
    server.stop().await;
    assert_eq!(world.turns(), 2);
}

#[tokio::test]
async fn only_the_player_overflowing_the_movement_queue_is_disconnected() {
    let mut server = Server::start().await;
    let (alice, _alice_socket) = server.enter("Alice", 1).await;
    let (bob, mut bob_socket) = server.enter("Bobby", 2).await;
    read_bytes(&mut bob_socket, 49).await;

    for _ in 0..3 {
        server.walk(alice, Direction::East);
    }
    server.walk(bob, Direction::West);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut bob_socket, 6).await, [0xc1, 6, 0x14, 1, 0, 1]);
    assert_eq!(read_bytes(&mut bob_socket, 8).await, movement(2, 0x70));
    assert_eq!(server.world.players(), ["Bobby"]);
    server.stop().await;
}

#[tokio::test]
async fn exceeding_the_pending_walk_limit_is_reported_as_a_full_inbox() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    for facing in [Direction::East, Direction::South, Direction::West] {
        return_walk(&server.world, alice, 1, Cell { x: 141, y: 74 }, facing);
    }

    assert_eq!(timeout(WAIT, socket.read(&mut [0])).await.unwrap().unwrap(), 0);
    let stats = server.stop().await;
    let closed: Vec<_> = CloseReason::ALL
        .into_iter()
        .map(|reason| (reason.name(), stats.closed(reason)))
        .filter(|&(_, count)| count > 0)
        .collect();
    assert_eq!(closed, [("inbox full", 1)]);
}

#[tokio::test]
async fn walks_waiting_for_a_busy_world_count_towards_the_players_limit() {
    let mut server = Server::start().await;
    let (alice, _alice_socket, outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, _bob_socket) = server.enter("Bobby", 2).await;

    let count = server.world.subscribe_player_count();
    {
        // Hold up publication of Bobby's departure until all three walks are waiting.
        let _pause = count.borrow();
        server.world.send(ToWorld::Leave { player: bob }).unwrap();
        for facing in [Direction::East, Direction::South, Direction::West] {
            server.walk(alice, facing);
            server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
        }
        assert!(outbox.is_closed(), "the third pending walk must close the connection");
    }
    server.stop().await;
}

#[tokio::test]
async fn a_turn_frees_only_the_walk_slots_it_uses() {
    let mut server = Server::start().await;
    let (alice, mut socket, outbox) = server.enter_with_outbox("Alice", 1).await;
    server.walk(alice, Direction::East);
    server.walk(alice, Direction::South);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut socket, 8).await, movement(1, 0x30));

    server.walk(alice, Direction::West);
    assert!(!outbox.is_closed());
    server.walk(alice, Direction::North);
    assert!(outbox.is_closed());
    server.stop().await;
}

#[tokio::test]
async fn a_reattached_player_has_a_fresh_movement_queue() {
    let mut server = Server::start().await;
    let (alice, _old_socket) = server.enter("Alice", 1).await;
    server.walk(alice, Direction::North);
    assert_eq!(server.world.detach(alice).await, Some(false));
    let (_new_socket, outbox) = server.connect().await;
    let position = server
        .world
        .reattach(alice, 3, outbox.clone(), |_, _| true)
        .await
        .unwrap();

    for _ in 0..3 {
        return_walk(&server.world, alice, 1, position.cell, Direction::North);
    }
    return_walk(&server.world, alice, 3, position.cell, Direction::East);
    return_walk(&server.world, alice, 3, position.cell, Direction::South);
    assert!(!outbox.is_closed());
    return_walk(&server.world, alice, 3, position.cell, Direction::West);
    assert!(outbox.is_closed());
    server.stop().await;
}

#[tokio::test]
async fn nearby_players_see_the_greeting_index_and_encoded_name() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 0x12c0).await;
    let (_, mut andra) = server.enter("Ándra", 0x12c1).await;

    let sight = read_bytes(&mut alice, 49).await;
    assert_eq!(&sight[..10], &[0xc2, 0, 49, 0x12, 1, 0x92, 0xc1, 141, 74, 0x20]);
    assert_eq!(&sight[33..43], b"\xC1ndra\0\0\0\0\0");
    assert_eq!(&sight[43..46], &[141, 74, 0x22]);
    let other_sight = read_bytes(&mut andra, 49).await;
    assert_eq!(&other_sight[5..7], &[0x12, 0xc0]);
    server.stop().await;
}

#[tokio::test]
async fn nearby_players_appear_without_casting_teleport() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 0x12c0).await;
    let (_, mut bob) = server.enter("Bobby", 0x12c1).await;

    let newcomer = read_bytes(&mut alice, 49).await;
    let already_present = read_bytes(&mut bob, 49).await;
    assert_eq!(&newcomer[5..10], &[0x92, 0xc1, 141, 74, 0x20]);
    assert_eq!(&already_present[5..10], &[0x12, 0xc0, 141, 74, 0x20]);
    server.stop().await;
}

#[tokio::test]
async fn unrepresentable_names_do_not_hide_other_players() {
    let mut server = Server::start_with_encoding(TextEncoding::Ascii).await;
    let (_, _alice) = server.enter("Alice", 1).await;
    let (_, _andra) = server.enter("Ándra", 2).await;
    let (_, _long_name) = server.enter("OverlongName", 3).await;
    let (_, mut bobby) = server.enter("Bobby", 4).await;

    let sighting = read_bytes(&mut bobby, 49).await;
    assert_eq!(&sighting[..7], &[0xc2, 0, 49, 0x12, 1, 0, 1]);
    assert_eq!(&sighting[33..38], b"Alice");
    server.stop().await;
}

#[tokio::test]
async fn leaving_updates_presence_and_tells_observers_which_player_left() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 0x12c0).await;
    let (bob, _bob_socket) = server.enter("Bobby", 0x12c1).await;
    let mut count = server.world.subscribe_player_count();
    assert_eq!(*count.borrow(), 2);
    assert_eq!(server.world.players(), ["Alice", "Bobby"]);
    read_bytes(&mut alice, 49).await;

    server.world.send(ToWorld::Leave { player: bob }).unwrap();
    assert_eq!(read_bytes(&mut alice, 6).await, [0xc1, 6, 0x14, 1, 0x12, 0xc1]);
    timeout(WAIT, count.changed()).await.unwrap().unwrap();
    assert_eq!(*count.borrow(), 1);
    assert_eq!(server.world.players(), ["Alice"]);
    server.stop().await;
}

#[tokio::test]
async fn canceled_arrival_never_appears_to_an_observer() {
    let mut server = Server::start().await;
    let (alice, mut alice_socket) = server.enter("Alice", 1).await;
    let (_, outbox) = server.connect().await;
    let (entered, canceled) = oneshot::channel();
    drop(canceled);
    server
        .world
        .send(ToWorld::Enter {
            arrival: arrival("Ghost"),
            player_index: 2,
            outbox,
            entered,
        })
        .unwrap();
    server.walk(alice, Direction::East);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();

    assert_eq!(read_bytes(&mut alice_socket, 8).await, movement(1, 0x30));
    assert_eq!(server.world.players(), ["Alice"]);
    server.stop().await;
}

#[tokio::test]
async fn disconnecting_after_an_unread_arrival_removes_the_player() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 1).await;
    let (socket, outbox) = server.connect().await;
    let (entered, unread) = oneshot::channel();
    server
        .world
        .send(ToWorld::Enter {
            arrival: arrival("Ghost"),
            player_index: 2,
            outbox,
            entered,
        })
        .unwrap();
    let sighting = read_bytes(&mut alice, 49).await;
    assert_eq!(&sighting[3..7], &[0x12, 1, 0x80, 2]);

    drop(socket);
    drop(unread);
    let clock = tick_until_stopped(server.world.clone());
    let disappeared = tokio::select! {
        () = clock => panic!("world stopped before the player disappeared"),
        packet = read_bytes(&mut alice, 6) => packet,
    };

    assert_eq!(disappeared, [0xc1, 6, 0x14, 1, 0, 2]);
    let mut count = server.world.subscribe_player_count();
    timeout(WAIT, count.wait_for(|count| *count == 1))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(server.world.players(), ["Alice"]);
    server.stop().await;
}

#[tokio::test]
async fn a_reused_index_disappears_before_the_new_player_appears() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 1).await;
    let (_old_socket, old_outbox) = server.connect().await;
    let (entered, old_player) = oneshot::channel();
    server
        .world
        .send(ToWorld::Enter {
            arrival: arrival("Bobby"),
            player_index: 2,
            outbox: old_outbox.clone(),
            entered,
        })
        .unwrap();
    timeout(WAIT, old_player).await.unwrap().unwrap().unwrap();
    read_bytes(&mut alice, 49).await;

    old_outbox.close();
    let (_, _new_socket) = server.enter("Carla", 2).await;

    assert_eq!(read_bytes(&mut alice, 6).await, [0xc1, 6, 0x14, 1, 0, 2]);
    let sighting = read_bytes(&mut alice, 49).await;
    assert_eq!(&sighting[3..7], &[0x12, 1, 0x80, 2]);
    assert_eq!(&sighting[33..38], b"Carla");
    server.stop().await;
}

#[tokio::test]
async fn relocation_sends_the_map_change_and_paid_balance_before_rebuilding_the_travelers_view() {
    let mut server = Server::start().await;
    let (alice, mut traveler) = server.enter("Alice", 1).await;
    let (_, mut observer) = server.enter("Bobby", 2).await;
    read_bytes(&mut traveler, 49).await;
    read_bytes(&mut observer, 49).await;

    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let destination = Cell { x: 142, y: 74 };
    let target = server.world.online_target(actor, None).await.unwrap().unwrap();
    let zen = Some(19_088_743);
    assert!(
        server
            .world
            .relocate(target, MapNumber(0), destination, zen)
            .await
            .unwrap()
    );
    assert_eq!(read_bytes(&mut traveler, 8).await, [0xc3, 8, 0x1c, 1, 0, 142, 74, 3]);
    assert_eq!(
        read_bytes(&mut traveler, 9).await,
        [0xc3, 9, 0x22, 0xfe, 1, 0x23, 0x45, 0x67, 0]
    );
    let sighting = read_bytes(&mut traveler, 49).await;
    assert_eq!(&sighting[3..7], &[0x12, 1, 0, 2]);
    assert_eq!(read_bytes(&mut observer, 6).await, [0xc1, 6, 0x14, 1, 0, 1]);
    let sighting = read_bytes(&mut observer, 49).await;
    assert_eq!(&sighting[3..9], &[0x12, 1, 0, 1, 142, 74]);
    server.stop().await;
}

#[tokio::test]
async fn relocation_discards_old_walks_and_releases_their_slots_for_new_walks() {
    let mut server = Server::start().await;
    let (alice, mut socket, outbox) = server.enter_with_outbox("Alice", 1).await;
    begin_three_steps(&server.world, alice);
    read_bytes(&mut socket, 8).await;
    server.walk(alice, Direction::North);
    server.walk(alice, Direction::North);

    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let destination = Cell { x: 100, y: 100 };
    let target = server.world.online_target(actor, None).await.unwrap().unwrap();
    assert!(
        server
            .world
            .relocate(target, MapNumber(0), destination, None)
            .await
            .unwrap()
    );
    read_bytes(&mut socket, 8).await;
    return_walk(&server.world, alice, 1, destination, Direction::South);
    return_walk(&server.world, alice, 1, destination, Direction::West);
    server.world.send(ToWorld::Time(Duration::from_millis(900))).unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(1000))).unwrap();

    assert!(!outbox.is_closed());
    assert_eq!(
        read_bytes(&mut socket, 16).await,
        [0xc1, 8, 0xd3, 0, 1, 100, 100, 0x50, 0xc1, 8, 0xd3, 0, 1, 100, 100, 0x70,]
    );
    server.stop().await;
}

#[tokio::test]
async fn relocation_rejects_a_target_whose_connection_changed_after_lookup() {
    let mut server = Server::start().await;
    let (alice, _actor_socket) = server.enter("Alice", 1).await;
    let (bob, _old_socket) = server.enter("Bobby", 2).await;
    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let target = server.world.online_target(actor, Some("bObBy")).await.unwrap().unwrap();
    assert_eq!(target.name, "Bobby");

    assert_eq!(server.world.detach(bob).await, Some(false));
    assert!(
        server
            .world
            .online_target(actor, Some("Bobby"))
            .await
            .unwrap()
            .is_none()
    );
    let (_new_socket, outbox) = server.connect().await;
    let before = server.world.reattach(bob, 2, outbox, |_, _| true).await.unwrap();
    let destination = Cell { x: 100, y: 100 };
    assert!(
        !server
            .world
            .relocate(target, MapNumber(0), destination, None)
            .await
            .unwrap()
    );
    assert_eq!(server.world.position(bob).await, Some(before));
    server.stop().await;
}

#[tokio::test]
async fn canceling_travel_allows_another_connection_to_relocate_the_same_character() {
    let mut server = Server::start().await;
    let (alice, _actor_socket) = server.enter("Alice", 1).await;
    let (bob, _target_socket) = server.enter("Bobby", 2).await;
    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let traveler = ConnectionIdentity { player: bob, index: 2 };

    let own_travel = server.world.online_target(traveler, None).await.unwrap().unwrap();
    assert!(
        server
            .world
            .online_target(actor, Some("Bobby"))
            .await
            .unwrap()
            .is_none()
    );
    drop(own_travel);
    let target = server.world.online_target(actor, Some("Bobby")).await.unwrap().unwrap();
    assert_eq!(target.name, "Bobby");
    server.stop().await;
}

#[tokio::test]
async fn paid_relocation_uses_the_reserved_facing_even_if_the_player_turns() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let target = server.world.online_target(actor, None).await.unwrap().unwrap();
    assert_eq!(target.facing, Direction::NorthEast);

    server.walk(alice, Direction::West);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut socket, 8).await, movement(1, 0x70));

    let destination = Cell { x: 100, y: 100 };
    assert!(
        server
            .world
            .relocate(target, MapNumber(0), destination, Some(0))
            .await
            .unwrap()
    );
    assert_eq!(read_bytes(&mut socket, 8).await, [0xc3, 8, 0x1c, 1, 0, 100, 100, 3]);
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::NorthEast);
    server.stop().await;
}

#[tokio::test]
async fn paid_relocation_keeps_the_original_position_if_the_output_rejects_the_transition() {
    let mut settings = service();
    settings.limits.outbox_bytes = 8;
    let mut server = Server::start_with_service(TextEncoding::Windows1252, settings).await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    let original = server.world.position(alice).await.unwrap();
    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let target = server.world.online_target(actor, None).await.unwrap().unwrap();

    let destination = Cell { x: 100, y: 100 };
    assert!(
        !server
            .world
            .relocate(target, MapNumber(0), destination, Some(0))
            .await
            .unwrap()
    );
    assert_eq!(timeout(WAIT, socket.read(&mut [0])).await.unwrap().unwrap(), 0);
    assert_eq!(server.world.position(alice).await, Some(original));
    server.stop().await;
}

const REFUSED_JUMP: [u8; 8] = [0xc3, 8, 0x1c, 0, 0, 141, 74, 3];

/// A jump of a character who knows no skill: it is refused whenever it is answered.
fn request_jump(world: &WorldHandle, player: PlayerId, player_index: u16) {
    world
        .send(ToWorld::Teleport {
            player,
            player_index,
            jump: Jump {
                to: Cell { x: 143, y: 74 },
                skill: None,
            },
        })
        .unwrap_or_else(|error| panic!("send jump to world: {error}"));
}

/// Runs a turn and checks that nothing else was waiting to be sent.
async fn expect_nothing_more(world: &WorldHandle, socket: &mut TcpStream) {
    world
        .send(ToWorld::Time(Duration::from_millis(50)))
        .unwrap_or_else(|error| panic!("send turn to world: {error}"));
    let more = timeout(Duration::from_millis(150), socket.read(&mut [0; 64])).await;
    assert!(more.is_err(), "unexpected bytes: {more:?}");
}

#[tokio::test]
async fn relocation_answers_a_waiting_jump_from_the_old_cell_before_the_map_change() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    let actor = ConnectionIdentity {
        player: alice,
        index: 1,
    };
    let target = server.world.online_target(actor, None).await.unwrap().unwrap();
    request_jump(&server.world, alice, 1);

    let destination = Cell { x: 142, y: 74 };
    assert!(
        server
            .world
            .relocate(target, MapNumber(0), destination, None)
            .await
            .unwrap()
    );

    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut socket, 8).await, [0xc3, 8, 0x1c, 1, 0, 142, 74, 3]);
    expect_nothing_more(&server.world, &mut socket).await;
    server.stop().await;
}

const EXIT_ANSWER: [u8; 5] = [0xc1, 5, 0xf1, 2, 1];

#[tokio::test]
async fn leaving_answers_a_waiting_jump_before_the_exit() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    request_jump(&server.world, alice, 1);

    server.world.save_snapshot(alice, true).await.unwrap();
    assert!(server.finish_exit(alice).await);

    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut socket, 5).await, EXIT_ANSWER);
    server.stop().await;
}

#[tokio::test]
async fn a_jump_answered_before_leaving_is_not_answered_again() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    request_jump(&server.world, alice, 1);
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();

    server.world.save_snapshot(alice, true).await.unwrap();
    assert!(server.finish_exit(alice).await);

    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut socket, 5).await, EXIT_ANSWER);
    server.stop().await;
}

#[tokio::test]
async fn a_pickup_answers_every_jump_it_drops() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    request_jump(&server.world, alice, 1);
    request_jump(&server.world, alice, 1);

    let cell = Cell { x: 141, y: 74 };
    let held = server.world.reserve_ground_drop(alice, 1, 42, cell).await;
    assert!(held.is_some());

    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    expect_nothing_more(&server.world, &mut socket).await;
    server.stop().await;
}

#[tokio::test]
async fn a_trade_invitation_answers_the_waiting_jumps_of_both_players() {
    let mut server = Server::start().await;
    let (alice, mut socket, outbox) = server.enter_with_outbox("Alice", 1).await;
    let (bob, mut other) = server.enter("Bobby", 2).await;
    read_bytes(&mut socket, 49).await;
    read_bytes(&mut other, 49).await;
    request_jump(&server.world, alice, 1);
    request_jump(&server.world, bob, 2);
    request_jump(&server.world, bob, 2);

    assert!(server.world.invite_trade_bound(alice, 1, outbox, 2).await);

    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut other, 8).await, REFUSED_JUMP);
    assert_eq!(read_bytes(&mut other, 8).await, REFUSED_JUMP);
    server.stop().await;
}

#[tokio::test]
async fn a_jump_ends_its_players_share_of_the_turn() {
    let share = NonZeroUsize::new(2).unwrap_or_else(|| panic!("positive share"));
    let mut server = Server::start_with_share(open_world(), TextEncoding::Windows1252, service(), share).await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    let (_, mut observer) = server.enter("Bobby", 2).await;
    read_bytes(&mut socket, 49).await;
    read_bytes(&mut observer, 49).await;
    request_jump(&server.world, alice, 1);
    server
        .world
        .send(ToWorld::TurnFrom {
            player: alice,
            player_index: 1,
            facing: Direction::South,
        })
        .unwrap();

    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut socket, 8).await, REFUSED_JUMP);
    assert_eq!(server.world.position(alice).await.unwrap().facing, Direction::NorthEast);
    server.world.send(ToWorld::Time(Duration::from_millis(50))).unwrap();
    assert_eq!(read_bytes(&mut observer, 7).await, [0xc1, 7, 0x18, 0, 1, 5, 0x7a]);
    server.stop().await;
}

async fn wait_for_turn(world: &WorldHandle, turn: u64) {
    timeout(WAIT, async {
        while world.turns() < turn {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for turn {turn}"));
}

async fn tick_until_stopped(world: WorldHandle) {
    let start = std::time::Instant::now();
    let mut ticks = tokio::time::interval(Duration::from_millis(5));
    loop {
        ticks.tick().await;
        if world.send(ToWorld::Time(start.elapsed())).is_err() {
            return;
        }
    }
}

#[tokio::test]
async fn rejected_path_echoes_current_cell_and_facing() {
    let mut server = Server::start().await;
    let (alice, mut socket) = server.enter("Alice", 1).await;
    server
        .world
        .send(ToWorld::Walk {
            player: alice,
            path: Path {
                from: Cell { x: 141, y: 74 },
                steps: vec![Direction::North, Direction::West],
                facing: Direction::West,
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut socket, 8).await, [0xc1, 8, 0xd3, 0, 1, 140, 73, 0x70]);

    server
        .world
        .send(ToWorld::Walk {
            player: alice,
            path: Path {
                from: Cell { x: 3, y: 4 },
                steps: vec![Direction::North],
                facing: Direction::East,
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(300))).unwrap();

    assert_eq!(read_bytes(&mut socket, 8).await, [0xc1, 8, 0xd3, 0, 1, 141, 73, 0x10]);
    server.stop().await;
}

struct Server {
    world: WorldHandle,
    thread: std::thread::JoinHandle<()>,
    listener: SocketAddr,
    outboxes: UnboundedReceiver<Outbox>,
    shutdown: CancellationToken,
    service: tokio::task::JoinHandle<()>,
    stats: Stats,
}

impl Server {
    async fn start() -> Self {
        Self::start_with_encoding(TextEncoding::Windows1252).await
    }

    async fn start_with_encoding(text_encoding: TextEncoding) -> Self {
        Self::start_with_service(text_encoding, service()).await
    }

    async fn start_with_service(text_encoding: TextEncoding, settings: Service) -> Self {
        Self::start_with_world(open_world(), text_encoding, settings).await
    }

    async fn start_with_world(world: World, text_encoding: TextEncoding, settings: Service) -> Self {
        Self::start_with_share(world, text_encoding, settings, NonZeroUsize::MIN).await
    }

    async fn start_with_share(
        world: World,
        text_encoding: TextEncoding,
        settings: Service,
        messages_per_player_per_turn: NonZeroUsize,
    ) -> Self {
        let (world, thread) = spawn_world(
            world,
            WorldLimits {
                pending_messages_per_player: NonZeroUsize::new(2).unwrap_or_else(|| panic!("positive queue limit")),
                messages_per_player_per_turn,
                text_encoding,
                trade_invite_duration: Duration::from_secs(5),
            },
        )
        .unwrap_or_else(|error| panic!("cannot start the world thread: {error}"));
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap_or_else(|error| panic!("bind on loopback: {error}"));
        let address = listener
            .local_addr()
            .unwrap_or_else(|error| panic!("get listener address: {error}"));
        let (send, outboxes) = unbounded_channel();
        let shutdown = CancellationToken::new();
        let stats = settings.stats.clone();
        let service = tokio::spawn(runtime::serve(
            listener,
            settings,
            move |_, outbox| {
                assert!(send.send(outbox).is_ok());
                IdleSession
            },
            shutdown.clone(),
        ));
        Self {
            world,
            thread,
            listener: address,
            outboxes,
            shutdown,
            service,
            stats,
        }
    }

    async fn connect(&mut self) -> (TcpStream, Outbox) {
        let socket = TcpStream::connect(self.listener)
            .await
            .unwrap_or_else(|error| panic!("connect to test server: {error}"));
        let outbox = timeout(WAIT, self.outboxes.recv())
            .await
            .unwrap_or_else(|error| panic!("wait for connection outbox: {error}"))
            .unwrap_or_else(|| panic!("server ended before sending outbox"));
        (socket, outbox)
    }

    async fn enter(&mut self, name: &str, player_index: u16) -> (PlayerId, TcpStream) {
        let (player, socket, _) = self.enter_with_outbox(name, player_index).await;
        (player, socket)
    }

    async fn enter_with_outbox(&mut self, name: &str, player_index: u16) -> (PlayerId, TcpStream, Outbox) {
        let (socket, outbox) = self.connect().await;
        let (entered, player) = oneshot::channel();
        self.world
            .send(ToWorld::Enter {
                arrival: arrival(name),
                player_index,
                outbox: outbox.clone(),
                entered,
            })
            .unwrap_or_else(|error| panic!("send message to world: {error}"));
        let player = timeout(WAIT, player)
            .await
            .unwrap_or_else(|error| panic!("wait for arrival: {error}"))
            .unwrap_or_else(|error| panic!("world dropped the arrival reply: {error}"))
            .unwrap_or_else(|error| panic!("world rejected test arrival: {error}"));
        (player, socket, outbox)
    }

    fn walk(&self, player: PlayerId, facing: Direction) {
        self.world
            .send(ToWorld::Walk {
                player,
                path: Path {
                    from: Cell { x: 141, y: 74 },
                    steps: vec![],
                    facing,
                },
            })
            .unwrap_or_else(|error| panic!("send message to world: {error}"));
    }

    async fn finish_exit(&self, player: PlayerId) -> bool {
        let (ended, sent) = oneshot::channel();
        let response = Packet::short(0xf1, &[0x02, 1]).unwrap_or_else(|error| panic!("build exit response: {error}"));
        self.world
            .send(ToWorld::FinishExit {
                player,
                response,
                ended,
            })
            .unwrap_or_else(|error| panic!("send exit to world: {error}"));
        timeout(WAIT, sent)
            .await
            .unwrap_or_else(|error| panic!("wait for exit: {error}"))
            .unwrap_or_else(|error| panic!("world dropped the exit reply: {error}"))
    }

    async fn stop(self) -> Stats {
        assert_eq!(self.world.send(ToWorld::Stop), Ok(()));
        assert!(self.world.send(ToWorld::Time(Duration::ZERO)).is_err());
        let stopped = tokio::task::spawn_blocking(move || self.thread.join()).await;
        assert!(stopped.is_ok_and(|joined| joined.is_ok()));
        self.shutdown.cancel();
        assert!(timeout(WAIT, self.service).await.is_ok_and(|joined| joined.is_ok()));
        self.stats
    }
}

fn service() -> Service {
    Service {
        transport: Transport {
            layer: Arc::new(Plain),
            encrypted: false,
        },
        limits: Limits {
            connections: 8,
            connections_per_address: 8,
            request_bytes: 8192,
            requests_per_second: 50,
            first_request: WAIT,
            idle: WAIT,
            write: WAIT,
            outbox_bytes: 8192,
        },
        stats: Stats::default(),
    }
}

fn open_world() -> World {
    let rules = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(300),
        start_tolerance_cells: 1,
        longest_path_steps: 14,
    };
    World::new(
        [(MapNumber(0), rules)].into(),
        game::HitRules {
            lucky_hit_percent: 3,
            lucky_damage_percent: 20,
            excellent_extra_percent: 20,
        },
        test_monsters::engagement_rules(),
    )
}

/// A point birth with a fixed facing asks for no roll.
struct NoRolls;

impl Dice for NoRolls {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides");
    }
}

fn wandering_bull() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN,
        min_damage: 1,
        max_damage: 2,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 1,
        move_range: 3,
        attack_type: 0,
        attack_range: 1,
        // Notices nobody, so that it wanders instead of going after the player.
        view_range: 0,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

fn world_with_a_monster_at(cell: Cell) -> World {
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MapNumber(0),
        start: cell,
        end: cell,
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    let mut world = open_world();
    assert_eq!(
        world.set_monsters(
            &[wandering_bull()],
            &[spawn],
            &mut NoRolls,
            game::MonsterLimits {
                birth_attempts: std::num::NonZeroU16::MIN.saturating_add(99),
                pending_messages: std::num::NonZeroU8::MIN.saturating_add(9),
            }
        ),
        Ok(Vec::new())
    );
    world.set_monster_rules(wandering_monster_rules());
    world
}

fn wandering_monster_rules() -> MonsterRules {
    MonsterRules {
        hunt_game_masters: false,
        summon: SummonRules {
            leash_cells: NonZeroU8::MIN.saturating_add(13),
            roam_cells: NonZeroU8::MIN.saturating_add(14),
            step: Duration::from_millis(200),
            follow_wait: Duration::from_millis(1000),
        },
        decision: Duration::from_millis(500),
        path_step: Duration::from_millis(300),
        path_nodes: 14,
        path_retreats: 9,
        rest: Duration::from_millis(500),
        stuck_rest: Duration::from_millis(1000),
        destination_attempts: NonZeroU8::MIN.saturating_add(9),
        diagonal_percent: std::num::NonZeroU16::MIN.saturating_add(129),
        chase: Duration::from_millis(400),
        blocked: Duration::from_millis(400),
        flee: Duration::from_millis(800),
        reaction: Duration::from_millis(100),
        reflect_delay: Duration::from_millis(10),
    }
}

#[tokio::test]
async fn a_player_receives_the_walk_of_a_wandering_monster() {
    let birth = Cell { x: 145, y: 74 };
    let world = world_with_a_monster_at(birth);
    let mut server = Server::start_with_world(world, TextEncoding::Windows1252, service()).await;
    let (_, mut socket) = server.enter("Alice", 1).await;
    let appearance = read_bytes(&mut socket, 21).await;
    assert_eq!(&appearance[..4], &[0xc2, 0, 21, 0x13]);

    send_decision_pulses(&server, 1);

    let walk = read_bytes(&mut socket, 8).await;
    let target = Cell { x: walk[5], y: walk[6] };
    assert!(target != birth && target.x.abs_diff(birth.x) <= 3 && target.y.abs_diff(birth.y) <= 3);
    let limits = path::Limits { nodes: 14, retreats: 9 };
    let route = path::walk(&Terrain::new(Box::new([0; 65_536])), birth, target, limits).unwrap();
    let facing = wire_direction(route.facing).map(|byte| byte << 4);
    assert_eq!(walk[..7], [0xc1, 8, 0xd3, 0, 1, target.x, target.y]);
    assert_eq!(walk.last().copied(), facing);
    server.stop().await;
}

fn wire_direction(facing: Direction) -> Option<u8> {
    let clockwise = [
        Direction::NorthWest,
        Direction::North,
        Direction::NorthEast,
        Direction::East,
        Direction::SouthEast,
        Direction::South,
        Direction::SouthWest,
        Direction::West,
    ];
    (0..)
        .zip(clockwise)
        .find_map(|(byte, way)| (way == facing).then_some(byte))
}

/// The next whole packet on the socket.
async fn next_packet(socket: &mut TcpStream) -> Vec<u8> {
    let mut packet = read_bytes(socket, 2).await;
    let length = if packet[0] == 0xc1 {
        usize::from(packet[1])
    } else {
        packet.extend(read_bytes(socket, 1).await);
        usize::from(u16::from_be_bytes([packet[1], packet[2]]))
    };
    packet.extend(read_bytes(socket, length - packet.len()).await);
    packet
}

// The world rolls its own dice, so give the viewers a minute of chances to see a walk.
fn send_decision_pulses(server: &Server, from: u64) {
    for beat in from..from + 120 {
        let now = Duration::from_millis(500 * beat);
        assert_eq!(server.world.send(ToWorld::Time(now)), Ok(()));
    }
}

#[tokio::test]
async fn a_monster_does_not_start_a_walk_while_its_only_screen_is_disconnected() {
    let world = world_with_a_monster_at(Cell { x: 145, y: 74 });
    let mut server = Server::start_with_world(world, TextEncoding::Windows1252, service()).await;
    let (player, mut socket) = server.enter("Alice", 1).await;
    let appearance = next_packet(&mut socket).await;
    assert!(server.world.detach(player).await.is_some());

    send_decision_pulses(&server, 1);
    let (mut returned, outbox) = server.connect().await;
    assert!(server.world.reattach(player, 1, outbox, |_, _| true).await.is_some());

    assert_eq!(next_packet(&mut returned).await, appearance);
    send_decision_pulses(&server, 121);
    assert_eq!(next_packet(&mut returned).await[..5], [0xc1, 8, 0xd3, 0, 1]);
    server.stop().await;
}

#[tokio::test]
async fn the_twenty_first_screen_receives_walks_after_the_first_twenty_disconnect() {
    let world = world_with_a_monster_at(Cell { x: 145, y: 74 });
    let mut settings = service();
    settings.limits.connections = 21;
    settings.limits.connections_per_address = 21;
    let mut server = Server::start_with_world(world, TextEncoding::Windows1252, settings).await;
    let mut entered = Vec::new();
    for index in 1..=21 {
        entered.push(server.enter(&format!("Player{index}"), index).await);
    }
    let (_, mut last) = entered.pop().unwrap();
    for (player, _) in &entered {
        assert!(server.world.detach(*player).await.is_some());
    }

    send_decision_pulses(&server, 1);

    let walk = loop {
        let packet = next_packet(&mut last).await;
        if packet[0] == 0xc1 {
            break packet;
        }
        assert!(matches!(packet[3], 0x12 | 0x13));
    };
    assert_eq!(walk[..5], [0xc1, 8, 0xd3, 0, 1]);
    server.stop().await;
}

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        vec![]
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

fn arrival(name: &str) -> Arrival {
    Arrival {
        name: name.to_owned(),
        class: ClassKey("dark_knight".into()),
        map: MapNumber(0),
        cell: Cell { x: 141, y: 74 },
        facing: Direction::NorthEast,
    }
}

async fn read_bytes(socket: &mut TcpStream, len: usize) -> Vec<u8> {
    let mut bytes = vec![0; len];
    timeout(WAIT, socket.read_exact(&mut bytes))
        .await
        .unwrap_or_else(|error| panic!("wait for {len} packet bytes: {error}"))
        .unwrap_or_else(|error| panic!("read {len} packet bytes: {error}"));
    bytes
}

fn movement(index: u8, facing: u8) -> [u8; 8] {
    [0xc1, 8, 0xd3, 0, index, 141, 74, facing]
}

fn begin_three_steps(world: &WorldHandle, player: PlayerId) {
    let path = Path {
        from: Cell { x: 141, y: 74 },
        steps: vec![Direction::East; 3],
        facing: Direction::North,
    };
    assert!(world.send(ToWorld::Walk { player, path }).is_ok());
    assert!(world.send(ToWorld::Time(Duration::ZERO)).is_ok());
    assert!(world.send(ToWorld::Time(Duration::from_millis(300))).is_ok());
}

const FIRST_STEP: PlayerPosition = PlayerPosition {
    map: MapNumber(0),
    cell: Cell { x: 142, y: 74 },
    facing: Direction::East,
};

#[tokio::test]
async fn a_walk_from_received_too_early_is_refused_on_a_later_turn() {
    let mut server = Server::start().await;
    let (player, _socket) = server.enter("Alice", 1).await;
    server
        .world
        .send(ToWorld::Walk {
            player,
            path: Path {
                from: Cell { x: 141, y: 74 },
                steps: vec![Direction::East; 2],
                facing: Direction::East,
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();

    server
        .world
        .send(ToWorld::WalkFrom {
            player,
            player_index: 1,
            received: Duration::from_millis(150),
            path: Path {
                from: FIRST_STEP.cell,
                steps: vec![Direction::North],
                facing: Direction::North,
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(300))).unwrap();
    server.world.send(ToWorld::Time(Duration::from_millis(600))).unwrap();
    assert_eq!(server.world.position(player).await, Some(FIRST_STEP));
    server.stop().await;
}

#[tokio::test]
async fn reading_the_current_position_lets_the_walk_finish() {
    let mut server = Server::start().await;
    let (player, _socket) = server.enter("Alice", 1).await;
    begin_three_steps(&server.world, player);
    assert_eq!(server.world.position(player).await, Some(FIRST_STEP));

    server.world.send(ToWorld::Time(Duration::from_millis(900))).unwrap();
    assert_eq!(
        server.world.position(player).await,
        Some(PlayerPosition {
            map: MapNumber(0),
            cell: Cell { x: 144, y: 74 },
            facing: Direction::North,
        })
    );
    server.stop().await;
}

#[tokio::test]
async fn an_exit_stops_at_the_reached_cell_until_the_save_finishes() {
    let mut server = Server::start().await;
    let (_, mut observer) = server.enter("Alice", 1).await;
    let (player, mut socket) = server.enter("Bobby", 2).await;
    read_bytes(&mut observer, 49).await;
    read_bytes(&mut socket, 49).await;
    begin_three_steps(&server.world, player);
    let announced = [0xc1, 8, 0xd3, 0, 2, 144, 74, 0x10];
    assert_eq!(read_bytes(&mut socket, 8).await, announced);
    assert_eq!(read_bytes(&mut observer, 8).await, announced);
    return_walk(&server.world, player, 2, FIRST_STEP.cell, Direction::North);

    assert_eq!(server.world.stop_for_exit(player).await, Some(FIRST_STEP));
    assert_eq!(read_bytes(&mut observer, 8).await, [0xc1, 8, 0xd3, 0, 2, 142, 74, 0x30]);
    for _ in 0..3 {
        return_walk(&server.world, player, 2, FIRST_STEP.cell, Direction::South);
    }
    server.world.send(ToWorld::Time(Duration::from_secs(1))).unwrap();
    assert_eq!(server.world.position(player).await, Some(FIRST_STEP));
    assert_eq!(server.world.stop_for_exit(player).await, Some(FIRST_STEP));
    assert_eq!(server.world.players(), ["Alice", "Bobby"]);

    assert!(server.finish_exit(player).await);
    assert_eq!(read_bytes(&mut socket, 5).await, [0xc1, 5, 0xf1, 0x02, 1]);
    assert_eq!(read_bytes(&mut observer, 6).await, [0xc1, 6, 0x14, 1, 0, 2]);
    assert_eq!(server.world.position(player).await, None);
    assert_eq!(server.world.stop_for_exit(player).await, None);
    server.stop().await;
}

#[tokio::test]
async fn a_walk_already_in_the_inbox_behind_an_exit_cannot_change_the_final_position() {
    let mut server = Server::start().await;
    let (player, _socket) = server.enter("Alice", 1).await;
    let (other, _other_socket) = server.enter("Bobby", 2).await;
    let count = server.world.subscribe_player_count();
    let (reply, stopped) = oneshot::channel();
    {
        // Hold up Bobby's departure so the walk is accepted before Alice's stop is processed.
        let _pause = count.borrow();
        server.world.send(ToWorld::Leave { player: other }).unwrap();
        server.world.send(ToWorld::StopForExit { player, reply }).unwrap();
        server.walk(player, Direction::South);
        server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    }
    let position = stopped.await.unwrap();
    assert_eq!(position.facing, Direction::NorthEast);
    assert_eq!(server.world.position(player).await, Some(position));
    server.stop().await;
}

#[tokio::test]
async fn a_detached_player_cannot_reconnect_during_the_final_save() {
    let mut server = Server::start().await;
    let (player, _socket) = server.enter("Alice", 1).await;
    assert_eq!(server.world.detach(player).await, Some(false));
    let position = server.world.stop_for_exit(player).await.unwrap();
    let (_returned, outbox) = server.connect().await;
    assert_eq!(server.world.reattach(player, 2, outbox, |_, _| true).await, None);
    assert_eq!(server.world.stop_for_exit(player).await, Some(position));
    server.world.send(ToWorld::Leave { player }).unwrap();
    assert_eq!(server.world.position(player).await, None);
    server.stop().await;
}

#[tokio::test]
async fn disconnecting_during_the_final_save_does_not_reopen_the_character() {
    let mut server = Server::start().await;
    let (player, _socket) = server.enter("Alice", 1).await;
    begin_three_steps(&server.world, player);
    assert_eq!(server.world.stop_for_exit(player).await, Some(FIRST_STEP));
    assert_eq!(server.world.detach(player).await, Some(false));
    let (_returned, outbox) = server.connect().await;
    assert_eq!(server.world.reattach(player, 2, outbox, |_, _| true).await, None);
    assert_eq!(server.world.position(player).await, Some(FIRST_STEP));

    assert!(!server.finish_exit(player).await);
    assert_eq!(server.world.position(player).await, None);
    server.stop().await;
}

#[tokio::test]
async fn a_disconnected_player_stops_walking_and_returns_at_the_last_step() {
    let mut server = Server::start().await;
    let count = server.world.subscribe_player_count();
    let (_, mut observer) = server.enter("Alice", 1).await;
    let (socket, outbox) = server.connect().await;
    let (entered, player) = oneshot::channel();
    server
        .world
        .send(ToWorld::Enter {
            arrival: arrival("Bobby"),
            player_index: 2,
            outbox: outbox.clone(),
            entered,
        })
        .unwrap();
    let player = timeout(WAIT, player).await.unwrap().unwrap().unwrap();
    read_bytes(&mut observer, 49).await;
    server
        .world
        .send(ToWorld::Walk {
            player,
            path: Path {
                from: Cell { x: 141, y: 74 },
                steps: vec![Direction::East, Direction::East],
                facing: Direction::East,
            },
        })
        .unwrap();
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut observer, 8).await, [0xc1, 8, 0xd3, 0, 2, 143, 74, 0x30]);
    server.world.send(ToWorld::Time(Duration::from_millis(300))).unwrap();
    wait_for_turn(&server.world, 2).await;
    outbox.close();
    drop(socket);
    assert_eq!(server.world.detach(player).await, Some(false));
    assert_eq!(*count.borrow(), 2);
    assert_eq!(read_bytes(&mut observer, 8).await, [0xc1, 8, 0xd3, 0, 2, 142, 74, 0x30]);
    server.world.send(ToWorld::Time(Duration::from_secs(1))).unwrap();

    let (mut returned, new_outbox) = server.connect().await;
    let position = server.world.reattach(player, 3, new_outbox, |_, _| true).await.unwrap();
    assert_eq!(*count.borrow(), 2);
    assert_eq!(position.cell, Cell { x: 142, y: 74 });
    assert_eq!(&read_bytes(&mut returned, 49).await[3..7], &[0x12, 1, 0, 1]);
    return_walk(&server.world, player, 2, position.cell, Direction::North);
    return_walk(&server.world, player, 3, position.cell, Direction::West);
    server.world.send(ToWorld::Time(Duration::from_secs(1))).unwrap();
    assert_eq!(read_bytes(&mut observer, 8).await, [0xc1, 8, 0xd3, 0, 2, 142, 74, 0x70]);
    assert_eq!(read_bytes(&mut returned, 8).await, [0xc1, 8, 0xd3, 0, 3, 142, 74, 0x70]);
    server.stop().await;
}

fn return_walk(world: &WorldHandle, player: PlayerId, player_index: u16, from: Cell, facing: Direction) {
    assert!(
        world
            .send(ToWorld::WalkFrom {
                player,
                player_index,
                received: Duration::from_secs(1),
                path: Path {
                    from,
                    steps: vec![],
                    facing,
                },
            })
            .is_ok()
    );
}

#[tokio::test]
async fn a_returning_connection_receives_the_entry_and_inventory_before_the_view() {
    let mut server = Server::start().await;
    let (_, _observer) = server.enter("Alice", 1).await;
    let (player, _old_socket) = server.enter("Bobby", 2).await;
    assert_eq!(server.world.detach(player).await, Some(false));

    let (mut returned, new_outbox) = server.connect().await;
    let position = server
        .world
        .reattach(player, 3, new_outbox, |reentry, output| {
            let position = reentry.position;
            output
                .push_all(vec![
                    Packet::short(0xf3, &[0x03, position.cell.x, position.cell.y]).unwrap(),
                    Packet::short(0xf3, &[0x10, 0]).unwrap(),
                ])
                .is_ok()
        })
        .await
        .unwrap();
    assert_eq!(position.cell, Cell { x: 141, y: 74 });
    assert_eq!(
        read_bytes(&mut returned, 11).await,
        [0xc1, 6, 0xf3, 0x03, 141, 74, 0xc1, 5, 0xf3, 0x10, 0]
    );
    assert_eq!(&read_bytes(&mut returned, 49).await[3..7], &[0x12, 1, 0, 1]);
    server.stop().await;
}

#[tokio::test]
async fn a_world_that_panics_ends_as_world_panicked() {
    let mut server = Server::start().await;
    let (alice, _socket) = server.enter("Alice", 1).await;
    server.world.detach(alice).await.unwrap();
    let (_new_socket, outbox) = server.connect().await;
    let failure = mu_world::supervision::watch_world(server.world.clone(), WAIT).expect("start the watchdog");
    let crash = server
        .world
        .reattach(alice, 2, outbox, |_, _| panic!("interrupted return"));
    let (ending, response) = tokio::join!(failure, crash);
    assert_eq!(ending, mu_world::supervision::Failure::WorldPanicked);
    assert!(response.is_none());
    assert!(server.thread.join().is_err());
    server.shutdown.cancel();
    server.service.await.unwrap();
}

#[tokio::test]
async fn a_stuck_reattachment_is_named_before_it_returns() {
    let mut server = Server::start().await;
    let (alice, _socket) = server.enter("Alice", 1).await;
    server.world.detach(alice).await.unwrap();
    let (_new_socket, outbox) = server.connect().await;
    let (release, unblock) = std::sync::mpsc::channel();
    let handle = server.world.clone();
    let (started, blocked) = oneshot::channel();
    let reconnect = tokio::spawn(async move {
        handle
            .reattach(alice, 2, outbox, move |_, _| {
                let _ = started.send(());
                let _ = unblock.recv_timeout(WAIT);
                false
            })
            .await
    });
    blocked.await.unwrap();
    let ending = mu_world::supervision::watch_world(server.world.clone(), Duration::from_millis(75))
        .expect("start the watchdog")
        .await;
    assert_eq!(
        ending,
        mu_world::supervision::Failure::WorldStalled {
            last_message: "reattach"
        }
    );
    release.send(()).unwrap();
    reconnect.await.unwrap();
    server.stop().await;
}

#[tokio::test]
async fn two_observers_keep_the_world_index_when_the_walker_reconnects() {
    let mut server = Server::start().await;
    let (_, mut alice) = server.enter("Alice", 1).await;
    let (_, mut bobby) = server.enter("Bobby", 2).await;
    let (player, old) = server.enter("Carol", 3).await;
    read_bytes(&mut alice, 98).await;
    read_bytes(&mut bobby, 98).await;
    assert_eq!(server.world.detach(player).await, Some(false));
    drop(old);
    let (mut returned, outbox) = server.connect().await;
    let position = server.world.reattach(player, 4, outbox, |_, _| true).await.unwrap();
    assert_eq!(&read_bytes(&mut returned, 93).await[..5], &[0xc2, 0, 93, 0x12, 2]);
    return_walk(&server.world, player, 4, position.cell, Direction::East);
    server.world.send(ToWorld::Time(Duration::ZERO)).unwrap();
    assert_eq!(read_bytes(&mut returned, 8).await, movement(4, 0x30));
    assert_eq!(read_bytes(&mut alice, 8).await, movement(3, 0x30));
    assert_eq!(read_bytes(&mut bobby, 8).await, movement(3, 0x30));
    server.stop().await;
}

#[tokio::test]
async fn cancelling_a_queued_return_releases_the_session_even_if_the_world_is_stuck() {
    let mut server = Server::start().await;
    let (alice, _socket) = server.enter("Alice", 1).await;
    server.world.detach(alice).await.unwrap();
    let (bob, _other) = server.enter("Bobby", 2).await;
    let (_returning, outbox) = server.connect().await;
    let (guard, mut released) = oneshot::channel::<()>();
    let count = server.world.subscribe_player_count();
    {
        // Hold the preceding departure so the return cannot run.
        let _pause = count.borrow();
        server.world.send(ToWorld::Leave { player: bob }).unwrap();
        let mut returning = Box::pin(server.world.reattach(alice, 3, outbox, move |_, _| {
            drop(guard);
            true
        }));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(returning.as_mut().poll(&mut context).is_pending());
        drop(returning);
        assert_eq!(released.try_recv(), Err(oneshot::error::TryRecvError::Closed));
    }
    server.stop().await;
}

async fn walk_at_view_boundary(received: Duration, origin_x: u8) -> (Server, PlayerId, TcpStream, TcpStream) {
    let mut world = open_world();
    world.set_walk_arrival_margin(Duration::from_millis(50));
    let mut server = Server::start_with_world(world, TextEncoding::Windows1252, service()).await;
    let (player, walker) = server.enter("Walker", 1).await;
    let mut observer = arrival("Observer");
    observer.cell.x = 157;
    let (socket, outbox) = server.connect().await;
    let (entered, present) = oneshot::channel();
    server
        .world
        .send(ToWorld::Enter {
            arrival: observer,
            player_index: 2,
            outbox,
            entered,
        })
        .unwrap_or_else(|error| panic!("send observer arrival: {error}"));
    timeout(WAIT, present)
        .await
        .unwrap_or_else(|error| panic!("wait for observer: {error}"))
        .unwrap_or_else(|error| panic!("world dropped observer reply: {error}"))
        .unwrap_or_else(|error| panic!("world rejected observer: {error}"));
    server
        .world
        .send(ToWorld::Walk {
            player,
            path: Path {
                from: Cell { x: 141, y: 74 },
                steps: vec![Direction::East],
                facing: Direction::South,
            },
        })
        .unwrap_or_else(|error| panic!("send initial walk: {error}"));
    server
        .world
        .send(ToWorld::Time(Duration::from_millis(33)))
        .unwrap_or_else(|error| panic!("send initial turn: {error}"));
    server
        .world
        .send(ToWorld::WalkFrom {
            player,
            player_index: 1,
            received,
            path: Path {
                from: Cell { x: origin_x, y: 74 },
                steps: vec![Direction::North],
                facing: Direction::West,
            },
        })
        .unwrap_or_else(|error| panic!("send replacement walk: {error}"));
    server
        .world
        .send(ToWorld::Time(Duration::from_millis(350)))
        .unwrap_or_else(|error| panic!("send replacement turn: {error}"));
    (server, player, walker, socket)
}

#[tokio::test]
async fn a_late_turn_announces_the_completed_step_before_the_new_walk() {
    check_late_walk(Duration::from_millis(320), 142).await;
}

#[tokio::test]
async fn a_walk_received_at_the_step_deadline_is_applied_after_the_appearance() {
    check_late_walk(Duration::from_millis(333), 142).await;
}

#[tokio::test]
async fn a_walk_from_the_recent_cell_is_applied_after_the_appearance() {
    check_late_walk(Duration::from_millis(320), 141).await;
}

async fn check_late_walk(received: Duration, origin_x: u8) {
    let (server, player, _walker, mut observer) = walk_at_view_boundary(received, origin_x).await;
    check_completed_step(&mut observer).await;
    assert_eq!(read_bytes(&mut observer, 8).await, [0xc1, 8, 0xd3, 0, 1, 142, 73, 0x70]);

    check_replacement_step_time(&server.world, player).await;
    server.stop().await;
}

async fn check_replacement_step_time(world: &WorldHandle, player: PlayerId) {
    assert!(world.send(ToWorld::Time(Duration::from_millis(649))).is_ok());
    assert_eq!(
        world.position(player).await.map(|p| p.cell),
        Some(Cell { x: 142, y: 74 })
    );
    assert!(world.send(ToWorld::Time(Duration::from_millis(650))).is_ok());
    assert_eq!(
        world.position(player).await,
        Some(PlayerPosition {
            map: MapNumber(0),
            cell: Cell { x: 142, y: 73 },
            facing: Direction::West,
        })
    );
}

async fn check_completed_step(observer: &mut TcpStream) {
    let appearance = read_bytes(observer, 49).await;
    assert_eq!(&appearance[3..9], &[0x12, 1, 0, 1, 142, 74]);
    assert_eq!(&appearance[43..45], &[142, 74]);
    assert_eq!(appearance[45] >> 4, 5);
}

#[tokio::test]
async fn a_late_turn_keeps_the_first_appearance_when_the_walk_is_refused() {
    let (server, player, mut walker, mut observer) = walk_at_view_boundary(Duration::from_millis(250), 142).await;
    check_completed_step(&mut observer).await;
    assert_eq!(read_bytes(&mut walker, 8).await, [0xc1, 8, 0xd3, 0, 1, 142, 74, 0x50]);
    read_bytes(&mut walker, 49).await;
    assert_eq!(read_bytes(&mut walker, 8).await, [0xc1, 8, 0xd3, 0, 1, 142, 74, 0x50]);
    assert_eq!(server.world.position(player).await.unwrap().facing, Direction::South);
    server.stop().await;
}

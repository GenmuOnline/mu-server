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
mod credentials;
#[path = "../../../tests/shared/wire.rs"]
mod wire;

mod admission;
mod creation;
mod facing;
mod moves;
mod periodic;
mod reconcile;
mod reentry;
mod vaults;

const WAIT: Duration = Duration::from_secs(10);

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
    let (bob, target, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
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
        index: target,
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
    let (_, returned_index, _) = server.presence.trade_connection_for_test("Squire").await.unwrap();
    send(
        &mut first,
        Packet::encrypted_short(0x36, &returned_index.to_be_bytes()).unwrap(),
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
    let (server, simulation, address, _) = start_with_admission(pool.clone(), 65_536, config, registry)
        .await
        .unwrap();
    let mut first = login(address, "Player", 1).await;
    send(&mut first, Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut first).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    sqlx::query("INSERT INTO items (character_id, location, slot, definition, level, durability) SELECT id, 'inventory', 0, 'kris', 0, 20 FROM characters WHERE name = 'Knight'").execute(&pool).await.unwrap();
    reentry::select_knight(&mut first).await.unwrap();
    let mut second = login(address, "Other", 1).await;
    send(&mut second, Packet::short(0xf3, b"\x01Squire\0\0\0\0\x10").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..5], &[0xf3, 1, 1]);
    send(&mut second, Packet::short(0xf3, b"\x03Squire\0\0\0\0").unwrap()).await;
    assert_eq!(&receive(&mut second).await.as_bytes()[2..4], &[0xf3, 3]);
    assert_eq!(&receive(&mut second).await.as_bytes()[3..5], &[0xf3, 0x10]);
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
    assert!(world.accept_reserved_trade(bob, b_index, b_outbox, reservation).await);
    send(&mut first, Packet::encrypted_short(0x23, &[133, 127, 12]).unwrap()).await;
    assert_eq!(receive_code(&mut first, 0x23).await.as_bytes()[3], 0);
    assert_eq!(move_kris(&mut first).await, 0xff);
    assert!(world.cancel_trade_bound(alice, a_index, a_outbox).await);
    assert_eq!(move_kris(&mut first).await, 0);
    assert_eq!(server.presence.trade_reserved_for_test("Knight").await, Some(false));
    assert_eq!(server.presence.trade_reserved_for_test("Squire").await, Some(false));
    drop(first);
    drop(second);
    server.stop(WAIT).await;
    assert!(simulation.stop().await);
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
    let (server, simulation, address, _) = start(pool, 65_536).await.unwrap();
    let mut client = login(address, "Player", 1).await;
    let create = Packet::short(0xf3, b"\x01Knight\0\0\0\0\x10").unwrap();
    send(&mut client, create).await;
    assert_eq!(&receive(&mut client).await.as_bytes()[2..5], &[0xf3, 1, 1]);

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
    assert_eq!(simulation.handle.players(), ["Knight"]);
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

async fn send(client: &mut wire::Wire, request: Packet) {
    let packet = client
        .encode(request)
        .unwrap_or_else(|e| panic!("encoding the request failed: {e}"));
    assert!(client.write(packet.as_bytes()).await.is_ok());
}

async fn receive(client: &mut wire::Wire) -> Packet {
    match timeout(WAIT, client.next()).await {
        Ok(Ok(Some(packet))) => packet,
        response => panic!("expected a world packet, got {response:?}"),
    }
}

async fn login(address: SocketAddr, name: &str, result: u8) -> wire::Wire {
    let mut client = wire::Wire::connect(address, true, None)
        .await
        .unwrap_or_else(|e| panic!("connection failed: {e}"));
    assert_eq!(receive(&mut client).await.code(), 0xf1);
    let request = wire::login_packet(name, credentials::PASSWORD, b"10209", true);
    send(&mut client, request).await;
    assert_eq!(receive(&mut client).await.as_bytes(), [0xc1, 5, 0xf1, 1, result]);
    client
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
    mut config: super::Config,
    registry: watch::Sender<Presence>,
) -> Result<(Server, Simulation, SocketAddr, storage::AccountId), Box<dyn std::error::Error>> {
    config.limits.outbox_bytes = outbox_bytes;
    assert!(config.client.obfuscation);
    config.client.listen = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let (database, run) = announced_world(&pool, &config).await?;
    let mut generation = config.load_generation()?;
    let layouts: Vec<_> = generation
        .items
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
    let moves = GameServices::prepare_moves(&config, &generation)?;
    // Make the walking acknowledgement mark a completed step.
    for map in generation.maps.values_mut() {
        map.step = Duration::ZERO;
    }
    let simulation = Simulation::start(&config, &mut generation)?;
    let world = simulation.handle.clone();
    let game = GameServices::new(&config, &generation, database.clone(), world.clone(), moves)?;
    let services = Services::new(&config, registry, database, (world, run), Arc::new(game));
    let server = Server::start(&config, services, Stats::default())?;
    Ok((server, simulation, config.client.listen, account))
}

use std::sync::Arc;
use std::time::Duration;

use mu_login::directory::WorldState;
use protocol::{ClientLayer, LayerError, Packet, Plain};
use runtime::{CloseReason, Limits};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpSocket;
use tokio::time::sleep;

use crate::support::{
    Client, LIST_REQUEST, PLAIN_LIST_OF_WORLD_0, SELECT_WORLD_0, TestServer, UNKNOWN_REQUEST, WORLD_0_ADDRESS, limits,
    open_world_0, wait_until, world,
};

const SELECT_WORLD_1: [u8; 6] = [0xC1, 0x06, 0xF4, 0x03, 0x01, 0x00];
const NOT_HTTP_BUT_LOOKS_LIKE_IT: &[u8] = b"GET / HTTP/1.1\r\n\r\n";

async fn server_with(limits: Limits) -> TestServer {
    TestServer::start(Arc::new(Plain), limits, open_world_0()).await
}

#[tokio::test]
async fn garbage_closes_only_that_connection() {
    let server = server_with(limits()).await;
    let mut well_behaved = Client::greeted(server.address).await;
    let mut sender_of_garbage = Client::greeted(server.address).await;
    sender_of_garbage.send(NOT_HTTP_BUT_LOOKS_LIKE_IT).await;
    sender_of_garbage.expect_closed().await;
    well_behaved.send(&LIST_REQUEST).await;
    well_behaved.expect(&PLAIN_LIST_OF_WORLD_0).await;
    assert_eq!(server.stats.closed(CloseReason::BadPacket), 1);
}

#[tokio::test]
async fn an_impossible_length_closes_the_connection() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&[0xC2, 0xFF, 0xFF, 0xF4]).await;
    client.expect_closed().await;
}

#[tokio::test]
async fn one_address_cannot_take_every_place() {
    let server = server_with(Limits {
        connections_per_address: 2,
        ..limits()
    })
    .await;
    let _first = Client::greeted(server.address).await;
    let _second = Client::greeted(server.address).await;
    Client::connect(server.address).await.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::TooManyConnections), 1);
}

#[tokio::test]
async fn the_total_of_places_is_limited_too() {
    let server = server_with(Limits {
        connections: 1,
        ..limits()
    })
    .await;
    let _first = Client::greeted(server.address).await;
    Client::connect(server.address).await.expect_closed().await;
}

#[tokio::test]
async fn a_closed_connection_frees_its_place() {
    let server = server_with(Limits {
        connections_per_address: 1,
        ..limits()
    })
    .await;
    drop(Client::greeted(server.address).await);
    wait_until(|| server.stats.connections() == 0).await;
    Client::greeted(server.address).await;
}

#[tokio::test]
async fn a_flood_of_requests_is_cut() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&UNKNOWN_REQUEST.repeat(21)).await;
    client.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::TooManyRequests), 1);
}

#[tokio::test]
async fn requests_within_the_limit_are_all_answered() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST.repeat(20)).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0.repeat(20)).await;
}

#[tokio::test]
async fn a_request_split_in_two_is_answered_once() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST[..2]).await;
    sleep(Duration::from_millis(50)).await;
    client.send(&LIST_REQUEST[2..]).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
    client.expect_silence().await;
}

#[tokio::test]
async fn two_requests_in_one_write_are_answered_in_order() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    client
        .send(&[LIST_REQUEST.as_slice(), SELECT_WORLD_0.as_slice()].concat())
        .await;
    client
        .expect(&[PLAIN_LIST_OF_WORLD_0.as_slice(), WORLD_0_ADDRESS.as_slice()].concat())
        .await;
}

#[tokio::test(start_paused = true)]
async fn an_unavailable_world_does_not_renew_the_idle_limit() {
    let worlds = vec![world(0, WorldState::Open { load: 0 }), world(1, WorldState::Closed)];
    let server = TestServer::start(Arc::new(Plain), limits(), worlds).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client
        .expect(&[0xC2, 0x00, 0x0F, 0xF4, 0x06, 0x00, 0x02, 0, 0, 0, 0, 1, 0, 128, 0])
        .await;
    sleep(Duration::from_secs(170)).await;
    client.send(&SELECT_WORLD_1).await;
    sleep(Duration::from_secs(11)).await;
    client.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::Idle), 1);
}

#[tokio::test]
async fn the_server_keeps_accepting_after_closing_many() {
    let server = server_with(limits()).await;
    for _ in 0..1000 {
        let mut client = Client::greeted(server.address).await;
        client.send(NOT_HTTP_BUT_LOOKS_LIKE_IT).await;
        client.expect_closed().await;
    }
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
}

#[tokio::test(start_paused = true)]
async fn a_connection_that_never_asks_is_closed_after_30_seconds() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    sleep(Duration::from_secs(31)).await;
    client.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::NeverAsked), 1);
}

#[tokio::test(start_paused = true)]
async fn a_connection_gets_the_whole_30_seconds_to_ask() {
    let server = server_with(limits()).await;
    let mut client = Client::greeted(server.address).await;
    sleep(Duration::from_secs(29)).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
}

#[tokio::test(start_paused = true)]
async fn a_client_that_does_not_read_does_not_hold_the_rest() {
    let write_limit = Duration::from_secs(5);
    let server = server_with(Limits {
        requests_per_second: u32::MAX,
        write: write_limit,
        ..limits()
    })
    .await;
    let socket = TcpSocket::new_v4().expect("socket");
    socket.set_recv_buffer_size(1024).expect("small receive buffer");
    let stream = socket.connect(server.address).await.expect("connect");
    let (_never_read, mut writer) = stream.into_split();
    tokio::spawn(async move { writer.write_all(&LIST_REQUEST.repeat(600_000)).await });
    let mut other = Client::greeted(server.address).await;
    sleep(write_limit * 2).await;
    other.send(&LIST_REQUEST).await;
    other.expect(&PLAIN_LIST_OF_WORLD_0).await;
    assert_eq!(server.stats.closed(CloseReason::WriteTimeout), 1);
}

#[tokio::test]
async fn shutdown_closes_everyone_and_returns() {
    let server = server_with(limits()).await;
    let mut first = Client::greeted(server.address).await;
    let mut second = Client::greeted(server.address).await;
    let stats = server.stats.clone();
    server.stop().await;
    first.expect_closed().await;
    second.expect_closed().await;
    assert_eq!(stats.closed(CloseReason::Shutdown), 2);
}

struct RefusesToSend;

impl ClientLayer for RefusesToSend {
    fn inbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Ok(packet)
    }

    fn outbound(&self, packet: Packet) -> Result<Packet, LayerError> {
        Err(LayerError::Malformed { code: packet.code() })
    }
}

#[tokio::test]
async fn a_reply_the_server_cannot_send_is_not_counted_as_the_clients_fault() {
    let server = TestServer::start(Arc::new(RefusesToSend), limits(), open_world_0()).await;
    Client::connect(server.address).await.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::CannotSend), 1);
    assert_eq!(server.stats.closed(CloseReason::BadPacket), 0);
}

use std::sync::Arc;
use std::time::Duration;

use mu_login::directory::WorldState;
use protocol::Plain;
use runtime::{CloseReason, Limits};
use tokio::time::sleep;

use crate::support::{
    Client, HELLO, LIST_REQUEST, PLAIN_LIST_OF_WORLD_0, SELECT_WORLD_0, SELECT_WORLD_1, TestServer, UNKNOWN_REQUEST,
    WORLD_0_ADDRESS, limits, open_world_0, world,
};

const WRONG_LAUNCHER: [u8; 6] = [0xC1, 0x06, 0x05, 0x00, 0x5F, 0x01];
const RIGHT_LAUNCHER: [u8; 6] = [0xC1, 0x06, 0x05, 0x00, 0x61, 0x02];
const LAUNCHER_ACCEPTED: [u8; 4] = [0xC1, 0x04, 0x02, 0x00];
const ENTER_GAME: [u8; 6] = [0xC1, 0x06, 0xA9, 0x20, 0x9C, 0x2F];
const RELOAD_ORDER: [u8; 3] = [0xC1, 0x03, 0x10];
const DUMP_ORDER: [u8; 3] = [0xC1, 0x03, 0x11];

async fn plain_server() -> TestServer {
    TestServer::start(Arc::new(Plain), limits(), open_world_0()).await
}

#[cfg(feature = "obfuscation")]
mod recorded {
    use std::path::Path;

    use super::*;
    use crate::support::hex;
    use obfuscation::LoginLayer;
    use serde_json::Value;

    // The cases for requests that 1.02i never sends are not answered here (see docs/differences.md).
    const NOT_ANSWERED: [&str; 4] = [
        "old version request 01",
        "old version request 06",
        "old version request 07",
        "list request F4 04",
    ];
    fn conversations() -> Vec<Value> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/specs/evidencia/connectserver-wire.json");
        let text = std::fs::read_to_string(path).expect("the recorded conversations");
        let recorded: Value = serde_json::from_str(&text).expect("valid json");
        recorded["conversations"]
            .as_array()
            .expect("a list of conversations")
            .clone()
    }

    async fn replay(client: &mut Client, case: &str, step: &Value) {
        match (step["server"].as_str(), step["client"].as_str()) {
            (Some(bytes), _) => client.expect(&hex(bytes)).await,
            (_, Some(bytes)) => client.send(&hex(bytes)).await,
            _ => panic!("{case}: a step with neither side"),
        }
    }

    async fn replay_conversation(conversation: &Value) {
        let case = conversation["case"].as_str().expect("case name");
        // The recorded world had a load of 1, which the list carries in its byte 8.
        let worlds = vec![world(0, WorldState::Open { load: 1 })];
        let server = TestServer::start(Arc::new(LoginLayer), limits(), worlds).await;
        let mut client = Client::connect(server.address).await;
        for step in conversation["steps"].as_array().expect("steps") {
            replay(&mut client, case, step).await;
        }
        client.expect_silence().await;
        server.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn gives_the_bytes_the_original_gave() {
        let answered: Vec<Value> = conversations()
            .into_iter()
            .filter(|conversation| !NOT_ANSWERED.contains(&conversation["case"].as_str().expect("case name")))
            .collect();
        for conversation in &answered {
            replay_conversation(conversation).await;
        }
        assert_eq!(answered.len(), 7);
    }

    // connectserver.md: two bytes of code, then the load the client shows (100 full, 128 closed).
    #[tokio::test]
    async fn lists_a_full_and_a_closed_world_with_the_load_where_the_client_reads_it() {
        let worlds = vec![
            world(0, WorldState::Open { load: 0 }),
            world(1, WorldState::Full),
            world(2, WorldState::Closed),
        ];
        let server = TestServer::start(Arc::new(LoginLayer), limits(), worlds).await;
        let mut client = Client::greeted(server.address).await;
        client.send(&LIST_REQUEST).await;
        client.expect(&hex("C20012F40203 000000CC 010064CC 020080CC")).await;
    }
}

#[tokio::test]
async fn greets_on_connect() {
    let server = plain_server().await;
    Client::connect(server.address).await.expect(&HELLO).await;
}

#[tokio::test]
async fn lists_the_worlds_in_the_form_the_client_reads() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
}

#[tokio::test]
async fn gives_the_same_list_again_on_the_same_connection() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    for _ in 0..2 {
        client.send(&LIST_REQUEST).await;
        client.expect(&PLAIN_LIST_OF_WORLD_0).await;
    }
}

#[tokio::test]
async fn gives_the_address_of_the_chosen_world() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&SELECT_WORLD_0).await;
    client.expect(&WORLD_0_ADDRESS).await;
}

#[tokio::test(start_paused = true)]
async fn says_nothing_to_what_the_client_sends_on_entering_the_game() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&ENTER_GAME).await;
    client.expect_silence().await;
}

#[tokio::test]
async fn accepts_the_launcher_it_is_configured_for() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&RIGHT_LAUNCHER).await;
    client.expect(&LAUNCHER_ACCEPTED).await;
}

#[tokio::test]
async fn closes_on_another_launcher_version() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&WRONG_LAUNCHER).await;
    client.expect_closed().await;
    assert_eq!(server.stats.closed(CloseReason::Refused), 1);
}

#[tokio::test(start_paused = true)]
async fn lists_a_closed_world_as_closed_and_does_not_give_its_address() {
    let worlds = vec![world(0, WorldState::Open { load: 0 }), world(1, WorldState::Closed)];
    let server = TestServer::start(Arc::new(Plain), limits(), worlds).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    let list = [0xC2, 0x00, 0x0F, 0xF4, 0x06, 0x00, 0x02, 0, 0, 0, 0, 1, 0, 128, 0];
    client.expect(&list).await;
    client.send(&SELECT_WORLD_1).await;
    client.expect_silence().await;
}

#[tokio::test(start_paused = true)]
async fn gives_an_empty_list_when_there_are_no_worlds() {
    let server = TestServer::start(Arc::new(Plain), limits(), vec![]).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&[0xC2, 0x00, 0x07, 0xF4, 0x06, 0x00, 0x00]).await;
}

#[tokio::test]
async fn ignores_an_order_it_does_not_answer_and_keeps_the_connection() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&UNKNOWN_REQUEST).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
}

#[tokio::test]
async fn greets_twelve_connections_from_the_same_address() {
    let server = plain_server().await;
    let mut clients = Vec::new();
    for _ in 0..12 {
        clients.push(Client::greeted(server.address).await);
    }
}

#[tokio::test(start_paused = true)]
async fn keeps_a_connection_that_asked_for_179_seconds_of_silence() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
    sleep(Duration::from_secs(179)).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
}

#[tokio::test(start_paused = true)]
async fn closes_a_connection_that_asked_after_181_seconds_of_silence() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
    sleep(Duration::from_secs(181)).await;
    client.expect_closed().await;
}

#[tokio::test]
async fn shows_the_list_when_no_world_can_be_chosen() {
    let worlds = vec![world(0, WorldState::Closed), world(1, WorldState::Full)];
    let server = TestServer::start(Arc::new(Plain), limits(), worlds).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&LIST_REQUEST).await;
    let list = [0xC2, 0x00, 0x0F, 0xF4, 0x06, 0x00, 0x02, 0, 0, 128, 0, 1, 0, 100, 0];
    client.expect(&list).await;
}

#[tokio::test(start_paused = true)]
async fn ignores_the_orders_that_reload_and_dump_the_original_table() {
    let server = plain_server().await;
    let mut client = Client::greeted(server.address).await;
    client
        .send(&[RELOAD_ORDER.as_slice(), DUMP_ORDER.as_slice(), LIST_REQUEST.as_slice()].concat())
        .await;
    client.expect(&PLAIN_LIST_OF_WORLD_0).await;
    client.expect_silence().await;
}

// The original answers "busy" after 200 choices without a JoinServer notice.
#[tokio::test]
async fn never_answers_busy_however_many_times_a_world_is_chosen() {
    let unlimited = Limits {
        requests_per_second: u32::MAX,
        ..limits()
    };
    let server = TestServer::start(Arc::new(Plain), unlimited, open_world_0()).await;
    let mut client = Client::greeted(server.address).await;
    client.send(&SELECT_WORLD_0.repeat(201)).await;
    client.expect(&WORLD_0_ADDRESS.repeat(201)).await;
}

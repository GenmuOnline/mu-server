use std::net::SocketAddr;
use std::time::Duration;

use protocol::Packet;
use tokio::time::timeout;

use super::WAIT;

#[path = "../../shared/wire.rs"]
mod wire;
use wire::{Wire, login_packet};

pub(crate) struct Client(Wire);

impl Client {
    pub(crate) async fn connect(address: SocketAddr, obfuscated: bool) -> Self {
        Self(
            timeout(WAIT, Wire::connect(address, obfuscated, None))
                .await
                .unwrap()
                .unwrap(),
        )
    }

    pub(crate) async fn receive(&mut self) -> Packet {
        self.receive_within(WAIT).await
    }

    pub(crate) async fn receive_within(&mut self, timeout_after: Duration) -> Packet {
        timeout(timeout_after, self.next())
            .await
            .expect("a complete response within the deadline")
            .expect("a response before the connection closes")
    }

    pub(crate) async fn expect_closed(&mut self, limit: Duration) {
        let response = timeout(limit, self.next()).await.expect("the connection closes");
        assert!(response.is_none(), "unexpected packet: {response:?}");
    }

    pub(crate) async fn expect_silence(&mut self, limit: Duration) {
        let response = timeout(limit, self.next()).await;
        assert!(response.is_err(), "unexpected traffic or close: {response:?}");
    }

    pub(crate) async fn next(&mut self) -> Option<Packet> {
        self.0.next().await.expect("read from the world")
    }

    pub(crate) async fn send(&mut self, packet: Packet) {
        let encoded = self.0.encode(packet).expect("encode client packet");
        timeout(WAIT, self.0.write(encoded.as_bytes()))
            .await
            .expect("send before the deadline")
            .expect("send to the world");
    }

    pub(crate) async fn login(&mut self, account: &str, password: &[u8], version: &[u8; 5], encrypted: bool) {
        self.send(login_packet(account, password, version, encrypted)).await;
    }

    pub(crate) async fn expect_login_result(&mut self, result: u8) {
        assert_eq!(self.receive().await.as_bytes(), [0xc1, 5, 0xf1, 1, result]);
    }

    /// Every entry ends with the skill list; a character without skills gets an empty one.
    pub(crate) async fn expect_empty_skill_list(&mut self) {
        assert_eq!(self.receive().await.as_bytes(), [0xc1, 5, 0xf3, 0x11, 0]);
    }

    /// The inventory of an entry, consuming the empty skill list that follows it.
    pub(crate) async fn receive_inventory(&mut self) -> Packet {
        let inventory = self.receive().await;
        self.expect_empty_skill_list().await;
        inventory
    }

    pub(crate) async fn keepalive(&mut self, tick: u32) {
        let mut body = [0; 9];
        body[1..5].copy_from_slice(&tick.to_le_bytes());
        self.send(Packet::encrypted_short(0x0e, &body).unwrap()).await;
    }

    pub(crate) async fn repeat_clear(&mut self, packet: Packet, count: usize) {
        assert!(matches!(packet.kind(), protocol::Kind::C1 | protocol::Kind::C2));
        let encoded = self.0.encode(packet).expect("encode client packet");
        timeout(WAIT, self.0.write(&encoded.as_bytes().repeat(count)))
            .await
            .expect("send the burst before the deadline")
            .expect("send the burst to the world");
    }

    pub(crate) async fn expect_closed_after_traffic(&mut self, limit: Duration) {
        timeout(limit, async { while self.next().await.is_some() {} })
            .await
            .expect("the connection closes");
    }

    pub(crate) async fn expect_no_opcode(&mut self, opcode: u8, limit: Duration) {
        self.expect_none_of(&[opcode], limit).await;
    }

    /// Watches for all of them at once: a window per code would drop the others unseen.
    pub(crate) async fn expect_none_of(&mut self, opcodes: &[u8], limit: Duration) {
        let result = timeout(limit, async {
            while let Some(packet) = self.next().await {
                assert!(!opcodes.contains(&packet.code()), "unexpected packet: {packet:?}");
            }
        })
        .await;
        assert!(result.is_err(), "the connection closed");
    }

    pub(crate) async fn send_sequence<const COUNT: usize>(&mut self, packets: [Packet; COUNT]) {
        let mut wire = Vec::new();
        for packet in packets {
            let encoded = self.0.encode(packet).expect("encode client packet");
            wire.extend_from_slice(encoded.as_bytes());
        }
        timeout(WAIT, self.0.write(&wire))
            .await
            .expect("send the sequence before the deadline")
            .expect("send the sequence to the world");
    }
}

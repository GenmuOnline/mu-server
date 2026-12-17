use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::Duration;

use protocol::Packet;
use protocol::cipher::client::{Inbound, Outbound};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::WAIT;

pub(crate) struct Client {
    stream: TcpStream,
    pending: Vec<u8>,
    inbound: Inbound,
    outbound: Outbound,
    wire_xor: u8,
}

impl Client {
    pub(crate) async fn connect(address: SocketAddr, obfuscated: bool) -> Self {
        let stream = timeout(WAIT, TcpStream::connect(address)).await.unwrap().unwrap();
        Self {
            stream,
            pending: Vec::new(),
            inbound: Inbound::new(),
            outbound: Outbound::new(),
            wire_xor: if obfuscated { 0xaa } else { 0 },
        }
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

    async fn next(&mut self) -> Option<Packet> {
        loop {
            if let Some(packet) = self.take_packet() {
                return Some(self.inbound.open(packet).expect("decrypt the world response"));
            }
            let mut chunk = [0; 1024];
            match self.stream.read(&mut chunk).await {
                Ok(0) => break,
                Ok(count) => self
                    .pending
                    .extend(chunk[..count].iter().map(|byte| byte ^ self.wire_xor)),
                Err(error) if error.kind() == ErrorKind::ConnectionReset => break,
                Err(error) => panic!("read from the world: {error}"),
            }
        }
        assert!(self.pending.is_empty(), "the last packet was incomplete");
        None
    }

    fn take_packet(&mut self) -> Option<Packet> {
        let (length, code_at, make_packet) = frame(&self.pending)?;
        assert!(length > code_at, "packet length {length} has no opcode");
        let bytes = self.pending.get(..length)?;
        let packet = make_packet(bytes[code_at], &bytes[code_at + 1..]).expect("valid framed world response");
        self.pending.drain(..length);
        Some(packet)
    }

    pub(crate) async fn send(&mut self, packet: Packet) {
        let encoded = self.outbound.seal(packet).expect("encode client packet");
        timeout(WAIT, self.stream.write_all(encoded.as_bytes()))
            .await
            .expect("send before the deadline")
            .expect("send to the world");
    }

    pub(crate) async fn login(&mut self, account: &str, password: &[u8], version: &[u8; 5], encrypted: bool) {
        let mut body = vec![0x01];
        body.extend(credentials(account.as_bytes()));
        body.extend(credentials(password));
        body.extend([0; 4]);
        body.extend_from_slice(version);
        body.extend(b"MULORDSVERSAO102");
        let packet = if encrypted {
            Packet::encrypted_short(0xf1, &body)
        } else {
            Packet::short(0xf1, &body)
        };
        self.send(packet.expect("build the login request")).await;
    }

    pub(crate) async fn expect_login_result(&mut self, result: u8) {
        assert_eq!(self.receive().await.as_bytes(), [0xc1, 5, 0xf1, 1, result]);
    }

    pub(crate) async fn keepalive(&mut self, tick: u32) {
        let mut body = [0; 9];
        body[1..5].copy_from_slice(&tick.to_le_bytes());
        self.send(Packet::encrypted_short(0x0e, &body).unwrap()).await;
    }

    pub(crate) async fn repeat_clear(&mut self, packet: Packet, count: usize) {
        assert!(matches!(packet.kind(), protocol::Kind::C1 | protocol::Kind::C2));
        let encoded = self.outbound.seal(packet).expect("encode client packet");
        timeout(WAIT, self.stream.write_all(&encoded.as_bytes().repeat(count)))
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
        let result = timeout(limit, async {
            while let Some(packet) = self.next().await {
                assert_ne!(packet.code(), opcode, "unexpected packet: {packet:?}");
            }
        })
        .await;
        assert!(result.is_err(), "the connection closed");
    }

    pub(crate) async fn send_sequence<const COUNT: usize>(&mut self, packets: [Packet; COUNT]) {
        let mut wire = Vec::new();
        for packet in packets {
            let encoded = self.outbound.seal(packet).expect("encode client packet");
            wire.extend_from_slice(encoded.as_bytes());
        }
        timeout(WAIT, self.stream.write_all(&wire))
            .await
            .expect("send the sequence before the deadline")
            .expect("send the sequence to the world");
    }
}

type MakePacket = fn(u8, &[u8]) -> Result<Packet, protocol::PacketError>;

fn frame(bytes: &[u8]) -> Option<(usize, usize, MakePacket)> {
    let make_packet = match *bytes.first()? {
        0xc1 => Packet::short,
        0xc2 => Packet::long,
        0xc3 => Packet::encrypted_short,
        0xc4 => Packet::encrypted_long,
        header => panic!("unknown world response header {header:#04x}"),
    };
    let length = *bytes.get(1)?;
    match bytes[0] {
        0xc1 | 0xc3 => Some((usize::from(length), 2, make_packet)),
        _ => Some((
            usize::from(u16::from_be_bytes([length, *bytes.get(2)?])),
            3,
            make_packet,
        )),
    }
}

fn credentials(value: &[u8]) -> [u8; 10] {
    let mut padded = [0; 10];
    padded[..value.len()].copy_from_slice(value);
    for (byte, key) in padded.iter_mut().zip([0xfc, 0xcf, 0xab].into_iter().cycle()) {
        *byte ^= key;
    }
    padded
}

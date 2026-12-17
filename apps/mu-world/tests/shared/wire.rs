use std::io::{self, ErrorKind};
use std::net::SocketAddr;

use protocol::Packet;
use protocol::cipher::client::{Inbound, Outbound};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};

pub(crate) struct Wire {
    stream: TcpStream,
    pending: Vec<u8>,
    consumed: usize,
    inbound: Inbound,
    outbound: Outbound,
    wire_xor: u8,
}

impl Wire {
    pub(crate) async fn connect(
        address: SocketAddr,
        obfuscated: bool,
        receive_buffer: Option<u32>,
    ) -> io::Result<Self> {
        let socket = match address {
            SocketAddr::V4(_) => TcpSocket::new_v4()?,
            SocketAddr::V6(_) => TcpSocket::new_v6()?,
        };
        if let Some(size) = receive_buffer {
            socket.set_recv_buffer_size(size)?;
        }
        let stream = socket.connect(address).await?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            pending: Vec::new(),
            consumed: 0,
            inbound: Inbound::new(),
            outbound: Outbound::new(),
            wire_xor: if obfuscated { 0xaa } else { 0 },
        })
    }

    pub(crate) async fn next(&mut self) -> io::Result<Option<Packet>> {
        loop {
            if let Some(packet) = self.take_packet()? {
                return self.inbound.open(packet).map(Some).map_err(io::Error::other);
            }
            self.pending.drain(..self.consumed);
            self.consumed = 0;
            let mut chunk = [0; 8192];
            match self.stream.read(&mut chunk).await {
                Ok(0) => break,
                Ok(count) => self
                    .pending
                    .extend(chunk[..count].iter().map(|byte| byte ^ self.wire_xor)),
                Err(error) if error.kind() == ErrorKind::ConnectionReset => break,
                Err(error) => return Err(error),
            }
        }
        if self.pending.is_empty() {
            Ok(None)
        } else {
            Err(io::Error::new(ErrorKind::UnexpectedEof, "incomplete world packet"))
        }
    }

    fn take_packet(&mut self) -> io::Result<Option<Packet>> {
        let bytes = &self.pending[self.consumed..];
        let Some((length, code_at, make_packet)) = frame(bytes)? else {
            return Ok(None);
        };
        if length <= code_at {
            return Err(io::Error::new(ErrorKind::InvalidData, "world packet has no opcode"));
        }
        let Some(bytes) = bytes.get(..length) else {
            return Ok(None);
        };
        let packet = make_packet(bytes[code_at], &bytes[code_at + 1..]).map_err(io::Error::other)?;
        self.consumed += length;
        Ok(Some(packet))
    }

    pub(crate) fn encode(&mut self, packet: Packet) -> io::Result<Packet> {
        self.outbound.seal(packet).map_err(io::Error::other)
    }

    pub(crate) async fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes).await
    }
}

type MakePacket = fn(u8, &[u8]) -> Result<Packet, protocol::PacketError>;

fn frame(bytes: &[u8]) -> io::Result<Option<(usize, usize, MakePacket)>> {
    let &[header, length, ref rest @ ..] = bytes else {
        return Ok(None);
    };
    let length_with_tail = rest
        .first()
        .map(|&tail| usize::from(u16::from_be_bytes([length, tail])));
    let (length, code_at, make_packet): (Option<usize>, usize, MakePacket) = match header {
        0xc1 => (Some(usize::from(length)), 2, Packet::short),
        0xc2 => (length_with_tail, 3, Packet::long),
        0xc3 => (Some(usize::from(length)), 2, Packet::encrypted_short),
        0xc4 => (length_with_tail, 3, Packet::encrypted_long),
        _ => return Err(io::Error::new(ErrorKind::InvalidData, "unknown world packet header")),
    };
    Ok(length.map(|length| (length, code_at, make_packet)))
}

pub(crate) fn login_packet(account: &str, password: &[u8], version: &[u8; 5], encrypted: bool) -> Packet {
    let mut body = vec![0x01];
    body.extend(credentials(account.as_bytes()));
    body.extend(credentials(password));
    body.extend([0; 4]);
    body.extend_from_slice(version);
    body.extend(b"MULORDSVERSAO102");
    if encrypted {
        Packet::encrypted_short(0xf1, &body)
    } else {
        Packet::short(0xf1, &body)
    }
    .unwrap_or_else(|error| panic!("build the login request: {error}"))
}

fn credentials(value: &[u8]) -> [u8; 10] {
    let mut padded = [0; 10];
    padded[..value.len()].copy_from_slice(value);
    for (byte, key) in padded.iter_mut().zip([0xfc, 0xcf, 0xab].into_iter().cycle()) {
        *byte ^= key;
    }
    padded
}

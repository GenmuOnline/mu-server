use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use game::Cell;
use protocol::profiles::custom_1_02_09::game::{Keepalive, Moved, SelectCharacter};
use protocol::{Packet, TextEncoding};
use tokio::time::{self, Instant, Interval, timeout};

use super::fixture::Character;
use crate::credentials::PASSWORD;
use crate::wire::{Wire, login_packet};

const LOGIN_LIMIT: Duration = Duration::from_secs(35);
const WRITE_LIMIT: Duration = Duration::from_secs(3);
const NONREADING_BUFFER: u32 = 4096;
const CLIENT_VERSION: &[u8; 5] = b"10209";

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Mode {
    Reading,
    Nonreading,
}

#[derive(Debug, Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
pub(super) enum Failure {
    Connection,
    Greeting,
    Login,
    Refused(u8),
    Entry,
    Deadline(Phase),
}

#[derive(Debug, Clone, Copy, Ord, PartialOrd, Eq, PartialEq)]
pub(super) enum Phase {
    Connect,
    Greeting,
    Login,
    Selection,
    Inventory,
}

#[derive(Default)]
pub(super) struct Handshake {
    pub(super) connect: Option<Duration>,
    pub(super) greeting: Option<Duration>,
}

pub(super) struct Entry {
    pub(super) login: Duration,
    pub(super) enter: Duration,
}

pub(super) struct Player {
    pub(super) wire: Wire,
    pub(super) key: u16,
    pub(super) cell: Cell,
}

impl Player {
    pub(super) async fn enter(
        address: SocketAddr,
        character: Character,
        mode: Mode,
    ) -> (Handshake, Result<(Self, Entry), Failure>) {
        let mut phase = Phase::Connect;
        let mut handshake = Handshake::default();
        let attempt = Self::try_enter(address, character, mode, &mut phase, &mut handshake);
        let result = timeout(LOGIN_LIMIT, attempt)
            .await
            .unwrap_or(Err(Failure::Deadline(phase)));
        (handshake, result)
    }

    async fn try_enter(
        address: SocketAddr,
        character: Character,
        mode: Mode,
        phase: &mut Phase,
        handshake: &mut Handshake,
    ) -> Result<(Self, Entry), Failure> {
        assert!(
            address.ip().is_loopback(),
            "load clients use the world fixture's loopback address"
        );
        let buffer = (mode == Mode::Nonreading).then_some(NONREADING_BUFFER);
        let started = Instant::now();
        let mut wire = Wire::connect(address, true, buffer)
            .await
            .map_err(|_| Failure::Connection)?;
        let connected = Instant::now();
        handshake.connect = Some(connected - started);
        *phase = Phase::Greeting;
        let key = greeting_key(&mut wire).await?;
        handshake.greeting = Some(connected.elapsed());
        *phase = Phase::Login;
        let login_started = Instant::now();
        send(&mut wire, login_packet(&character.name, PASSWORD, CLIENT_VERSION, true))
            .await
            .map_err(|_| Failure::Login)?;
        login_result(&mut wire).await?;
        let login = login_started.elapsed();
        *phase = Phase::Selection;
        choose_character(&mut wire, &character, phase).await?;
        let enter = started.elapsed();
        Ok((
            Self {
                wire,
                key,
                cell: character.cell,
            },
            Entry { login, enter },
        ))
    }

    pub(super) async fn keepalive(&mut self) -> io::Result<()> {
        let message = Keepalive {
            tick: 0,
            attack_speed: 0,
            magic_speed: 0,
        };
        send(
            &mut self.wire,
            message.write().expect("write the load client keepalive"),
        )
        .await
    }

    pub(super) async fn walk(&mut self, ordinal: usize) -> io::Result<Expected> {
        let east = ordinal.is_multiple_of(2);
        let step = if east { 3 } else { 7 };
        let destination = Cell {
            x: if east { self.cell.x + 1 } else { self.cell.x - 1 },
            y: self.cell.y,
        };
        // Eight distinct headings per destination keep delayed echoes identifiable.
        let facing = u8::try_from(ordinal / 2 % 8).expect("four-bit heading");
        let body = [self.cell.x, self.cell.y, (facing << 4) | 1, step << 4];
        let sent = Instant::now();
        send(
            &mut self.wire,
            Packet::short(0xa3, &body).expect("one-step walk fits a C1"),
        )
        .await?;
        self.cell = destination;
        Ok(Expected {
            destination,
            facing,
            sent,
        })
    }
}

pub(super) fn admission_keepalives() -> Interval {
    let every = Duration::from_secs(20);
    time::interval_at(Instant::now() + every, every)
}

pub(super) struct Expected {
    pub(super) destination: Cell,
    pub(super) facing: u8,
    pub(super) sent: Instant,
}

impl Expected {
    pub(super) fn matches(&self, moved: &Moved) -> bool {
        self.destination.x == moved.x && self.destination.y == moved.y && self.facing == moved.facing
    }
}

async fn greeting_key(wire: &mut Wire) -> Result<u16, Failure> {
    let greeting = receive(wire).await.ok_or(Failure::Greeting)?;
    let [0xc1, 12, 0xf1, 0, 1, high, low, version @ ..] = greeting.as_bytes() else {
        return Err(Failure::Greeting);
    };
    if version != CLIENT_VERSION {
        return Err(Failure::Greeting);
    }
    Ok(u16::from_be_bytes([*high, *low]))
}

async fn login_result(wire: &mut Wire) -> Result<(), Failure> {
    let result = receive(wire).await.ok_or(Failure::Login)?;
    match result.as_bytes() {
        [0xc1, 5, 0xf1, 1, 1] => Ok(()),
        [0xc1, 5, 0xf1, 1, code] => Err(Failure::Refused(*code)),
        _ => Err(Failure::Login),
    }
}

async fn choose_character(wire: &mut Wire, character: &Character, phase: &mut Phase) -> Result<(), Failure> {
    let select = SelectCharacter {
        name: character.name.clone(),
    };
    send(
        wire,
        select
            .write(TextEncoding::Ascii)
            .expect("write synthetic character name"),
    )
    .await
    .map_err(|_| Failure::Entry)?;
    let entry = receive(wire).await.ok_or(Failure::Entry)?;
    let cell = character.cell;
    if !entry
        .as_bytes()
        .starts_with(&[0xc3, 0x34, 0xf3, 3, cell.x, cell.y, character.map.0])
    {
        return Err(Failure::Entry);
    }
    *phase = Phase::Inventory;
    let inventory = receive(wire).await.ok_or(Failure::Entry)?;
    if inventory.as_bytes() != [0xc4, 0, 6, 0xf3, 0x10, 0] {
        return Err(Failure::Entry);
    }
    // Every entry ends with the skill list, empty for these characters.
    let skills = receive(wire).await.ok_or(Failure::Entry)?;
    if skills.as_bytes() != [0xc1, 5, 0xf3, 0x11, 0] {
        return Err(Failure::Entry);
    }
    Ok(())
}

async fn receive(wire: &mut Wire) -> Option<Packet> {
    wire.next().await.ok().flatten()
}

pub(super) async fn send(wire: &mut Wire, packet: Packet) -> io::Result<()> {
    let encoded = wire.encode(packet)?;
    timeout(WRITE_LIMIT, wire.write(encoded.as_bytes()))
        .await
        .map_err(|error| io::Error::new(io::ErrorKind::TimedOut, error))?
}

pub(super) async fn invalid_header(address: SocketAddr) -> bool {
    assert!(address.ip().is_loopback());
    timeout(WRITE_LIMIT, async {
        let mut wire = Wire::connect(address, true, None).await.ok()?;
        greeting_key(&mut wire).await.ok()?;
        wire.write(&[0, 3, 0]).await.ok()?;
        Some(matches!(wire.next().await, Ok(None)))
    })
    .await
    .ok()
    .flatten()
    .unwrap_or(false)
}

use std::collections::VecDeque;
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::Moved;
use tokio::sync::watch;
use tokio::time::{self, Instant, Interval, MissedTickBehavior};

use super::player::{Expected, Mode, Player};

pub(super) const STEP: Duration = Duration::from_millis(400);
pub(super) const GRACE: Duration = ECHO_WINDOW;
const ECHO_WINDOW: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Walks {
    pub(super) entered: usize,
    pub(super) sent: usize,
    pub(super) echoes: Vec<Duration>,
    pub(super) peer_walks: usize,
    pub(super) appearances: usize,
    pub(super) disconnected: usize,
}

impl Walks {
    pub(super) fn merge(&mut self, mut other: Self) {
        self.entered += other.entered;
        self.sent += other.sent;
        self.echoes.append(&mut other.echoes);
        self.peer_walks += other.peer_walks;
        self.appearances += other.appearances;
        self.disconnected += other.disconnected;
    }
}

pub(super) async fn walking(
    mut player: Player,
    start: watch::Receiver<Option<Instant>>,
    mode: Mode,
    index: usize,
    steps: u32,
) -> Walks {
    let mut walks = Walks {
        entered: 1,
        ..Walks::default()
    };
    let Some(start) = warmup(&mut player, start, &mut walks).await else {
        walks.disconnected = 1;
        return walks;
    };
    let mut ticks = time::interval_at(start + stagger(index), STEP);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let end = start + STEP * steps;
    match mode {
        Mode::Reading => read_while_walking(player, ticks, steps, end, walks).await,
        Mode::Nonreading => walk_without_reading(player, ticks, steps, end, walks).await,
    }
}

fn stagger(index: usize) -> Duration {
    Duration::from_millis(u64::try_from(index * 137 % 400).expect("bounded offset"))
}

async fn warmup(
    player: &mut Player,
    mut start: watch::Receiver<Option<Instant>>,
    walks: &mut Walks,
) -> Option<Instant> {
    let every = Duration::from_secs(20);
    let mut keepalive = time::interval_at(Instant::now() + every, every);
    loop {
        if let Some(start) = *start.borrow_and_update() {
            return Some(start);
        }
        tokio::select! {
            ready = start.changed() => ready.ok()?,
            _ = keepalive.tick() => {
                let packet = Packet::encrypted_short(0x0e, &[0; 9]).ok()?;
                super::player::send(&mut player.wire, packet).await.ok()?;
            }
            packet = player.wire.next() => {
                let packet = packet.ok().flatten()?;
                walks.appearances += appearances(&packet);
            }
        }
    }
}

async fn read_while_walking(
    mut player: Player,
    mut ticks: Interval,
    steps: u32,
    end: Instant,
    mut walks: Walks,
) -> Walks {
    let mut outstanding = VecDeque::new();
    let mut ordinal = 0;
    loop {
        tokio::select! {
            () = time::sleep_until(end + GRACE) => return walks,
            _ = ticks.tick(), if ordinal < usize::try_from(steps).unwrap() && Instant::now() < end => {
                if Instant::now() >= end { continue; }
                let Ok(expected) = player.walk(ordinal).await else { break };
                outstanding.push_back(expected);
                walks.sent += 1;
                ordinal += 1;
            }
            packet = player.wire.next() => {
                let Ok(Some(packet)) = packet else { break };
                observe(packet, player.key, &mut outstanding, &mut walks);
            }
        }
    }
    walks.disconnected = 1;
    walks
}

async fn walk_without_reading(
    mut player: Player,
    mut ticks: Interval,
    steps: u32,
    end: Instant,
    mut walks: Walks,
) -> Walks {
    for ordinal in 0..usize::try_from(steps).unwrap() {
        if time::timeout_at(end, ticks.tick()).await.is_err() || Instant::now() >= end {
            break;
        }
        if player.walk(ordinal).await.is_err() {
            walks.disconnected = 1;
            break;
        }
        walks.sent += 1;
    }
    time::sleep_until(end + GRACE).await;
    walks
}

fn observe(packet: Packet, key: u16, outstanding: &mut VecDeque<Expected>, walks: &mut Walks) {
    walks.appearances += appearances(&packet);
    let Ok(Some(moved)) = Moved::read(&packet) else { return };
    if moved.key != key {
        walks.peer_walks += 1;
        return;
    }
    if let Some(index) = outstanding.iter().position(|expected| expected.matches(&moved)) {
        let Some(expected) = outstanding.drain(..=index).next_back() else {
            return;
        };
        let elapsed = expected.sent.elapsed();
        if elapsed <= ECHO_WINDOW {
            walks.echoes.push(elapsed);
        }
    }
}

fn appearances(packet: &Packet) -> usize {
    if packet.code() == 0x12 {
        return packet.body().first().copied().map_or(0, usize::from);
    }
    0
}

#[tokio::test(start_paused = true)]
async fn a_nonreader_waking_after_the_walking_window_does_not_send_a_late_step() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let wire = crate::wire::Wire::connect(listener.local_addr().unwrap(), true, None)
        .await
        .unwrap();
    let player = Player {
        wire,
        key: 4800,
        cell: game::Cell { x: 133, y: 127 },
    };
    let (_, start) = watch::channel(Some(Instant::now() - STEP * 2));
    let walks = walking(player, start, Mode::Nonreading, 0, 1).await;
    assert_eq!(walks.sent, 0);
}

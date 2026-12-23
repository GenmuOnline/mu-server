use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::Moved;
use tokio::sync::{mpsc, watch};
use tokio::time::{self, Instant, Interval, MissedTickBehavior};

use super::player::{Expected, Mode, Player};

pub(super) const STEP: Duration = Duration::from_millis(400);
pub(super) const GRACE: Duration = ECHO_WINDOW;
pub(super) const SPARSE_STEP: Duration = Duration::from_secs(17);
// Preserve the full phase spread and allow a delayed sparse tick to finish.
pub(super) const SPARSE_DISPATCH_MARGIN: Duration = Duration::from_secs(3);
const ECHO_WINDOW: Duration = Duration::from_secs(3);
// Lower object numbers belong to NPCs and monsters.
const FIRST_PLAYER_KEY: u16 = 4800;

#[derive(Default)]
pub(super) struct Walks {
    pub(super) entered: usize,
    pub(super) sent: usize,
    pub(super) echoes: Vec<Duration>,
    pub(super) peer_walks: usize,
    pub(super) monster_walks: usize,
    pub(super) appearances: usize,
    pub(super) disconnected: usize,
    pub(super) final_cells: Vec<(String, u8, u8, u8)>,
    last_echo: Option<(u8, u8, u8)>,
}

impl Walks {
    pub(super) fn merge(&mut self, mut other: Self) {
        self.entered += other.entered;
        self.sent += other.sent;
        self.echoes.append(&mut other.echoes);
        self.peer_walks += other.peer_walks;
        self.monster_walks += other.monster_walks;
        self.appearances += other.appearances;
        self.disconnected += other.disconnected;
        self.final_cells.append(&mut other.final_cells);
    }
}

#[derive(Clone)]
pub(super) struct WalkControl {
    pub(super) sparse: bool,
    pub(super) stopping: Arc<AtomicBool>,
    pub(super) ready: Option<mpsc::UnboundedSender<(usize, usize)>>,
}

pub(super) struct WalkPlan {
    pub(super) mode: Mode,
    pub(super) index: usize,
    pub(super) steps: u32,
    pub(super) name: String,
    pub(super) control: WalkControl,
}

pub(super) async fn walking(mut player: Player, start: watch::Receiver<Option<Instant>>, plan: WalkPlan) -> Walks {
    let mut walks = Walks {
        entered: 1,
        ..Walks::default()
    };
    let Some(start) = warmup(&mut player, start, &mut walks).await else {
        walks.disconnected = 1;
        return walks;
    };
    let step = if plan.control.sparse { SPARSE_STEP } else { STEP };
    let ticks = walking_ticks(start + stagger(plan.index, step), step, plan.control.sparse);
    let planned_end = start + step * plan.steps;
    match plan.mode {
        Mode::Reading => read_while_walking(player, ticks, planned_end, walks, plan).await,
        Mode::Nonreading => walk_without_reading(player, ticks, plan.steps, planned_end, walks).await,
    }
}

fn walking_ticks(start: Instant, step: Duration, sparse: bool) -> Interval {
    let mut ticks = time::interval_at(start, step);
    let behavior = if sparse {
        MissedTickBehavior::Skip
    } else {
        MissedTickBehavior::Delay
    };
    ticks.set_missed_tick_behavior(behavior);
    ticks
}

fn stagger(index: usize, step: Duration) -> Duration {
    let spread = usize::try_from(step.as_millis()).expect("bounded step interval");
    Duration::from_millis(u64::try_from(index * 137 % spread).expect("bounded offset"))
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
    planned_end: Instant,
    mut walks: Walks,
    mut plan: WalkPlan,
) -> Walks {
    let dispatch_margin = if plan.control.sparse {
        SPARSE_DISPATCH_MARGIN
    } else {
        Duration::ZERO
    };
    let dispatch_end = planned_end + dispatch_margin;
    let mut outstanding = VecDeque::new();
    let mut ordinal = 0;
    loop {
        tokio::select! {
            () = time::sleep_until(dispatch_end + GRACE), if plan.control.sparse && plan.control.ready.is_some() => {
                plan.control.ready.take().unwrap().send((walks.sent, walks.echoes.len())).expect("report pre-drain echoes");
            }
            () = time::sleep_until(dispatch_end + GRACE), if !plan.control.sparse => return walks,
            scheduled = ticks.tick(), if ordinal < usize::try_from(plan.steps).unwrap() && Instant::now() < dispatch_end => {
                if (plan.control.sparse && scheduled >= planned_end) || Instant::now() >= dispatch_end { continue; }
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
    finish_walk(walks, plan)
}

fn finish_walk(mut walks: Walks, plan: WalkPlan) -> Walks {
    walks.disconnected = usize::from(!plan.control.stopping.load(Ordering::SeqCst));
    if let Some((x, y, facing)) = walks.last_echo {
        walks.final_cells.push((plan.name, x, y, facing));
    }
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
    if moved.key < FIRST_PLAYER_KEY {
        walks.monster_walks += 1;
        return;
    }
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
            walks.last_echo = Some((moved.x, moved.y, moved.facing));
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

#[test]
fn walking_monsters_are_not_counted_as_walking_players() {
    let (mut outstanding, mut walks) = (VecDeque::new(), Walks::default());
    for key in [7, 4799, 4800, 4802] {
        let moved = Moved {
            key,
            x: 133,
            y: 127,
            facing: 3,
        };
        observe(moved.write().unwrap(), 4801, &mut outstanding, &mut walks);
    }

    assert_eq!((walks.peer_walks, walks.monster_walks), (2, 2));
}

#[tokio::test(start_paused = true)]
async fn sparse_ticks_retain_their_phase_after_jitter_without_bursting() {
    let period = Duration::from_secs(17);
    let jitter = Duration::from_millis(100);
    let start = Instant::now();
    let mut ticks = walking_ticks(start, period, true);

    assert_eq!(ticks.tick().await, start);
    time::advance(period + jitter).await;
    ticks.tick().await;
    assert_eq!(Instant::now(), start + period + jitter);
    assert!(time::timeout(Duration::ZERO, ticks.tick()).await.is_err());

    time::advance(period - jitter).await;
    ticks.tick().await;
    assert_eq!(Instant::now(), start + period * 2);
}

#[tokio::test(start_paused = true)]
async fn sparse_last_tick_near_the_window_edge_has_bounded_dispatch_time() {
    let period = SPARSE_STEP;
    let phase = period - Duration::from_secs(1);
    let jitter = Duration::from_secs(2);
    let start = Instant::now();
    let window_end = start + period * 11;
    let dispatch_end = window_end + SPARSE_DISPATCH_MARGIN;
    let mut ticks = walking_ticks(start + phase, period, true);

    time::advance(phase).await;
    for _ in 0..10 {
        ticks.tick().await;
        time::advance(period).await;
    }
    time::advance(jitter).await;
    let final_tick = ticks.tick().await;

    assert!(final_tick < window_end);
    assert!(Instant::now() > window_end);
    assert!(Instant::now() < dispatch_end);
    assert!(time::timeout(Duration::ZERO, ticks.tick()).await.is_err());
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
    let walks = walking(
        player,
        start,
        WalkPlan {
            mode: Mode::Nonreading,
            index: 0,
            steps: 1,
            name: String::new(),
            control: WalkControl {
                sparse: false,
                stopping: Arc::new(AtomicBool::new(false)),
                ready: None,
            },
        },
    )
    .await;
    assert_eq!(walks.sent, 0);
}

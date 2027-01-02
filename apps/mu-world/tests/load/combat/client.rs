use std::collections::BTreeSet;
use std::ops::{ControlFlow, Range};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use protocol::profiles::custom_1_02_09::game::{
    Attack, AttackResult, Moved, NpcsAppear, ObjectDied, ObjectsDisappear, PlayersAppear,
};
use protocol::{Packet, TextEncoding};
use tokio::sync::watch;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::super::player::{Player, admission_keepalives, send};
use super::attacks::{AttackCounts, Attempt, CADENCE, Schedule, send_by};
use super::field::{SPECIES, Target};

const DISPATCH_MARGIN: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub(super) start: Instant,
    pub(super) end: Instant,
    start_unix_us: u128,
    end_unix_us: u128,
}

impl Window {
    pub(super) fn new(lead: Duration, duration: Duration) -> Self {
        let before = Instant::now();
        let wall = SystemTime::now();
        // Pair the process log clock with the monotonic clock that drives the clients.
        let start = before + before.elapsed() / 2 + lead;
        let start_wall = wall + lead;
        Self {
            start,
            end: start + duration,
            start_unix_us: start_wall.duration_since(UNIX_EPOCH).unwrap().as_micros(),
            end_unix_us: (start_wall + duration).duration_since(UNIX_EPOCH).unwrap().as_micros(),
        }
    }

    pub(super) fn log_range(self) -> Range<u128> {
        self.start_unix_us..self.end_unix_us
    }

    fn contains(self, instant: Instant) -> bool {
        (self.start..self.end).contains(&instant)
    }

    fn schedule(self, phase: Duration) -> Schedule {
        Schedule {
            first: self.start + phase,
            end: self.end,
        }
    }
}

#[derive(Default)]
pub(super) struct Counts {
    pub(super) attacks: AttackCounts,
    pub(super) resolved: usize,
    pub(super) damage: usize,
    pub(super) kills_seen: usize,
    pub(super) incoming_results: usize,
    pub(super) disconnected: Option<Disconnect>,
    pub(super) monster_seen: BTreeSet<u16>,
    pub(super) monster_moved: BTreeSet<u16>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Disconnect {
    BeforeWindow,
    DuringWindow,
}

pub(super) struct Fighter {
    player: Player,
    target: Target,
    nearby: BTreeSet<u16>,
    counts: Counts,
}

impl Fighter {
    pub(super) fn new(player: Player, target: Target) -> Self {
        Self {
            player,
            target,
            nearby: BTreeSet::new(),
            counts: Counts::default(),
        }
    }

    pub(super) async fn run(
        mut self,
        mut start: watch::Receiver<Option<Window>>,
        phase: Duration,
    ) -> (Option<Player>, Counts) {
        match self.wait_to_start(&mut start).await {
            Ok(window) => self.active(window, phase).await,
            Err(at) => self.finish_before_dispatch(*start.borrow(), phase, at),
        }
        (self.counts.disconnected.is_none().then_some(self.player), self.counts)
    }

    fn finish_before_dispatch(&mut self, window: Option<Window>, phase: Duration, at: Instant) {
        let Some(window) = window else {
            self.counts.disconnected = Some(Disconnect::BeforeWindow);
            return;
        };
        self.finish(window, window.schedule(phase), Some(at));
    }

    async fn wait_to_start(&mut self, start: &mut watch::Receiver<Option<Window>>) -> Result<Window, Instant> {
        let mut keepalive = admission_keepalives();
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            if let Some(window) = *start.borrow_and_update() {
                return Ok(window);
            }
            tokio::select! {
                changed = start.changed() => changed.map_err(|_| Instant::now())?,
                _ = keepalive.tick() => self.player.keepalive().await.map_err(|_| Instant::now())?,
                frame = self.player.wire.next() => {
                    self.record(&frame.ok().flatten().ok_or_else(Instant::now)?, false);
                }
            }
        }
    }

    async fn active(&mut self, window: Window, phase: Duration) {
        let attacking = !matches!(self.target, Target::Observe);
        let schedule = window.schedule(phase);
        let mut ticks = time::interval_at(schedule.first, CADENCE);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let disconnected = loop {
            tokio::select! {
                biased;
                _ = time::sleep_until(window.end) => break None,
                due = ticks.tick(), if attacking => {
                    if let ControlFlow::Break(at) = self.dispatch_attack(schedule, due).await {
                        break at;
                    }
                }
                frame = self.player.wire.next() => {
                    let Some(packet) = frame.ok().flatten() else {
                        break Some(Instant::now());
                    };
                    self.record(&packet, window.contains(Instant::now()));
                }
            }
        };
        self.finish(window, schedule, disconnected);
    }

    async fn dispatch_attack(&mut self, schedule: Schedule, due: Instant) -> ControlFlow<Option<Instant>> {
        let Some(attempt) = schedule.dispatch(due, self.attack(due, schedule.end)).await else {
            return ControlFlow::Break(None);
        };
        self.counts.attacks.record(schedule, due, attempt);
        let now = Instant::now();
        if now >= schedule.end {
            ControlFlow::Break(None)
        } else if matches!(attempt, Attempt::SendFailed | Attempt::SendExpired) {
            ControlFlow::Break(Some(now))
        } else {
            ControlFlow::Continue(())
        }
    }

    fn finish(&mut self, window: Window, schedule: Schedule, disconnected: Option<Instant>) {
        self.counts.disconnected = match disconnected {
            Some(at) if at < window.start => Some(Disconnect::BeforeWindow),
            Some(at) if at < window.end => Some(Disconnect::DuringWindow),
            _ => None,
        };
        if !matches!(self.target, Target::Observe) && self.counts.disconnected != Some(Disconnect::BeforeWindow) {
            self.counts.attacks.finish(schedule, disconnected.unwrap_or(window.end));
        }
    }

    async fn attack(&mut self, due: Instant, end: Instant) -> Attempt {
        if due.elapsed() > DISPATCH_MARGIN {
            return Attempt::Late;
        }
        let Some(&target) = self.nearby.first() else {
            return Attempt::NoTarget;
        };
        let facing = match self.target {
            Target::Partner(cell) if cell.x < self.player.cell.x => 7,
            _ => 3,
        };
        let attack = Attack {
            target,
            action: 0x78,
            facing,
        }
        .write()
        .unwrap();
        let packet = Packet::short(0xa4, &attack.as_bytes()[3..]).unwrap();
        send_by(end, send(&mut self.player.wire, packet)).await
    }

    fn record(&mut self, packet: &Packet, active: bool) {
        match packet.code() {
            0x12 => self.players(packet),
            0x13 => self.monsters(packet),
            0x14 => {
                for object in ObjectsDisappear::read(packet).unwrap().unwrap().objects {
                    self.nearby.remove(&object.key);
                }
            }
            0x17 => self.death(packet, active),
            0xd3 if active && matches!(self.target, Target::Observe) => {
                let moved = Moved::read(packet).unwrap().unwrap();
                if self.counts.monster_seen.contains(&moved.key) {
                    self.counts.monster_moved.insert(moved.key);
                }
            }
            0xd7 if active => self.result(packet),
            _ => {}
        }
    }

    fn death(&mut self, packet: &Packet, active: bool) {
        let key = ObjectDied::read(packet).unwrap().unwrap().key;
        if !self.nearby.remove(&key) || !active {
            return;
        }
        self.counts.kills_seen += 1;
        if matches!(self.target, Target::Monster(_)) {
            // Each monster has one attacker, and a lethal PvE blow sends only the death.
            self.counts.resolved += 1;
            self.counts.damage += 1;
        }
    }

    fn players(&mut self, packet: &Packet) {
        let Target::Partner(site) = self.target else { return };
        for player in PlayersAppear::read(packet, TextEncoding::Ascii)
            .unwrap()
            .unwrap()
            .players
        {
            if player.x == site.x && player.y == site.y {
                self.nearby.insert(player.key & 0x7fff);
            }
        }
    }

    fn monsters(&mut self, packet: &Packet) {
        for monster in NpcsAppear::read(packet).unwrap().unwrap().npcs {
            if monster.class != SPECIES {
                continue;
            }
            let key = monster.key & 0x7fff;
            match self.target {
                Target::Monster(site) if monster.x == site.x && monster.y == site.y => {
                    self.nearby.insert(key);
                }
                Target::Observe => {
                    self.counts.monster_seen.insert(key);
                }
                _ => {}
            }
        }
    }

    fn result(&mut self, packet: &Packet) {
        let result = AttackResult::read(packet).unwrap().unwrap();
        // Incoming damage also uses AttackResult, addressed to the victim's own object key.
        if result.key == self.player.key {
            self.counts.incoming_results += 1;
        } else if !matches!(self.target, Target::Observe) {
            self.counts.resolved += 1;
            self.counts.damage += usize::from(result.damage > 0);
        }
    }
}

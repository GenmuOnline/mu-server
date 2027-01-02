use std::collections::BTreeSet;
use std::time::Duration;

use protocol::profiles::custom_1_02_09::game::{
    Attack, AttackResult, Moved, NpcsAppear, ObjectDied, ObjectsDisappear, PlayersAppear,
};
use protocol::{Packet, TextEncoding};
use tokio::sync::watch;
use tokio::time::{self, Instant, MissedTickBehavior};

use super::super::player::{Player, admission_keepalives, send};
use super::field::{SPECIES, Target};

const CADENCE: Duration = Duration::from_secs(1);
const DISPATCH_MARGIN: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub(super) struct Window {
    pub(super) start: Instant,
    pub(super) end: Instant,
}

#[derive(Default)]
pub(super) struct Counts {
    pub(super) scheduled: usize,
    pub(super) missed_dispatch: usize,
    pub(super) no_target: usize,
    pub(super) sent: usize,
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

    pub(super) async fn run(mut self, mut start: watch::Receiver<Option<Window>>, phase: Duration) -> (Player, Counts) {
        if let Some(window) = self.wait_to_start(&mut start).await {
            self.active(window, phase).await;
        } else {
            self.counts.disconnected = Some(Disconnect::BeforeWindow);
        }
        (self.player, self.counts)
    }

    async fn wait_to_start(&mut self, start: &mut watch::Receiver<Option<Window>>) -> Option<Window> {
        let mut keepalive = admission_keepalives();
        keepalive.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            if let Some(window) = *start.borrow_and_update() {
                return Some(window);
            }
            tokio::select! {
                changed = start.changed() => changed.ok()?,
                _ = keepalive.tick() => self.player.keepalive().await.ok()?,
                frame = self.player.wire.next() => self.record(&frame.ok().flatten()?, false),
            }
        }
    }

    async fn active(&mut self, window: Window, phase: Duration) {
        let attacking = !matches!(self.target, Target::Observe);
        if attacking {
            self.counts.scheduled = usize::try_from((window.end - window.start).as_secs()).unwrap();
        }
        let mut ticks = time::interval_at(window.start + phase, CADENCE);
        ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                biased;
                _ = time::sleep_until(window.end) => break,
                due = ticks.tick(), if attacking => {
                    match time::timeout_at(window.end, self.attack(due)).await {
                        Ok(true) => {}
                        Ok(false) => {
                            self.disconnected(window.start);
                            break;
                        }
                        Err(_) => break,
                    }
                }
                frame = self.player.wire.next() => {
                    let Some(packet) = frame.ok().flatten() else {
                        self.disconnected(window.start);
                        break;
                    };
                    self.record(&packet, Instant::now() >= window.start);
                }
            }
        }
        self.counts.missed_dispatch = self.counts.scheduled - self.counts.sent - self.counts.no_target;
    }

    fn disconnected(&mut self, start: Instant) {
        self.counts.disconnected = Some(if Instant::now() < start {
            self.counts.scheduled = 0;
            Disconnect::BeforeWindow
        } else {
            Disconnect::DuringWindow
        });
    }

    async fn attack(&mut self, due: Instant) -> bool {
        if due.elapsed() > DISPATCH_MARGIN {
            return true;
        }
        let Some(&target) = self.nearby.first() else {
            self.counts.no_target += 1;
            return true;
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
        if send(&mut self.player.wire, packet).await.is_err() {
            return false;
        }
        self.counts.sent += 1;
        true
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

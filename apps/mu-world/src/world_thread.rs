use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use game::{Arrival, EnterError, Fact, Path, PlayerId, World};
use protocol::profiles::WriteError;
use protocol::{Packet, TextEncoding};
use runtime::Outbox;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::warn;

use crate::profile;

mod walks;
use walks::WalkSlots;

/// Commands accepted by the simulation on its dedicated thread.
pub enum ToWorld {
    Enter {
        arrival: Arrival,
        /// The index assigned by the greeting, unique among active connections.
        player_index: u16,
        outbox: Outbox,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    },
    Walk {
        player: PlayerId,
        path: Path,
    },
    Leave {
        player: PlayerId,
    },
    /// Starts a turn using elapsed time since the world's clock started.
    Time(Duration),
    Stop,
}

#[derive(Clone, Copy)]
pub struct WorldLimits {
    pub pending_messages_per_player: NonZeroUsize,
    pub messages_per_player_per_turn: NonZeroUsize,
    pub text_encoding: TextEncoding,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the world thread has stopped")]
pub struct WorldGone;

#[derive(Clone)]
pub struct WorldHandle {
    inbox: mpsc::UnboundedSender<ToWorld>,
    walks: Weak<WalkSlots>,
    stopping: Arc<AtomicBool>,
    turns: Arc<AtomicU64>,
    names: watch::Receiver<Vec<String>>,
    count: watch::Receiver<u32>,
}

impl WorldHandle {
    pub fn send(&self, message: ToWorld) -> Result<(), WorldGone> {
        if self.stopping.load(Ordering::Acquire) {
            return Err(WorldGone);
        }
        if let ToWorld::Walk { player, .. } = message {
            return self
                .walks
                .upgrade()
                .ok_or(WorldGone)?
                .send(&self.inbox, player, message);
        }
        let stop = matches!(message, ToWorld::Stop);
        self.inbox.send(message).map_err(|_| WorldGone)?;
        if stop {
            // Wake an idle receiver before letting a busy one drop its inbox.
            self.stopping.store(true, Ordering::Release);
        }
        Ok(())
    }

    /// The number of completed turns.
    pub fn turns(&self) -> u64 {
        self.turns.load(Ordering::Acquire)
    }

    /// Names of active characters in alphabetical order.
    pub fn players(&self) -> Vec<String> {
        self.names.borrow().clone()
    }

    pub fn subscribe_player_count(&self) -> watch::Receiver<u32> {
        let mut count = self.count.clone();
        count.mark_unchanged();
        count
    }
}

pub fn spawn_world(world: World, limits: WorldLimits) -> (WorldHandle, JoinHandle<()>) {
    let (inbox, receiver) = mpsc::unbounded_channel();
    let (active_names, names) = watch::channel(Vec::new());
    let (active_count, count) = watch::channel(0);
    let walks = Arc::new(WalkSlots::default());
    let turns = Arc::new(AtomicU64::new(0));
    let handle = WorldHandle {
        inbox,
        walks: Arc::downgrade(&walks),
        stopping: Arc::default(),
        turns: Arc::clone(&turns),
        names,
        count,
    };
    let simulation = Simulation {
        world,
        limits,
        walks,
        clients: BTreeMap::new(),
        pending: BTreeMap::new(),
        now: Duration::ZERO,
        stopping: Arc::clone(&handle.stopping),
        turns,
        active_names,
        active_count,
    };
    (handle, thread::spawn(move || simulation.run(receiver)))
}

struct Client {
    name: String,
    index: u16,
    outbox: Outbox,
}

impl Client {
    fn deliver(&self, packets: Vec<Result<Packet, WriteError>>) {
        for packet in packets {
            let packet = match packet {
                Ok(packet) => packet,
                Err(error) => {
                    warn!(%error, "cannot write world packet");
                    continue;
                }
            };
            if self.outbox.push(packet).is_err() {
                break;
            }
        }
    }
}

struct Simulation {
    world: World,
    limits: WorldLimits,
    walks: Arc<WalkSlots>,
    clients: BTreeMap<PlayerId, Client>,
    pending: BTreeMap<PlayerId, VecDeque<Path>>,
    now: Duration,
    stopping: Arc<AtomicBool>,
    turns: Arc<AtomicU64>,
    active_names: watch::Sender<Vec<String>>,
    active_count: watch::Sender<u32>,
}

impl Simulation {
    fn run(mut self, mut receiver: mpsc::UnboundedReceiver<ToWorld>) {
        while let Some(message) = receiver.blocking_recv() {
            if self.stopping.load(Ordering::Acquire) {
                break;
            }
            match message {
                ToWorld::Enter {
                    arrival,
                    player_index,
                    outbox,
                    entered,
                } => {
                    self.enter(arrival, player_index, outbox, entered);
                }
                ToWorld::Walk { player, path } => self.queue_walk(player, path),
                ToWorld::Leave { player } => self.leave(player),
                ToWorld::Time(now) => self.turn(now),
                ToWorld::Stop => break,
            }
        }
        self.clients.clear();
        self.publish_presence();
    }

    fn queue_walk(&mut self, player: PlayerId, path: Path) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        if client.outbox.is_closed() {
            self.leave(player);
            return;
        }
        self.pending.entry(player).or_default().push_back(path);
    }

    fn enter(
        &mut self,
        arrival: Arrival,
        index: u16,
        outbox: Outbox,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    ) {
        if entered.is_closed() || outbox.is_closed() {
            return;
        }
        self.prune_disconnected();
        let name = arrival.name.clone();
        let mut facts = Vec::new();
        let player = match self.world.enter(arrival, &mut facts) {
            Ok(player) => player,
            Err(error) => {
                let _ = entered.send(Err(error));
                return;
            }
        };
        self.walks
            .connect(player, &outbox, self.limits.pending_messages_per_player);
        self.clients.insert(player, Client { name, index, outbox });
        self.publish_presence();
        if entered.send(Ok(player)).is_err() {
            self.world.leave(player, &mut Vec::new());
            self.walks.disconnect(player);
            self.clients.remove(&player);
            self.publish_presence();
            return;
        }
        self.send_facts(facts, Some(player));
    }

    fn leave(&mut self, player: PlayerId) {
        if self.clients.contains_key(&player) {
            self.remove_player(player);
            self.publish_presence();
        }
    }

    fn remove_player(&mut self, player: PlayerId) {
        let mut facts = Vec::new();
        self.world.leave(player, &mut facts);
        self.send_facts(facts, None);
        self.walks.disconnect(player);
        self.clients.remove(&player);
        self.pending.remove(&player);
    }

    fn prune_disconnected(&mut self) {
        // A retained character will need explicit state independent of its old connection.
        let disconnected: Vec<_> = self
            .clients
            .iter()
            .filter_map(|(&player, client)| client.outbox.is_closed().then_some(player))
            .collect();
        if disconnected.is_empty() {
            return;
        }
        for player in disconnected {
            self.remove_player(player);
        }
        self.publish_presence();
    }

    fn turn(&mut self, now: Duration) {
        self.prune_disconnected();
        self.now = self.now.max(now);
        let mut facts = Vec::new();
        self.world.advance(self.now, &mut facts);
        self.send_facts(facts, None);
        for (player, mut paths) in std::mem::take(&mut self.pending) {
            let count = paths.len().min(self.limits.messages_per_player_per_turn.get());
            self.walks.release(player, count);
            for path in paths.drain(..count) {
                let mut facts = Vec::new();
                self.world.walk(player, path, self.now, &mut facts);
                self.send_facts(facts, None);
            }
            if !paths.is_empty() {
                self.pending.insert(player, paths);
            }
        }
        self.turns.fetch_add(1, Ordering::Release);
    }

    fn publish_presence(&self) {
        let mut names: Vec<_> = self.clients.values().map(|client| client.name.clone()).collect();
        names.sort_unstable();
        let count = u32::try_from(names.len()).unwrap_or(u32::MAX);
        self.active_names.send_replace(names);
        self.active_count.send_if_modified(|active| {
            let changed = *active != count;
            *active = count;
            changed
        });
    }

    fn send_facts(&self, facts: Vec<Fact>, newcomer: Option<PlayerId>) {
        let index = |player| self.clients.get(&player).map(|client| client.index);
        for fact in facts {
            let recipient = match &fact {
                Fact::Appeared { to, .. } | Fact::Disappeared { to, .. } | Fact::Walking { to, .. } => *to,
                Fact::WalkRefused { player, .. } => *player,
            };
            let Some(client) = self.clients.get(&recipient) else {
                continue;
            };
            client.deliver(profile::packets(
                fact,
                index,
                newcomer,
                &self.world,
                self.limits.text_encoding,
            ));
        }
    }
}

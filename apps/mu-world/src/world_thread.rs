use std::collections::{BTreeMap, VecDeque};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use game::{Arrival, Cell, Direction, EnterError, Fact, MapNumber, Path, PlayerId, World};
use protocol::profiles::WriteError;
use protocol::{Packet, TextEncoding};
use runtime::Outbox;
use tokio::sync::{mpsc, oneshot, watch};
use tracing::warn;

use crate::profile;
use crate::session::PlayerSlot;

mod walks;
use walks::WalkSlots;

pub type ReentryPackets = Box<dyn FnOnce(PlayerPosition) -> Option<Vec<Packet>> + Send>;

/// Commands accepted by the simulation on its dedicated thread.
pub enum ToWorld {
    Enter {
        arrival: Arrival,
        /// The index assigned by the greeting, unique among active connections.
        player_index: u16,
        outbox: Outbox,
        entered: oneshot::Sender<Result<PlayerId, EnterError>>,
    },
    Join {
        arrival: Arrival,
        slot: PlayerSlot,
        outbox: Outbox,
        intro: Vec<Packet>,
        entered: oneshot::Sender<Result<JoiningPlayer, EnterError>>,
    },
    Detach {
        player: PlayerId,
        safe: oneshot::Sender<bool>,
    },
    Reattach {
        player: PlayerId,
        player_index: u16,
        outbox: Outbox,
        intro: ReentryPackets,
        attached: oneshot::Sender<PlayerPosition>,
    },
    Walk {
        player: PlayerId,
        path: Path,
    },
    WalkFrom {
        player: PlayerId,
        player_index: u16,
        path: Path,
    },
    Leave {
        player: PlayerId,
    },
    FinishExit {
        player: PlayerId,
        response: Packet,
        ended: oneshot::Sender<bool>,
    },
    /// Starts a turn using elapsed time since the world's clock started.
    Time(Duration),
    Stop,
}

impl ToWorld {
    fn name(&self) -> &'static str {
        match self {
            Self::Enter { .. } => "enter",
            Self::Join { .. } => "join",
            Self::Detach { .. } => "detach",
            Self::Reattach { .. } => "reattach",
            Self::Walk { .. } | Self::WalkFrom { .. } => "walk",
            Self::Leave { .. } => "leave",
            Self::FinishExit { .. } => "finish exit",
            Self::Time(_) => "turn",
            Self::Stop => "stop",
        }
    }
}

/// Removes an arrival if its session stops before recording the selected character.
pub struct JoiningPlayer {
    player: PlayerId,
    cleanup: Option<mpsc::UnboundedSender<ToWorld>>,
}

impl JoiningPlayer {
    pub fn player(&self) -> PlayerId {
        self.player
    }

    pub fn confirm(mut self) {
        self.cleanup = None;
    }
}

impl Drop for JoiningPlayer {
    fn drop(&mut self) {
        if let Some(cleanup) = &self.cleanup {
            let _ = cleanup.send(ToWorld::Leave { player: self.player });
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerPosition {
    pub map: MapNumber,
    pub cell: Cell,
    pub facing: Direction,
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
    completed: watch::Receiver<(Instant, Option<Duration>)>,
    last_message: watch::Receiver<&'static str>,
    names: watch::Receiver<Vec<String>>,
    count: watch::Receiver<u32>,
}

impl WorldHandle {
    pub fn send(&self, message: ToWorld) -> Result<(), WorldGone> {
        if self.stopping.load(Ordering::Acquire) {
            return Err(WorldGone);
        }
        if let ToWorld::Walk { player, .. } | ToWorld::WalkFrom { player, .. } = message {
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

    pub(crate) async fn finish_exit(&self, player: PlayerId, response: Packet) -> bool {
        let (ended, end) = oneshot::channel();
        if self
            .send(ToWorld::FinishExit {
                player,
                response,
                ended,
            })
            .is_err()
        {
            return false;
        }
        end.await.unwrap_or(false)
    }

    /// Retains the player and returns whether they are standing in a safe zone.
    pub async fn detach(&self, player: PlayerId) -> Option<bool> {
        let (safe, detached) = oneshot::channel();
        self.send(ToWorld::Detach { player, safe }).ok()?;
        detached.await.ok()
    }

    /// Reattaches a connection at the player's authoritative position.
    pub async fn reattach(
        &self,
        player: PlayerId,
        player_index: u16,
        outbox: Outbox,
        intro: impl FnOnce(PlayerPosition) -> Option<Vec<Packet>> + Send + 'static,
    ) -> Option<PlayerPosition> {
        let (attached, position) = oneshot::channel();
        self.send(ToWorld::Reattach {
            player,
            player_index,
            outbox,
            intro: Box::new(intro),
            attached,
        })
        .ok()?;
        position.await.ok()
    }

    /// The number of completed turns.
    pub fn turns(&self) -> u64 {
        self.turns.load(Ordering::Acquire)
    }

    pub(crate) fn last_turn(&self) -> Instant {
        self.completed.borrow().0
    }

    pub(crate) fn last_turn_duration(&self) -> Option<Duration> {
        self.completed.borrow().1
    }

    pub(crate) fn last_message(&self) -> &'static str {
        *self.last_message.borrow()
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
    let (completion, completed) = watch::channel((Instant::now(), None));
    let (handling, last_message) = watch::channel("startup");
    let handle = WorldHandle {
        last_message,
        completed,
        inbox,
        walks: Arc::downgrade(&walks),
        stopping: Arc::default(),
        turns: Arc::clone(&turns),
        names,
        count,
    };
    let simulation = Simulation {
        handling,
        completion,
        inbox: handle.inbox.downgrade(),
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
    let thread = thread::Builder::new()
        .name("mu-simulation".to_owned())
        .spawn(move || simulation.run(receiver))
        .unwrap_or_else(|error| panic!("cannot start the world thread: {error}"));
    (handle, thread)
}

enum VisibleIndex {
    Unmanaged(u16),
    Reserved(PlayerSlot),
}

impl VisibleIndex {
    fn number(&self) -> u16 {
        match self {
            Self::Unmanaged(index) => *index,
            Self::Reserved(slot) => slot.index(),
        }
    }

    fn retains_player(&self) -> bool {
        matches!(self, Self::Reserved(_))
    }
}

struct Client {
    name: String,
    index: VisibleIndex,
    connection: Option<Connection>,
}

struct JoiningOutput {
    index: VisibleIndex,
    outbox: Outbox,
    intro: Vec<Packet>,
}

struct Connection {
    index: u16,
    outbox: Outbox,
}

impl Connection {
    fn introduce(&self, packets: Vec<Packet>) -> bool {
        packets.into_iter().all(|packet| self.outbox.push(packet).is_ok())
    }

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
    completion: watch::Sender<(Instant, Option<Duration>)>,
    handling: watch::Sender<&'static str>,
    inbox: mpsc::WeakUnboundedSender<ToWorld>,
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
            if self.stopping.load(Ordering::Acquire) || matches!(message, ToWorld::Stop) {
                break;
            }
            self.handling.send_replace(message.name());
            self.handle(message);
        }
        self.clients.clear();
        self.publish_presence();
    }

    fn handle(&mut self, message: ToWorld) {
        match message {
            ToWorld::Enter {
                arrival,
                player_index,
                outbox,
                entered,
            } => {
                let output = JoiningOutput {
                    index: VisibleIndex::Unmanaged(player_index),
                    outbox,
                    intro: Vec::new(),
                };
                self.enter(arrival, output, entered, std::convert::identity);
            }
            ToWorld::Join {
                arrival,
                slot,
                outbox,
                intro,
                entered,
            } => {
                let output = JoiningOutput {
                    index: VisibleIndex::Reserved(slot),
                    outbox,
                    intro,
                };
                self.join(arrival, output, entered);
            }
            ToWorld::Detach { player, safe } => {
                let _ = self.detach(player).map(|in_safe_zone| safe.send(in_safe_zone));
            }
            ToWorld::Reattach {
                player,
                player_index: index,
                outbox,
                intro,
                attached,
            } => {
                self.reattach(player, Connection { index, outbox }, intro, attached);
            }
            ToWorld::Walk { player, path } => self.queue_walk(player, path, None),
            ToWorld::WalkFrom {
                player,
                player_index,
                path,
            } => self.queue_walk(player, path, Some(player_index)),
            ToWorld::Leave { player } => self.leave(player),
            ToWorld::FinishExit {
                player,
                response,
                ended,
            } => self.finish_exit(player, response, ended),
            ToWorld::Time(now) => self.turn(now),
            ToWorld::Stop => {}
        }
    }

    fn join(
        &mut self,
        arrival: Arrival,
        output: JoiningOutput,
        entered: oneshot::Sender<Result<JoiningPlayer, EnterError>>,
    ) {
        let Some(cleanup) = self.inbox.upgrade() else {
            return;
        };
        self.enter(arrival, output, entered, |player| JoiningPlayer {
            player,
            cleanup: Some(cleanup),
        });
    }

    fn queue_walk(&mut self, player: PlayerId, path: Path, index: Option<u16>) {
        let Some(client) = self.clients.get(&player) else {
            return;
        };
        let Some(connection) = &client.connection else {
            return;
        };
        if index.is_some_and(|index| index != connection.index) {
            return;
        }
        if connection.outbox.is_closed() {
            self.disconnect(player);
            return;
        }
        self.pending.entry(player).or_default().push_back(path);
    }

    fn enter<Joined>(
        &mut self,
        arrival: Arrival,
        JoiningOutput { index, outbox, intro }: JoiningOutput,
        entered: oneshot::Sender<Result<Joined, EnterError>>,
        joined: impl FnOnce(PlayerId) -> Joined,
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
        let connection = Connection {
            index: index.number(),
            outbox,
        };
        if entered.is_closed() || !connection.introduce(intro) {
            self.world.leave(player, &mut Vec::new());
            return;
        }
        self.walks.connect(
            player,
            connection.index,
            &connection.outbox,
            self.limits.pending_messages_per_player,
        );
        self.clients.insert(
            player,
            Client {
                name,
                index,
                connection: Some(connection),
            },
        );
        self.publish_presence();
        if entered.send(Ok(joined(player))).is_err() {
            self.world.leave(player, &mut Vec::new());
            self.walks.disconnect(player);
            self.clients.remove(&player);
            self.publish_presence();
            return;
        }
        self.send_facts(facts, Some(player));
    }

    fn position(&self, player: PlayerId) -> Option<PlayerPosition> {
        let (map, cell) = self.world.where_is(player)?;
        let facing = self.world.facing(player)?;
        Some(PlayerPosition { map, cell, facing })
    }

    fn detach(&mut self, player: PlayerId) -> Option<bool> {
        let client = self.clients.get_mut(&player)?;
        client.connection = None;
        self.walks.disconnect(player);
        self.pending.remove(&player);
        let mut facts = Vec::new();
        self.world.stop_walking(player, &mut facts);
        self.send_facts(facts, None);
        Some(self.world.is_in_a_safe_zone(player))
    }

    fn reattach(
        &mut self,
        player: PlayerId,
        connection: Connection,
        intro: ReentryPackets,
        attached: oneshot::Sender<PlayerPosition>,
    ) {
        let Some(position) = self.position(player) else {
            return;
        };
        let Some(client) = self.clients.get_mut(&player) else {
            return;
        };
        if client.connection.is_some() || connection.outbox.is_closed() || attached.is_closed() {
            return;
        }
        let Some(intro) = intro(position) else {
            return;
        };
        if !connection.introduce(intro) {
            return;
        }
        self.walks.connect(
            player,
            connection.index,
            &connection.outbox,
            self.limits.pending_messages_per_player,
        );
        if attached.send(position).is_err() {
            self.walks.disconnect(player);
            return;
        }
        client.connection = Some(connection);
        self.send_facts(
            vec![Fact::Appeared {
                to: player,
                who: self.world.sightings(player),
            }],
            None,
        );
    }

    fn disconnect(&mut self, player: PlayerId) {
        if self
            .clients
            .get(&player)
            .is_some_and(|client| client.index.retains_player())
        {
            self.detach(player);
        } else {
            self.leave(player);
        }
    }

    fn finish_exit(&mut self, player: PlayerId, response: Packet, ended: oneshot::Sender<bool>) {
        let connection = self
            .clients
            .get_mut(&player)
            .and_then(|client| client.connection.take());
        // The connection receives its exit result before observers see it leave.
        let sent = connection.is_some_and(|connection| connection.outbox.push(response).is_ok());
        self.leave(player);
        let _ = ended.send(sent);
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
        let disconnected: Vec<_> = self
            .clients
            .iter()
            .filter_map(|(&player, client)| client.connection.as_ref()?.outbox.is_closed().then_some(player))
            .collect();
        for player in disconnected {
            self.disconnect(player);
        }
    }

    fn turn(&mut self, now: Duration) {
        let started = Instant::now();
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
        let finished = Instant::now();
        self.completion.send_replace((finished, Some(finished - started)));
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
        for fact in facts {
            let recipient = match &fact {
                Fact::Appeared { to, .. } | Fact::Disappeared { to, .. } | Fact::Walking { to, .. } => *to,
                Fact::WalkRefused { player, .. } => *player,
            };
            let Some(connection) = self
                .clients
                .get(&recipient)
                .and_then(|client| client.connection.as_ref())
            else {
                continue;
            };
            let index = |player| {
                (player == recipient)
                    .then_some(connection.index)
                    .or_else(|| self.clients.get(&player).map(|client| client.index.number()))
            };
            connection.deliver(profile::packets(
                fact,
                index,
                newcomer,
                &self.world,
                self.limits.text_encoding,
            ));
        }
    }
}

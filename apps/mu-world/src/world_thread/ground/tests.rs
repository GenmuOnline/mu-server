//! What a queued pickup may reserve; the test empties the inbox itself, in place of the thread.

use std::net::SocketAddr;
use std::num::{NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::time::Duration;

use game::{Arrival, Cell, ClassKey, Direction, MapNumber, MapRules, PlayerId, Terrain, World};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use super::{GroundCommand, GroundPickupLease, LootDrop, LootGoods, PickupGoods};
use crate::dice::SystemDice;
use crate::world_thread::{
    ConnectionIdentity, Features, JoiningOutput, OnlineTarget, RelocationRequest, Simulation, ToWorld, VisibleIndex,
    WorldHandle, WorldLimits, simulation,
};

mod shots;

const MAP: MapNumber = MapNumber(0);
const ELSEWHERE: MapNumber = MapNumber(1);
const HERO: Cell = Cell { x: 100, y: 100 };
const INDEX: u16 = 1;
const LIFE: Duration = Duration::from_secs(30);

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

/// One player standing where the piles fall.
struct Floor {
    sim: Simulation,
    handle: WorldHandle,
    inbox: mpsc::UnboundedReceiver<ToWorld>,
    player: PlayerId,
    _socket: TcpStream,
    _shutdown: tokio_util::sync::DropGuard,
}

impl Floor {
    async fn new(capacity: u16) -> Self {
        Self::prepared(capacity, |_, _| {}).await
    }

    async fn prepared(capacity: u16, setup: fn(&mut World, &mut SystemDice)) -> Self {
        let limits = WorldLimits {
            pending_messages_per_player: NonZeroUsize::MIN,
            messages_per_player_per_turn: NonZeroUsize::MIN,
            text_encoding: TextEncoding::Windows1252,
            trade_invite_duration: Duration::from_secs(30),
        };
        let mut world = World::new(
            [(MAP, open_map()), (ELSEWHERE, open_map())].into(),
            crate::test_monsters::HIT_RULES,
            crate::test_monsters::engagement_rules(),
        );
        assert!(world.set_ground_capacity(capacity));
        let mut dice = SystemDice::from_system().expect("dice");
        setup(&mut world, &mut dice);
        let (handle, mut sim, inbox) = simulation(world, limits, dice, Features::default());

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address: SocketAddr = listener.local_addr().expect("address");
        let (send, mut outboxes) = mpsc::unbounded_channel();
        let shutdown = CancellationToken::new();
        tokio::spawn(runtime::serve(
            listener,
            service(),
            move |_, outbox: Outbox| {
                assert!(send.send(outbox).is_ok());
                IdleSession
            },
            shutdown.clone(),
        ));
        let socket = TcpStream::connect(address).await.expect("connect");
        let outbox = outboxes.recv().await.expect("outbox");

        let output = JoiningOutput::new(VisibleIndex::Unmanaged(INDEX), outbox, [0xff; 17]);
        let arrival = Arrival {
            name: "Hero".into(),
            class: ClassKey("dark_knight".into()),
            map: MAP,
            cell: HERO,
            facing: Direction::South,
        };
        let (entered, mut player) = oneshot::channel();
        sim.enter(arrival, output, entered, |_, _| true);
        let player = player.try_recv().expect("reply").expect("entered");
        Self {
            sim,
            handle,
            inbox,
            player,
            _socket: socket,
            _shutdown: shutdown.drop_guard(),
        }
    }

    /// Asks as a request that arrives and is queued at once.
    fn ask(&self, key: u16) -> oneshot::Receiver<GroundPickupLease> {
        self.ask_having_seen(key, self.handle.ground_revision())
    }

    fn ask_having_seen(&self, key: u16, seen: u64) -> oneshot::Receiver<GroundPickupLease> {
        let (reply, lease) = oneshot::channel();
        let queued = self.handle.queue_ground_pickup(self.player, INDEX, (key, seen), reply);
        assert!(queued.is_ok());
        lease
    }

    /// The hero as a staff move finds them, reserved until the move is committed.
    fn staff_target(&mut self) -> OnlineTarget {
        let (reply, mut found) = oneshot::channel();
        let lookup = RelocationRequest::Lookup {
            actor: ConnectionIdentity {
                player: self.player,
                index: INDEX,
            },
            target: None,
            reply,
        };
        assert!(self.handle.send(ToWorld::Relocation(lookup)).is_ok());
        self.run_inbox();
        found.try_recv().expect("reply").expect("a target")
    }

    fn queue_move(
        &self,
        target: OnlineTarget,
        map: MapNumber,
    ) -> oneshot::Receiver<crate::world_thread::RelocationOutcome> {
        let (reply, moved) = oneshot::channel();
        let commit = RelocationRequest::Commit {
            target,
            map,
            cell: HERO,
            zen: None,
            reply,
        };
        assert!(self.handle.send(ToWorld::Relocation(commit)).is_ok());
        moved
    }

    /// Queues a pile and returns without knowing its key.
    fn queue_pile(&self, amount: u32) {
        let (reply, _) = oneshot::channel();
        let command = GroundCommand::PlaceLoot {
            drop: pile(amount),
            reply,
        };
        assert!(self.handle.send(ToWorld::Ground(command)).is_ok());
    }

    fn run_inbox(&mut self) {
        while let Ok(message) = self.inbox.try_recv() {
            self.sim.handle(message);
        }
    }
}

#[tokio::test]
async fn cancelling_a_delivered_death_reservation_frees_the_only_floor_slot() {
    let mut floor = Floor::new(1).await;
    let handle = floor.handle.clone();
    let mut received = Box::pin(handle.reserve_death_drop(MAP, 9, HERO));
    std::future::poll_fn(|context| {
        assert!(received.as_mut().poll(context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    floor.run_inbox();
    drop(received);
    floor.run_inbox();

    assert!(floor.sim.world.reserve_ground_drop_on(MAP, 10, HERO).is_some());
}

fn open_map() -> MapRules {
    MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(300),
        start_tolerance_cells: 1,
        longest_path_steps: 14,
    }
}

fn service() -> Service {
    let wait = Duration::from_secs(30);
    Service {
        transport: Transport {
            layer: Arc::new(Plain),
            encrypted: false,
        },
        limits: Limits {
            connections: 1,
            connections_per_address: 1,
            request_bytes: 8192,
            requests_per_second: 50,
            first_request: wait,
            idle: wait,
            write: wait,
            outbox_bytes: 8192,
        },
        stats: Stats::default(),
    }
}

fn pile(amount: u32) -> LootDrop {
    LootDrop {
        map: MAP,
        cell: HERO,
        owner: None,
        access: content::LootAccess::Public,
        priority: Duration::ZERO,
        lifetime: LIFE,
        goods: LootGoods::Zen(NonZeroU32::new(amount).expect("a pile holds something")),
    }
}

fn zen(lease: &GroundPickupLease) -> Option<u32> {
    match &lease.goods {
        PickupGoods::Loot(LootGoods::Zen(amount)) => Some(amount.get()),
        PickupGoods::Loot(LootGoods::Item { .. }) | PickupGoods::Stored { .. } => None,
    }
}

#[tokio::test]
async fn a_queued_pickup_never_reserves_a_pile_that_appeared_after_it() {
    let mut floor = Floor::new(1).await;
    let asked = floor.sim.place_loot(pile(10)).expect("room").key;

    // The turn that ends the asked pile and leaves another under its key is still queued.
    assert!(floor.handle.send(ToWorld::Time(LIFE)).is_ok());
    floor.queue_pile(100);
    let mut late = floor.ask(asked);
    floor.run_inbox();

    assert_eq!(late.try_recv().ok().as_ref().and_then(zen), None);
    let mut next = floor.ask(asked);
    floor.run_inbox();
    assert_eq!(next.try_recv().ok().as_ref().and_then(zen), Some(100));
}

#[tokio::test]
async fn a_pile_appearing_under_another_key_leaves_a_queued_pickup_valid() {
    let mut floor = Floor::new(2).await;
    let asked = floor.sim.place_loot(pile(10)).expect("room").key;

    floor.queue_pile(100);
    let mut lease = floor.ask(asked);
    floor.run_inbox();

    assert_eq!(lease.try_recv().ok().as_ref().and_then(zen), Some(10));
}

#[tokio::test]
async fn a_pickup_queued_behind_a_move_never_reserves_the_destination_pile_under_its_key() {
    let mut floor = Floor::new(1).await;
    let asked = floor.sim.place_loot(pile(10)).expect("room").key;
    let other = LootDrop {
        map: ELSEWHERE,
        ..pile(100)
    };
    assert_eq!(floor.sim.place_loot(other).expect("room").key, asked);

    let target = floor.staff_target();
    let mut moved = floor.queue_move(target, ELSEWHERE);
    let mut late = floor.ask(asked);
    floor.run_inbox();

    assert_eq!(
        moved.try_recv().ok(),
        Some(crate::world_thread::RelocationOutcome::Moved)
    );
    assert_eq!(late.try_recv().ok().as_ref().and_then(zen), None);
    let mut next = floor.ask(asked);
    floor.run_inbox();
    assert_eq!(next.try_recv().ok().as_ref().and_then(zen), Some(100));
}

#[tokio::test]
async fn a_pickup_delayed_before_it_is_queued_never_reserves_a_later_pile() {
    let mut floor = Floor::new(1).await;
    let asked = floor.sim.place_loot(pile(10)).expect("room").key;
    let seen = floor.handle.ground_revision();

    // The request is still being admitted when the world replaces the pile.
    assert!(floor.handle.send(ToWorld::Time(LIFE)).is_ok());
    floor.queue_pile(100);
    floor.run_inbox();
    let mut late = floor.ask_having_seen(asked, seen);
    floor.run_inbox();

    assert_eq!(late.try_recv().ok().as_ref().and_then(zen), None);
    let mut next = floor.ask(asked);
    floor.run_inbox();
    assert_eq!(next.try_recv().ok().as_ref().and_then(zen), Some(100));
}

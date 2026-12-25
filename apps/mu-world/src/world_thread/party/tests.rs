//! How long an invitation waits, measured from when it was asked and not from the last turn.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::Duration;

use game::party::PartyRules;
use game::{Arrival, Cell, ClassKey, Direction, MapNumber, MapRules, PlayerId, Terrain, World};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use super::super::{Features, JoiningOutput, Simulation, VisibleIndex, WorldLimits, simulation};
use super::PartyAction;
use crate::dice::SystemDice;

const TIMEOUT: Duration = Duration::from_secs(5);
const TURN: Duration = Duration::from_secs(1);
const AFTER_THE_TURN: Duration = Duration::from_millis(49);
const LEADER: u16 = 1;
const GUEST: u16 = 2;

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

struct Member {
    player: PlayerId,
    outbox: Outbox,
    // Dropping it would close the connection.
    _socket: TcpStream,
}

struct Stage {
    sim: Simulation,
    address: SocketAddr,
    outboxes: UnboundedReceiver<Outbox>,
    _shutdown: tokio_util::sync::DropGuard,
}

impl Stage {
    async fn new() -> Self {
        let map = MapRules {
            terrain: Terrain::new(Box::new([0; 65_536])),
            view_cells: 15,
            step: Duration::from_millis(300),
            start_tolerance_cells: 1,
            longest_path_steps: 14,
        };
        let limits = WorldLimits {
            pending_messages_per_player: NonZeroUsize::MIN,
            messages_per_player_per_turn: NonZeroUsize::MIN,
            text_encoding: TextEncoding::Windows1252,
            trade_invite_duration: Duration::from_secs(30),
        };
        let features = Features {
            party: Some(PartyRules::new(5, 130, TIMEOUT).expect("valid rules")),
            ..Features::default()
        };
        let dice = SystemDice::from_system().expect("dice");
        let world = World::new([(MapNumber(0), map)].into());
        let (_, sim, _) = simulation(world, limits, dice, features);
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let (send, outboxes) = unbounded_channel();
        let shutdown = CancellationToken::new();
        tokio::spawn(runtime::serve(
            listener,
            service(),
            move |_, outbox| {
                assert!(send.send(outbox).is_ok());
                IdleSession
            },
            shutdown.clone(),
        ));
        Self {
            sim,
            address,
            outboxes,
            _shutdown: shutdown.drop_guard(),
        }
    }

    async fn join(&mut self, name: &str, index: u16, cell: Cell) -> Member {
        let socket = TcpStream::connect(self.address).await.expect("connect");
        let outbox = self.outboxes.recv().await.expect("outbox");
        let output = JoiningOutput::new(VisibleIndex::Unmanaged(index), outbox.clone(), [0xff; 17]);
        let arrival = Arrival {
            name: name.to_owned(),
            class: ClassKey("dark_knight".into()),
            map: MapNumber(0),
            cell,
            facing: Direction::South,
        };
        let (entered, mut player) = oneshot::channel();
        self.sim.enter(arrival, output, entered, |_, _| true);
        Member {
            player: player.try_recv().expect("reply").expect("entered"),
            outbox,
            _socket: socket,
        }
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
            connections: 2,
            connections_per_address: 2,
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

/// Invites between two turns and accepts `after` that; says whether the party formed.
async fn accepted(after: Duration, a_turn_in_between: bool) -> bool {
    let mut stage = Stage::new().await;
    let leader = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let guest = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    let sim = &mut stage.sim;
    sim.turn(TURN);
    let asked = sim.party_epoch + TURN + AFTER_THE_TURN;
    let invite = PartyAction::Invite(GUEST);
    sim.handle_party((leader.player, LEADER, &leader.outbox), invite, asked);

    if a_turn_in_between {
        sim.expire_party_invitations(asked + after);
    }
    let answer = PartyAction::Answer {
        inviter: LEADER,
        accept: true,
    };
    sim.handle_party((guest.player, GUEST, &guest.outbox), answer, asked + after);

    sim.party_slots(leader.player).is_some()
}

#[tokio::test]
async fn an_invitation_can_be_accepted_until_its_whole_time_has_passed() {
    let just_in_time = TIMEOUT - Duration::from_millis(1);

    assert!(accepted(just_in_time, false).await, "with no turn in between");
    assert!(accepted(just_in_time, true).await, "after a turn");
}

#[tokio::test]
async fn an_invitation_is_over_once_its_time_has_passed() {
    assert!(!accepted(TIMEOUT, false).await, "with no turn in between");
    assert!(!accepted(TIMEOUT, true).await, "after a turn");
}

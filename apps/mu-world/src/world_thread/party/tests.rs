//! Invitations on the world thread: how long one waits, and who hears that it failed.

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::party::PartyRules;
use game::{Arrival, Cell, ClassKey, Direction, MapNumber, MapRules, Npc, NpcKind, PlayerId, Terrain, World};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::super::{
    Attachment, Features, JoiningOutput, NpcTalkResult, Simulation, ToWorld, TradeCommand, VisibleIndex, WorldLimits,
    simulation,
};
use super::PartyAction;
use crate::dice::SystemDice;

mod life;

const TIMEOUT: Duration = Duration::from_secs(5);
const TURN: Duration = Duration::from_secs(1);
const AFTER_THE_TURN: Duration = Duration::from_millis(49);
const LEADER: u16 = 1;
const GUEST: u16 = 2;
// NPC numbers are their own: the first one does not name the first player.
const VAULT: u16 = 1;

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
    socket: TcpStream,
}

impl Member {
    /// The party packets received up to the first list, which a test asks for to close them.
    async fn party_packets(&mut self) -> Vec<Vec<u8>> {
        let mut unread = Vec::new();
        let mut party = Vec::new();
        while !party
            .last()
            .is_some_and(|packet: &Vec<u8>| packet.get(2) == Some(&0x42))
        {
            let mut chunk = [0; 512];
            let read = timeout(Duration::from_secs(3), self.socket.read(&mut chunk))
                .await
                .expect("the list arrives")
                .expect("read");
            assert_ne!(read, 0, "connection closed");
            unread.extend_from_slice(&chunk[..read]);
            party.extend(std::iter::from_fn(|| take_packet(&mut unread)).filter(|packet| is_party(packet)));
        }
        party
    }
}

fn take_packet(unread: &mut Vec<u8>) -> Option<Vec<u8>> {
    let length = match *unread.as_slice() {
        [0xc1 | 0xc3, length, ..] => usize::from(length),
        [0xc2 | 0xc4, high, low, ..] => usize::from(u16::from_be_bytes([high, low])),
        _ => return None,
    };
    (unread.len() >= length).then(|| unread.drain(..length).collect())
}

fn is_party(packet: &[u8]) -> bool {
    matches!(packet, [0xc1, _, 0x40..=0x44, ..])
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
            party: Some(PartyRules::new(5, 130, TIMEOUT, TURN, 10).expect("valid rules")),
            ..Features::default()
        };
        let dice = SystemDice::from_system().expect("dice");
        let world = world_with_a_vault(map);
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
            socket,
        }
    }
}

/// A vault within reach of where the tests stand their players.
fn world_with_a_vault(map: MapRules) -> World {
    let mut world = World::new(
        [(MapNumber(0), map)].into(),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    let vault = Npc {
        key: "vault".into(),
        kind: NpcKind::Vault,
        map: MapNumber(0),
        cell: Cell { x: 141, y: 75 },
        facing: Direction::South,
        class: 240,
        interaction_range: 5,
    };
    assert!(world.set_npcs(vec![vault]));
    world
}

fn service() -> Service {
    let wait = Duration::from_secs(30);
    Service {
        transport: Transport {
            layer: Arc::new(Plain),
            encrypted: false,
        },
        limits: Limits {
            connections: 4,
            connections_per_address: 4,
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

#[tokio::test]
async fn both_hear_of_an_acceptance_refused_because_the_leader_got_busy() {
    let mut stage = Stage::new().await;
    let mut leader = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let mut guest = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    let sim = &mut stage.sim;
    let at = sim.party_epoch;
    let invite = PartyAction::Invite(GUEST);
    sim.handle_party((leader.player, LEADER, &leader.outbox), invite, at);
    let client = sim.clients.get_mut(&leader.player).expect("joined");
    let Attachment::Online(connection) = &mut client.attachment else {
        panic!("online");
    };
    connection.vault_selecting = true;

    let answer = PartyAction::Answer {
        inviter: LEADER,
        accept: true,
    };
    sim.handle_party((guest.player, GUEST, &guest.outbox), answer, at);
    sim.handle_party((leader.player, LEADER, &leader.outbox), PartyAction::List, at);
    sim.handle_party((guest.player, GUEST, &guest.outbox), PartyAction::List, at);

    let busy = vec![0xc1, 4, 0x41, 0];
    let no_party = vec![0xc1, 5, 0x42, 0, 0];
    let invitation = vec![0xc1, 5, 0x40, 0, 1];
    assert_eq!(
        guest.party_packets().await,
        [invitation, busy.clone(), no_party.clone()]
    );
    assert_eq!(leader.party_packets().await, [busy, no_party]);
}

/// An invitation whose time is over, with no turn or party request since to notice it.
async fn lapsed_invitation() -> (Stage, Member, Member) {
    let mut stage = Stage::new().await;
    let leader = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let guest = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    let sim = &mut stage.sim;
    sim.party_epoch = Instant::now().checked_sub(TIMEOUT).expect("a clock that old");
    let invite = PartyAction::Invite(GUEST);
    sim.handle_party((leader.player, LEADER, &leader.outbox), invite, sim.party_epoch);
    assert!(sim.party_pending(leader.player) && sim.party_pending(guest.player));
    (stage, leader, guest)
}

#[tokio::test]
async fn a_lapsed_invitation_is_over_when_either_player_talks_to_an_npc() {
    for asks in [LEADER, GUEST] {
        let (mut stage, leader, guest) = lapsed_invitation().await;
        let player = if asks == LEADER { leader.player } else { guest.player };
        let (reply, mut answer) = oneshot::channel();

        stage.sim.handle(ToWorld::TalkToNpc {
            player,
            player_index: asks,
            npc_index: VAULT,
            reply,
        });

        let answer = answer.try_recv();
        assert!(
            matches!(answer, Ok(NpcTalkResult::VaultReserved(_))),
            "asked by {asks}: {answer:?}"
        );

        assert!(!stage.sim.party_pending(leader.player), "asked by {asks}");
        assert!(!stage.sim.party_pending(guest.player), "asked by {asks}");
    }
}

#[tokio::test]
async fn a_lapsed_invitation_does_not_keep_either_player_from_trading() {
    for asks in [LEADER, GUEST] {
        let (mut stage, leader, guest) = lapsed_invitation().await;
        let (from, target) = if asks == LEADER {
            (&leader, GUEST)
        } else {
            (&guest, LEADER)
        };
        let (reply, mut offered) = oneshot::channel();

        stage.sim.handle(ToWorld::Trade(TradeCommand::InviteBound {
            player: from.player,
            index: asks,
            outbox: from.outbox.clone(),
            target,
            reply,
        }));

        assert_eq!(offered.try_recv(), Ok(true), "asked by {asks}");
    }
}

#[tokio::test]
async fn a_party_invitation_can_neither_reach_nor_come_from_a_hidden_player() {
    let mut stage = Stage::new().await;
    let leader = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let guest = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    let sim = &mut stage.sim;
    assert!(sim.world.set_hidden(guest.player, true, &mut Vec::new()));
    let now = sim.party_epoch;
    for (from, index, to) in [(&leader, LEADER, GUEST), (&guest, GUEST, LEADER)] {
        sim.handle_party((from.player, index, &from.outbox), PartyAction::Invite(to), now);
        assert!(!sim.party_pending(leader.player));
        assert!(!sim.party_pending(guest.player));
    }
}

#[tokio::test]
async fn hiding_closes_a_pending_party_invitation() {
    let mut stage = Stage::new().await;
    let leader = stage.join("Anna", LEADER, Cell { x: 141, y: 74 }).await;
    let guest = stage.join("Bruno", GUEST, Cell { x: 142, y: 74 }).await;
    let sim = &mut stage.sim;
    let now = sim.party_epoch;
    sim.handle_party((leader.player, LEADER, &leader.outbox), PartyAction::Invite(GUEST), now);
    assert!(sim.party_pending(guest.player));
    let actor = crate::world_thread::ConnectionIdentity {
        player: leader.player,
        index: LEADER,
    };
    assert!(matches!(
        sim.set_hidden(actor, true),
        crate::world_thread::VisibilityOutcome::Applied
    ));

    assert!(!sim.party_pending(leader.player));
    assert!(!sim.party_pending(guest.player));
    sim.handle_party(
        (guest.player, GUEST, &guest.outbox),
        PartyAction::Answer {
            inviter: LEADER,
            accept: true,
        },
        now,
    );
    assert!(sim.party_slots(guest.player).is_none());
}

//! What the client is told about the lasting skills on a player.

use std::net::SocketAddr;
use std::num::{NonZeroU8, NonZeroUsize};
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::items::{ClassRequirement, Requirements};
use game::skills::{
    AreaLimits, ClientSkill, Quantity, Restored, SkillAction, SkillBook, SkillCatalog, SkillKey, SkillKind, SkillPlace,
    SkillTarget, Terms,
};
use game::{
    Arrival, AttackReachRules, AttackSpeedMode, AttackSpeedRules, Barrier, CastTarget, Cell, ClassKey,
    CombatAttributes, CountedHands, CriticalIncrease, Direction, Fact, Fortitude, MapNumber, MapRules, PlayerId, Raise,
    Stats as Points, Support, SupportCast, Terrain, WeaponReach, World,
};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::super::cast::CastRequest;
use super::super::{
    Attachment, AttackRules, Connection, Features, JoiningOutput, Simulation, ToWorld, VisibleIndex, WorldLimits,
    simulation,
};
use super::Deliveries;
use crate::combat::PlayerCombat;
use crate::dice::SystemDice;

const NEAR: Cell = Cell { x: 141, y: 74 };
const FAR: Cell = Cell { x: 20, y: 20 };

// The keys are arbitrary: the client knows each skill by its number alone.
const GUARD: (&str, u8) = ("guard", 18);
const WARD: (&str, u8) = ("ward", 27);
const EDGE: (&str, u8) = ("edge", 28);
const SHELL: (&str, u8) = ("shell", 16);
const VIGOR: (&str, u8) = ("vigor", 48);
const FURY: (&str, u8) = ("fury", 64);

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

struct Viewer {
    player: PlayerId,
    socket: TcpStream,
    seen: Vec<u8>,
}

impl Viewer {
    /// Reads until these bytes arrive and tells where they start.
    async fn expects(&mut self, bytes: &[u8]) -> usize {
        loop {
            if let Some(at) = self.seen.windows(bytes.len()).position(|window| window == bytes) {
                return at;
            }
            self.read().await;
        }
    }

    async fn read(&mut self) {
        let mut chunk = [0; 512];
        let read = timeout(Duration::from_secs(3), self.socket.read(&mut chunk))
            .await
            .unwrap_or_else(|_| panic!("nothing more after {:x?}", self.seen))
            .expect("read");
        assert_ne!(read, 0, "connection closed");
        self.seen.extend_from_slice(&chunk[..read]);
    }

    fn has_seen(&self, bytes: &[u8]) -> bool {
        self.seen.windows(bytes.len()).any(|window| window == bytes)
    }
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
        let dice = SystemDice::from_system().expect("dice");
        let world = World::new(
            [(MapNumber(0), map)].into(),
            crate::test_monsters::HIT_RULES,
            crate::test_monsters::engagement_rules(),
        );
        let (_, mut sim, _) = simulation(world, limits, dice, Features::default());
        sim.attacks.rules = Some(rules());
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

    async fn join(&mut self, name: &str, index: u16, cell: Cell) -> Viewer {
        let socket = TcpStream::connect(self.address).await.expect("connect");
        let outbox = self.outboxes.recv().await.expect("outbox");
        let output = JoiningOutput::new(VisibleIndex::Unmanaged(index), outbox, [0xff; 17]);
        let arrival = Arrival {
            name: name.to_owned(),
            class: ClassKey("dark_knight".into()),
            map: MapNumber(0),
            cell,
            facing: Direction::South,
        };
        let (entered, mut player) = oneshot::channel();
        self.sim.enter(arrival, output, entered, |_, _| true);
        let player = player.try_recv().expect("reply").expect("entered");
        Viewer {
            player,
            socket,
            seen: Vec::new(),
        }
    }

    /// Loses the connection and returns on another one; tells when that one was being introduced.
    async fn come_back(&mut self, viewer: &mut Viewer, index: u16) -> Instant {
        self.sim.detach(viewer.player);
        viewer.socket = TcpStream::connect(self.address).await.expect("connect");
        viewer.seen.clear();
        let outbox = self.outboxes.recv().await.expect("outbox");
        let connection = Connection::new(index, outbox);
        let (attached, _position) = oneshot::channel();
        let (introducing, introduced) = std::sync::mpsc::channel();
        let introduce = Box::new(move |_, _: &Outbox| introducing.send(Instant::now()).is_ok());
        assert!(self.sim.reattach(viewer.player, connection, introduce, attached));
        introduced.try_recv().expect("introduced")
    }

    /// Gives a joined player 100 mana and the ward, which lasts and costs 10.
    fn arm(&mut self, player: PlayerId) {
        let ward = SkillKey(WARD.0.to_owned());
        let mut book = SkillBook::new(20, [ward.clone()].into());
        let place = SkillPlace {
            position: 0,
            skill: ward,
            level: 0,
        };
        assert_eq!(book.restore(place), Restored::Listed);
        let combat = PlayerCombat::entering(attributes(), 100.0, 100.0)
            .of_class("dark_knight")
            .with_skills(book, Arc::new(catalog()));
        self.sim.clients.get_mut(&player).expect("joined").combat = Some(combat);
        let points = Points {
            strength: 1,
            agility: 1,
            vitality: 1,
            energy: 1,
            command: None,
        };
        assert!(self.sim.world.set_stats(player, points));
    }

    /// Marks the player's life as starting now, as standing up does.
    fn renew(&mut self, player: PlayerId) {
        let client = self.sim.clients.get_mut(&player).expect("joined");
        let Attachment::Online(connection) = &mut client.attachment else {
            panic!("online");
        };
        connection.renewed = Instant::now();
    }

    /// One turn with the ward cast by the connection `own` on whoever it numbers `target`.
    fn ward(&mut self, player: PlayerId, own: u16, target: u16) {
        self.ward_asked(player, (own, target), Instant::now());
    }

    fn ward_asked(&mut self, player: PlayerId, (own, target): (u16, u16), received: Instant) {
        let request = CastRequest {
            player,
            player_index: own,
            skill: Some(SkillKey(WARD.0.to_owned())),
            target,
            received,
        };
        self.sim.handle(ToWorld::Cast(request));
        self.sim.turn(Duration::from_secs(1));
    }

    fn mana(&self, player: PlayerId) -> f32 {
        self.sim.clients[&player].combat.as_ref().expect("armed").mana()
    }

    fn deliveries(&self) -> Deliveries<'_> {
        Deliveries::new(
            &self.sim.clients,
            &self.sim.ground_items,
            TextEncoding::Windows1252,
            Arc::new(catalog()),
        )
    }

    fn end(&self, player: PlayerId, skills: &[(&str, u8)]) {
        let keys: Vec<_> = skills.iter().map(|&(key, _)| SkillKey(key.to_owned())).collect();
        self.deliveries().aid_ended(&self.sim.world, player, &keys);
    }

    fn cast(&self, caster: PlayerId, (key, _): (&str, u8), receiver: PlayerId) {
        let watchers = std::iter::once(caster).chain(self.sim.world.player_observers(caster));
        let facts = watchers
            .map(|to| Fact::SkillCast {
                to,
                who: caster,
                skill: SkillKey(key.to_owned()),
                target: CastTarget::Player(receiver),
                succeeded: true,
            })
            .collect();
        self.deliveries().queue(&self.sim.world, facts, None);
    }

    fn buff(&mut self, player: PlayerId, (key, _): (&str, u8), support: &Support) {
        let skill = SkillKey(key.to_owned());
        let cast = SupportCast {
            caster: player,
            receiver: player,
            skill: &skill,
            support,
            stats: Requirements::default(),
            skill_level: 0,
            receiver_base_health: 100.0,
            left_hand: None,
        };
        self.sim.world.support(cast, self.sim.now).expect("accepted");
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

fn rules() -> AttackRules {
    let tenths = |value| NonZeroU8::new(value).expect("a positive reach");
    let ms = Duration::from_millis;
    let speed = AttackSpeedRules::new(
        AttackSpeedMode::Observe,
        NonZeroU8::MIN,
        ms(800),
        Duration::ZERO,
        ms(200),
    );
    AttackRules {
        speed: speed.expect("valid rules"),
        reach: AttackReachRules {
            hand: tenths(18),
            spear: tenths(22),
            bow: tenths(60),
        },
        skills: Arc::new(catalog()),
        area_skills: AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

fn catalog() -> SkillCatalog {
    let mut catalog = SkillCatalog::default();
    for (key, number) in [GUARD, WARD, EDGE, SHELL, VIGOR, FURY] {
        let skill = SkillKind {
            key: SkillKey(key.to_owned()),
            client: ClientSkill { number },
            classes: vec![ClassRequirement {
                key: ClassKey("dark_knight".into()),
                promoted: false,
            }],
            requires: Default::default(),
            mana: 10,
            ag: 0,
            range: 6,
            target: SkillTarget::Ally,
            action: action_of(number),
        };
        catalog.insert(skill).expect("distinct skills");
    }
    catalog
}

// Only the ward is cast in a turn; the others are told from facts and supports built by hand.
fn action_of(number: u8) -> SkillAction {
    if number == WARD.1 {
        SkillAction::Support(Support::RaiseDefense(raise()))
    } else {
        SkillAction::Teleport { reach: 1 }
    }
}

fn attributes() -> CombatAttributes {
    CombatAttributes {
        level: 7,
        right_hand: [1, 2],
        left_hand: [1, 2],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 1,
        defense: 1,
        dodge: 1,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 100.0,
        max_ag: 20,
    }
}

fn fixed(base: u16) -> Quantity {
    Quantity {
        terms: Terms {
            base: Some(base),
            ..Terms::default()
        },
        by_class: Vec::new(),
    }
}

fn raise() -> Raise {
    Raise {
        amount: fixed(5),
        seconds: fixed(60),
        class_percents: Vec::new(),
    }
}

#[tokio::test]
async fn an_ended_skill_is_cancelled_for_its_holder_and_for_those_who_see_them() {
    let mut stage = Stage::new().await;
    let mut holder = stage.join("Alice", 1, NEAR).await;
    let mut observer = stage.join("Bobby", 2, NEAR).await;
    let mut stranger = stage.join("Carol", 3, FAR).await;

    stage.end(holder.player, &[WARD]);
    stage.end(stranger.player, &[WARD]);

    holder.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
    observer.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
    stranger.expects(&[0xc1, 6, 0x1b, 27, 0, 3]).await;
    assert!(!stranger.has_seen(&[0xc1, 6, 0x1b, 27, 0, 1]));
}

#[tokio::test]
async fn the_end_of_the_shield_defense_is_not_announced() {
    let mut stage = Stage::new().await;
    let mut holder = stage.join("Alice", 1, NEAR).await;

    stage.end(holder.player, &[GUARD, EDGE]);

    holder.expects(&[0xc1, 6, 0x1b, 28, 0, 1]).await;
    assert!(!holder.has_seen(&[0xc1, 6, 0x1b, 18]));
}

#[tokio::test]
async fn the_end_of_the_critical_increase_is_announced_with_its_number() {
    let mut stage = Stage::new().await;
    let mut holder = stage.join("Alice", 1, NEAR).await;

    stage.end(holder.player, &[FURY]);

    holder.expects(&[0xc1, 6, 0x1b, 64, 0, 1]).await;
}

#[tokio::test]
async fn a_player_who_comes_into_view_wears_the_marks_of_their_active_skills() {
    let mut stage = Stage::new().await;
    let holder = stage.join("Alice", 1, NEAR).await;
    let player = holder.player;
    stage.buff(player, WARD, &Support::RaiseDefense(raise()));
    stage.buff(player, EDGE, &Support::RaiseDamage(raise()));
    let barrier = Barrier {
        percent: fixed(10),
        mana_cost_percent: 1,
        seconds: fixed(60),
    };
    stage.buff(player, SHELL, &Support::Barrier(barrier));
    let fortitude = Fortitude {
        percent: fixed(10),
        seconds: fixed(60),
    };
    stage.buff(player, VIGOR, &Support::Fortitude(fortitude));
    let increase = CriticalIncrease {
        percent: fixed(150),
        seconds: fixed(60),
    };
    stage.buff(player, FURY, &Support::CriticalIncrease(increase));

    let mut observer = stage.join("Bobby", 2, NEAR).await;

    // One player of key 1; the cell, class, equipment and a hole come before the effects.
    let record = [0xc2, 0, 49, 0x12, 1, 0, 1];
    let at = observer.expects(&record).await + record.len() + 22;
    while observer.seen.len() < at + 4 {
        observer.read().await;
    }
    // 16 is 0x100, 27 is 0x8, 28 is 0x4, 48 is 0x10 and 64 is 0x800.
    assert_eq!(observer.seen[at..at + 4], [0x1c, 0x09, 0, 0]);
}

#[tokio::test]
async fn the_shield_defense_is_an_action_with_the_real_facing_and_only_for_the_others() {
    let mut stage = Stage::new().await;
    let mut holder = stage.join("Alice", 1, NEAR).await;
    let mut observer = stage.join("Bobby", 2, NEAR).await;

    stage.cast(holder.player, GUARD, holder.player);
    stage.end(holder.player, &[WARD]);

    // South is 5 on the wire.
    observer.expects(&[0xc1, 7, 0x18, 0, 1, 5, 0x12]).await;
    holder.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
    assert!(!holder.has_seen(&[0xc1, 7, 0x18]));
    assert!(!holder.has_seen(&[0xc3, 8, 0x19, 18]));
    observer.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
    assert!(!observer.has_seen(&[0xc3, 8, 0x19, 18]));
}

#[tokio::test]
async fn the_critical_increase_succeeds_only_for_its_receiver_so_it_plays_once() {
    let mut stage = Stage::new().await;
    let mut holder = stage.join("Alice", 1, NEAR).await;
    let mut observer = stage.join("Bobby", 2, NEAR).await;

    stage.cast(holder.player, FURY, holder.player);

    holder.expects(&[0xc3, 8, 0x19, 64, 0, 1, 0x80, 1]).await;
    observer.expects(&[0xc3, 8, 0x19, 64, 0, 1, 0, 1]).await;
}

/// Alice, first numbered 1 and back as 3, beside Bobby, numbered 2.
async fn returned_pair() -> (Stage, Viewer, Viewer) {
    let mut stage = Stage::new().await;
    let mut returned = stage.join("Alice", 1, NEAR).await;
    let friend = stage.join("Bobby", 2, NEAR).await;
    stage.arm(returned.player);
    stage.arm(friend.player);
    stage.come_back(&mut returned, 3).await;
    (stage, returned, friend)
}

#[tokio::test]
async fn a_returned_player_supports_themselves_by_their_new_number() {
    let (mut stage, mut returned, mut friend) = returned_pair().await;

    stage.ward(returned.player, 3, 3);

    returned.expects(&[0xc3, 8, 0x19, 27, 0, 3, 0x80, 3]).await;
    friend.expects(&[0xc3, 8, 0x19, 27, 0, 1, 0x80, 1]).await;

    stage.sim.turn(Duration::from_secs(62));

    returned.expects(&[0xc1, 6, 0x1b, 27, 0, 3]).await;
    friend.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
}

#[tokio::test]
async fn others_support_a_returned_player_by_the_number_they_still_see() {
    let (mut stage, mut returned, mut friend) = returned_pair().await;

    stage.ward(friend.player, 2, 1);

    returned.expects(&[0xc3, 8, 0x19, 27, 0, 2, 0x80, 3]).await;
    friend.expects(&[0xc3, 8, 0x19, 27, 0, 2, 0x80, 1]).await;

    stage.sim.turn(Duration::from_secs(62));

    returned.expects(&[0xc1, 6, 0x1b, 27, 0, 3]).await;
    friend.expects(&[0xc1, 6, 0x1b, 27, 0, 1]).await;
}

#[tokio::test]
async fn the_number_left_behind_no_longer_names_the_returned_player_to_themselves() {
    let (mut stage, returned, _friend) = returned_pair().await;

    stage.ward(returned.player, 3, 1);

    assert_eq!(stage.mana(returned.player), 100.0);
}

/// Alice, numbered 1, beside Bobby, numbered 2, both able to cast the ward.
async fn armed_pair() -> (Stage, Viewer, Viewer) {
    let mut stage = Stage::new().await;
    let alice = stage.join("Alice", 1, NEAR).await;
    let bobby = stage.join("Bobby", 2, NEAR).await;
    stage.arm(alice.player);
    stage.arm(bobby.player);
    (stage, alice, bobby)
}

#[tokio::test]
async fn a_support_asked_before_the_receiver_returned_is_not_given_to_the_new_connection() {
    let (mut stage, mut returned, friend) = armed_pair().await;
    let received = Instant::now();
    stage.come_back(&mut returned, 3).await;

    stage.ward_asked(friend.player, (2, 1), received);
    assert_eq!(stage.mana(friend.player), 100.0);

    stage.ward(friend.player, 2, 1);
    assert_eq!(stage.mana(friend.player), 90.0);
}

#[tokio::test]
async fn a_support_asked_while_the_receiver_was_being_introduced_is_refused() {
    let (mut stage, mut returned, friend) = armed_pair().await;
    let received = stage.come_back(&mut returned, 3).await;

    stage.ward_asked(friend.player, (2, 1), received);
    assert_eq!(stage.mana(friend.player), 100.0);

    stage.ward(friend.player, 2, 1);
    assert_eq!(stage.mana(friend.player), 90.0);
}

#[tokio::test]
async fn a_support_asked_before_the_casters_new_life_is_refused() {
    let (mut stage, caster, _friend) = armed_pair().await;
    let received = Instant::now();
    stage.renew(caster.player);

    stage.ward_asked(caster.player, (1, 2), received);
    assert_eq!(stage.mana(caster.player), 100.0);

    stage.ward(caster.player, 1, 2);
    assert_eq!(stage.mana(caster.player), 90.0);
}

#[tokio::test]
async fn the_end_of_greater_defense_from_a_hidden_caster_is_not_announced_to_the_receiver() {
    let mut stage = Stage::new().await;
    let mut caster = stage.join("Alice", 1, NEAR).await;
    let mut receiver = stage.join("Bobby", 2, NEAR).await;
    let mut observer = stage.join("Carol", 3, NEAR).await;
    stage.arm(caster.player);
    stage.arm(receiver.player);
    assert!(stage.sim.world.set_hidden(caster.player, true, &mut Vec::new()));
    stage.ward(caster.player, 1, 2);
    caster.expects(&[0xc3, 8, 0x19, 27, 0, 1, 0x80, 2]).await;

    stage.sim.turn(Duration::from_secs(62));
    assert_eq!(
        stage.sim.clients[&receiver.player]
            .combat
            .as_ref()
            .unwrap()
            .attributes()
            .defense,
        1
    );
    let marker = Packet::short(0x00, &[0x33, 0xff]).expect("marker");
    stage.sim.clients[&receiver.player]
        .connection()
        .unwrap()
        .outbox
        .push(marker.clone())
        .unwrap();
    receiver.expects(marker.as_bytes()).await;
    stage.sim.clients[&observer.player]
        .connection()
        .unwrap()
        .outbox
        .push(marker.clone())
        .unwrap();
    observer.expects(marker.as_bytes()).await;
    caster.expects(&[0xc1, 6, 0x1b, 27, 0, 2]).await;
    assert!(!observer.has_seen(&[0xc1, 6, 0x1b, 27, 0, 2]));
    assert!(!receiver.has_seen(&[0xc1, 6, 0x1b, 27, 0, 2]));
}

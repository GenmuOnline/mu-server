use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use game::items::{DurabilityRules, Requirements};
use game::{
    Arrival, Cell, ClassCombat, ClassKey, CombatAttributes, CombatRules, DeathRules, Direction, ItemDrop, LevelTier,
    LevelTiers, MapNumber, MapRules, PlayerId, RankPenalty, RespawnArea, Terrain, World,
};
use protocol::{Packet, Plain, TextEncoding};
use runtime::{Flow, Limits, Outbox, Service, Session, Stats, Transport};
use tokio::io::AsyncReadExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::super::{Features, JoiningOutput, PlayerCombat, Simulation, VisibleIndex, WorldLimits, simulation};
use super::DamageOutcome;
use crate::death::{DeathCause, DeathHandle};
use crate::dice::SystemDice;

mod aid;
mod equipment;
mod experience;
mod recovery;
mod self_defense;
mod strikes;
mod summons;
mod teleport;

const AT: Cell = Cell { x: 141, y: 74 };
/// Half way through level 50.
const MIDWAY: u64 = 1_433_790;
const AREA: [Cell; 2] = [Cell { x: 10, y: 10 }, Cell { x: 14, y: 14 }];

#[tokio::test]
async fn a_lethal_hit_kills_once_and_announces_it() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    let player = hero.player;
    arena.sim.dice.script([]);
    assert_eq!(arena.hit(player, 500), DamageOutcome::Killed);
    assert_eq!(arena.hit(player, 500), DamageOutcome::Ignored);
    hero.expects(&[0xc1, 5, 0x17, 0, 1]).await;
    hero.expects(&[0xc1, 7, 0x26, 0xff, 0, 0, 0]).await;
    let facts = hero.handle.inbox.pop().expect("one death");
    assert_eq!((facts.cause, facts.cell, facts.serial), (DeathCause::Monster, AT, 1));
    assert!(hero.handle.inbox.pop().is_none());
    assert!(hero.handle.inbox.is_dead());
}

#[tokio::test]
async fn a_hit_that_leaves_life_is_announced_by_the_attacker() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    assert_eq!(arena.hit(hero.player, 10), DamageOutcome::Hurt { life: 100 });
    assert!(hero.handle.inbox.pop().is_none());
}

#[tokio::test]
async fn a_fallen_character_cannot_act() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    assert!(arena.sim.hold_ground_player(hero.player, 1).is_none());
    assert!(!arena.sim.available_for_trade(hero.player, 1));
}

#[tokio::test]
async fn the_fallen_come_back_full_inside_the_respawn_area() {
    let mut arena = Arena::new().await;
    let mut hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    arena.sim.turn(Duration::from_secs(3));
    assert!(
        arena.sim.is_dead(hero.player),
        "three seconds are not strictly more than three"
    );
    arena.sim.turn(Duration::from_secs(4));
    assert!(!arena.sim.is_dead(hero.player));
    let cell = arena.sim.position(hero.player).expect("player").cell;
    assert!((AREA[0].x..AREA[1].x).contains(&cell.x) && (AREA[0].y..AREA[1].y).contains(&cell.y));
    hero.expects(&[0xf3, 4, cell.x, cell.y, 0]).await;
    assert!(!hero.handle.inbox.is_dead());
    assert_eq!(arena.hit(hero.player, 10), DamageOutcome::Hurt { life: 100 });
}

#[tokio::test]
async fn the_return_waits_for_the_carried_balance() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    hero.busy.store(true, Ordering::Release);
    arena.hit(hero.player, 500);
    arena.sim.turn(Duration::from_secs(10));
    assert!(arena.sim.is_dead(hero.player));
    hero.busy.store(false, Ordering::Release);
    arena.sim.turn(Duration::from_secs(11));
    assert!(!arena.sim.is_dead(hero.player));
}

#[tokio::test]
async fn two_deaths_choose_their_destinations_without_using_combat_rolls() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.sim.dice.script([]);

    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);
    arena.sim.turn(Duration::from_secs(4));
    assert!(!arena.sim.is_dead(hero.player));
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Killed);

    assert_eq!(hero.handle.inbox.pop().expect("first death").serial, 1);
    assert_eq!(hero.handle.inbox.pop().expect("second death").serial, 2);
}

#[tokio::test]
async fn a_death_keeps_the_level_held_when_it_happened() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.sim.reach_level(hero.player, 99, 0);
    arena.hit(hero.player, 500);
    arena.sim.reach_level(hero.player, 100, 0);
    assert_eq!(hero.handle.inbox.pop().map(|facts| facts.level), Some(99));
}

#[tokio::test]
async fn leaving_while_fallen_saves_the_respawn_cell() {
    let mut arena = Arena::new().await;
    let hero = arena.hero("Alice", 1).await;
    arena.hit(hero.player, 500);
    let position = arena.sim.stop_for_exit(hero.player).expect("position");
    assert!(position.cell.x < AREA[1].x && position.cell.y < AREA[1].y);
    assert_eq!(arena.hit(hero.player, 500), DamageOutcome::Ignored);
}

#[tokio::test]
async fn a_new_observer_sees_a_fallen_character_as_dead() {
    let mut arena = Arena::new().await;
    let alice = arena.hero("Alice", 1).await;
    arena.hit(alice.player, 500);
    let mut bob = arena.hero("Bobby", 2).await;
    bob.expects(&[0xc1, 5, 0x17, 0, 1]).await;
    assert!(!arena.sim.is_dead(bob.player));
}

#[tokio::test]
async fn dying_ends_a_pending_trade() {
    let mut arena = Arena::new().await;
    let alice = arena.hero("Alice", 1).await;
    let bob = arena.hero("Bobby", 2).await;
    assert!(arena.sim.invite_trade(alice.player, 1, bob.player, 2));
    arena.sim.dice.script([]);
    assert_eq!(arena.hit(bob.player, 500), DamageOutcome::Killed);
    assert!(arena.sim.trades.participants(alice.player).is_none());
}

/// A knight at level one has 110 life.
fn knight() -> CombatAttributes {
    let divisor = |value| NonZeroU16::new(value).expect("divisor");
    let class = ClassCombat {
        rules: CombatRules {
            damage_uses_agility: false,
            damage_divisors: [divisor(7), divisor(4)],
            defense_agility_divisor: divisor(3),
            dodge_agility_divisor: divisor(3),
            attack_speed_agility_divisor: divisor(15),
            magic_speed_agility_divisor: divisor(20),
            interval_uses_magic_speed: false,
            dual_wield_percent: Some(55),
            set_first_slot: 2,
            set_numbers: Vec::new(),
        },
        initial_vitality: 25,
        initial_energy: 10,
        health: 110.0,
        mana: 20.0,
        health_per_level: 2.0,
        mana_per_level: 0.5,
        health_per_vitality: 3.0,
        mana_per_energy: 1.0,
        bp_weights: [15, 20, 30, 100, 0],
    };
    let stats = Requirements {
        level: 1,
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
    };
    let durability = DurabilityRules {
        normal_bonus: [0; 16],
        excellent_bonus: 0,
    };
    CombatAttributes::of(&class, stats, &[None; 12], &durability).expect("no items")
}

fn rules() -> Arc<DeathRules> {
    let share = LevelTier {
        from_level: 6,
        percent: 2,
    };
    let rank = RankPenalty {
        experience: LevelTiers::new(vec![share]).expect("tiers"),
        zen: LevelTiers::default(),
        main_vault_zen: LevelTiers::default(),
        item_drop: None::<ItemDrop>,
    };
    Arc::new(DeathRules {
        respawn_after: Duration::from_secs(3),
        respawn_pulse_milliseconds: NonZeroU32::new(1000).expect("pulse"),
        hero_system: false,
        pvp_item_drop: None,
        respawn_attempts: 50,
        respawn_areas: BTreeMap::from([(MapNumber(0), RespawnArea::new(AREA[0], AREA[1]).expect("area"))]),
        ranks: std::array::from_fn(|_| rank.clone()),
    })
}

struct IdleSession;

impl Session for IdleSession {
    fn greeting(&mut self) -> Vec<Packet> {
        Vec::new()
    }

    async fn handle(&mut self, _packet: Packet) -> Flow {
        Flow::Ignore
    }
}

struct Hero {
    player: PlayerId,
    socket: TcpStream,
    handle: DeathHandle,
    busy: Arc<AtomicBool>,
    seen: Vec<u8>,
}

impl Hero {
    /// The four bytes found `skip` bytes after the end of an already received `marker`.
    async fn field_after(&mut self, marker: &[u8], skip: usize) -> [u8; 4] {
        loop {
            let start = self.seen.windows(marker.len()).position(|window| window == marker);
            let field = start.and_then(|start| self.seen.get(start + marker.len() + skip..)?.first_chunk());
            if let Some(field) = field {
                return *field;
            }
            let mut chunk = [0; 512];
            let read = timeout(Duration::from_secs(3), self.socket.read(&mut chunk))
                .await
                .expect("the rest of the packet")
                .expect("read");
            assert_ne!(read, 0, "connection closed");
            self.seen.extend_from_slice(&chunk[..read]);
        }
    }

    async fn expects(&mut self, bytes: &[u8]) {
        self.expects_after(&mut 0, bytes).await;
    }

    async fn expects_after(&mut self, cursor: &mut usize, bytes: &[u8]) {
        loop {
            if let Some(start) = self.seen[*cursor..]
                .windows(bytes.len())
                .position(|window| window == bytes)
            {
                *cursor += start + bytes.len();
                return;
            }
            let mut chunk = [0; 512];
            let read = timeout(Duration::from_secs(3), self.socket.read(&mut chunk))
                .await
                .unwrap_or_else(|_| panic!("no {bytes:x?} after byte {cursor} in {:x?}", self.seen))
                .expect("read");
            assert_ne!(read, 0, "connection closed");
            self.seen.extend_from_slice(&chunk[..read]);
        }
    }
}

struct Arena {
    sim: Simulation,
    address: SocketAddr,
    outboxes: UnboundedReceiver<Outbox>,
    _shutdown: tokio_util::sync::DropGuard,
}

impl Arena {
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
        let (_, sim, _) = simulation(world, limits, dice, Features::default());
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

    async fn hero(&mut self, name: &str, index: u16) -> Hero {
        self.hero_with(name, index, MIDWAY).await
    }

    async fn hero_with(&mut self, name: &str, index: u16, experience: u64) -> Hero {
        self.hero_at(name, index, experience, AT).await
    }

    async fn hero_at(&mut self, name: &str, index: u16, experience: u64, cell: Cell) -> Hero {
        let socket = TcpStream::connect(self.address).await.expect("connect");
        let outbox = self.outboxes.recv().await.expect("outbox");
        let busy = Arc::new(AtomicBool::new(false));
        let locked = Arc::clone(&busy);
        let zen = Arc::new(move || (!locked.load(Ordering::Acquire)).then_some(1000));
        let handle = DeathHandle::new(rules(), zen, 50);
        let mut output = JoiningOutput::new(VisibleIndex::Unmanaged(index), outbox, [0xff; 17]);
        output.combat = Some(PlayerCombat::entering(knight(), 110.0, 20.0).with_experience(experience));
        output.death = Some(handle.clone());
        let arrival = Arrival {
            name: name.to_owned(),
            class: ClassKey("dark_knight".into()),
            map: MapNumber(0),
            cell,
            facing: Direction::NorthEast,
        };
        let (entered, mut player) = oneshot::channel();
        self.sim.enter(arrival, output, entered, |_, _| true);
        let player = player.try_recv().expect("reply").expect("entered");
        Hero {
            player,
            socket,
            handle,
            busy,
            seen: Vec::new(),
        }
    }

    fn hit(&mut self, player: PlayerId, amount: u32) -> DamageOutcome {
        self.sim.damage_player(player, amount, DeathCause::Monster)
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

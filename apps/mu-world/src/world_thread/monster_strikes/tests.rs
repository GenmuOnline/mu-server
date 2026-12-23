use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::{
    Arrival, Cell, ClassKey, CombatAttributes, CountedHands, Dice, Direction, Fact, Hit, MapNumber, MapRules,
    MonsterId, MonsterRules, PlayerId, Spawn, SpawnFacing, Terrain, World,
};

use super::strike;
use crate::combat::PlayerCombat;
use crate::test_monsters::bull_fighter;

const MAP: MapNumber = MapNumber(0);

/// Rolls in order, each with the number of sides the game is expected to ask for.
struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            panic!("unexpected roll with {sides} sides");
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

/// Every unscripted roll is zero.
struct Zeroes;

impl Dice for Zeroes {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

/// A level 1 Dark Knight without equipment (evidence F14 and F22).
fn knight() -> CombatAttributes {
    CombatAttributes {
        level: 1,
        right_hand: [4, 7],
        left_hand: [4, 7],
        counted_hands: CountedHands::Left,
        magic_damage: [1, 2],
        attack_rating: 42,
        defense: 3,
        dodge: 6,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        resistances: [0; 4],
        reach: game::WeaponReach::Hand,
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 20.0,
        max_ag: 25,
    }
}

fn rules() -> MonsterRules {
    let millis = Duration::from_millis;
    MonsterRules {
        decision: millis(500),
        path_step: millis(300),
        path_nodes: 14,
        path_retreats: 9,
        rest: millis(500),
        stuck_rest: millis(1000),
        destination_attempts: NonZeroU8::MIN,
        diagonal_percent: NonZeroU16::MIN.saturating_add(129),
        chase: millis(400),
        blocked: millis(400),
        flee: millis(800),
        reaction: millis(100),
    }
}

/// A Bull Fighter next to one player, with the combat values the thread would hold for them.
struct Duel {
    world: World,
    player: PlayerId,
    monster: MonsterId,
    combat: PlayerCombat,
}

impl Duel {
    fn new(life: f32) -> Self {
        let map = MapRules {
            terrain: Terrain::new(Box::new([0; 65_536])),
            view_cells: 15,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let den = Cell { x: 101, y: 100 };
        let spawn = Spawn {
            id: None,
            monster: "bull_fighter".into(),
            map: MAP,
            start: den,
            end: den,
            distance: 0,
            facing: SpawnFacing::from(0),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        };
        let mut world = World::new(BTreeMap::from([(MAP, map)]));
        assert_eq!(
            world.set_monsters(&[bull_fighter()], &[spawn], &mut Zeroes),
            Ok(Vec::new())
        );
        world.set_monster_rules(rules());
        let arrival = Arrival {
            name: "Alice".into(),
            class: ClassKey("dark_knight".into()),
            map: MAP,
            cell: Cell { x: 100, y: 100 },
            facing: Direction::North,
        };
        let player = world.enter(arrival, &mut Vec::new()).expect("the player enters");
        let monster = world.monster_sightings(player)[0].monster;
        let combat = PlayerCombat::entering(knight(), life, 20.0);
        Self {
            world,
            player,
            monster,
            combat,
        }
    }

    fn blow(&mut self, rolls: &[(u32, u32)]) -> (Option<Vec<u8>>, Vec<Fact>) {
        let mut facts = Vec::new();
        let packet = strike(
            &mut self.world,
            self.monster,
            (self.player, &mut self.combat),
            &mut Scripted::new(rolls.iter().copied()),
            &mut facts,
        );
        let bytes = packet.map(|packet| packet.expect("the life fits").as_bytes().to_vec());
        (bytes, facts)
    }

    /// Whether any monster orders a blow during the next `seconds`.
    fn is_hunted(&mut self, from: u64, seconds: u64) -> bool {
        let mut facts = Vec::new();
        for beat in 1..=seconds * 2 {
            let now = Duration::from_millis(from * 1000 + beat * 500);
            self.world.advance(now, &mut Zeroes, &mut facts);
        }
        facts.iter().any(|fact| matches!(fact, Fact::MonsterStrike { .. }))
    }
}

/// A full hit at the bottom of the damage range: 19 less 3 of defense.
const HIT: [(u32, u32); 2] = [(30, 3), (8, 0)];

fn damaged(amount: u32) -> Hit {
    Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    }
}

#[test]
fn a_blow_takes_life_and_announces_what_is_left() {
    let mut duel = Duel::new(110.0);

    let (packet, facts) = duel.blow(&HIT);

    let told = Fact::PlayerDamaged {
        to: duel.player,
        hit: damaged(16),
    };
    assert_eq!(facts, [told]);
    assert_eq!(duel.combat.life(), 94.0);
    assert_eq!(packet, Some(vec![0xc1, 7, 0x26, 0xff, 0, 94, 0]));
}

#[test]
fn a_miss_is_told_and_leaves_the_life_alone() {
    let mut duel = Duel::new(110.0);

    let (packet, facts) = duel.blow(&[(30, 2)]);

    let told = Fact::PlayerDamaged {
        to: duel.player,
        hit: Hit::Missed,
    };
    assert_eq!(facts, [told]);
    assert_eq!(duel.combat.life(), 110.0);
    assert_eq!(packet, None);
}

#[test]
fn a_killing_blow_leaves_no_life_and_releases_the_monster() {
    let mut duel = Duel::new(10.0);

    let (packet, _) = duel.blow(&HIT);

    assert_eq!(duel.combat.life(), 0.0);
    assert_eq!(packet, Some(vec![0xc1, 7, 0x26, 0xff, 0, 0, 0]));
    assert!(!duel.is_hunted(0, 8), "nobody hunts the dead");
    assert_eq!(duel.blow(&[]), (None, Vec::new()));
}

#[test]
fn a_survivor_keeps_being_hunted() {
    let mut duel = Duel::new(110.0);

    duel.blow(&HIT);

    assert!(duel.is_hunted(0, 8));
}

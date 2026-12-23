//! One monster death with known contributors, built through the world.

use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

use game::experience::Recipient;
use game::{
    Arrival, Attribute, Cell, ClassKey, Dice, Direction, ExperienceProposal, ExperienceShare, Fact, Kill, KillRates,
    MapNumber, MapRules, MonsterKind, PlayerId, ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const HOME: Cell = Cell { x: 100, y: 100 };

struct NoDice;

impl Dice for NoDice {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides");
    }
}

/// A world with two monsters of `life` points and one player of each class, all beside it.
pub fn arena(life: u32, classes: &[&str]) -> (World, Vec<PlayerId>) {
    let rules = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(BTreeMap::from([(MAP, rules)]));
    let at = |cell: Cell| Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start: cell,
        end: cell,
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    let spawns = [at(HOME), at(Cell { x: 101, y: 100 })];
    let omitted = world.set_monsters(&[monster(life)], &spawns, &mut NoDice);
    assert!(omitted.is_ok_and(|omitted| omitted.is_empty()));
    let players = classes.iter().map(|class| enter(&mut world, class)).collect();
    (world, players)
}

fn enter(world: &mut World, class: &str) -> PlayerId {
    let arrival = Arrival {
        name: "Hero".into(),
        class: ClassKey(class.into()),
        map: MAP,
        cell: Cell { x: 102, y: 100 },
        facing: Direction::South,
    };
    world.enter(arrival, &mut Vec::new()).expect("a free cell")
}

fn monster(life: u32) -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::new(life).expect("positive life"),
        min_damage: 1,
        max_damage: 2,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 1,
        move_range: 3,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

/// Each blow is one attacker and its damage; the last one must end the monster.
pub fn kill(world: &mut World, rate: f64, mode: ShareMode, blows: &[(PlayerId, u32)]) -> Kill {
    world.set_kill_rates(KillRates::new(rate, 1.0, 1.0).expect("a valid rate"));
    let index = world.monster_sightings(blows[0].0)[0].index;
    let mut facts = Vec::new();
    for &(attacker, damage) in blows {
        let target = world.monster_at(attacker, index).expect("a living monster");
        let strike = Strike {
            attacker,
            level: 1,
            mode,
            damage,
        };
        world
            .strike_monster(target, strike, Duration::from_secs(1), &mut facts)
            .expect("an accepted blow");
    }
    facts
        .into_iter()
        .find_map(|fact| match fact {
            Fact::MonsterKilled(kill) => Some(kill),
            _ => None,
        })
        .expect("a death")
}

pub fn proposal(kill: &Kill, shares: &[(PlayerId, u64)]) -> ExperienceProposal {
    ExperienceProposal {
        kill: kill.id,
        shares: shares
            .iter()
            .map(|&(recipient, base_experience)| ExperienceShare {
                recipient,
                base_experience,
            })
            .collect(),
        party_total: None,
    }
}

pub fn at_level(players: &[PlayerId], level: u16) -> Vec<Recipient> {
    players
        .iter()
        .map(|&player| Recipient {
            player,
            level,
            vip_bonus_percent: 0,
        })
        .collect()
}

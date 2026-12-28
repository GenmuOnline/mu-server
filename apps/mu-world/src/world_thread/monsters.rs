//! Wire projection of the monsters a player sees, their deaths included.

use game::{Fact, MonsterSighting};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{Moved, NpcsAppear, NpcsAppearNpc, ObjectDied};

const APPEAR_COUNT_LIMIT: usize = 255;
/// Set on the key of a monster that has just returned to life, as 1.02i does (`user.cpp:10999-11000`).
const NEWBORN_KEY: u16 = 0x8000;

pub(super) fn packets(fact: &Fact) -> Option<Vec<Result<Packet, WriteError>>> {
    match fact {
        Fact::MonstersAppeared { monsters, .. } => Some(appearances(monsters)),
        Fact::MonsterDied { key, .. } => Some(vec![ObjectDied { key: *key }.write()]),
        Fact::MonstersDisappeared { keys, .. } => Some(crate::profile::disappearances(keys.iter().copied())),
        Fact::MonsterWalking {
            key, target, facing, ..
        } => Some(vec![
            Moved {
                key: *key,
                x: target.x,
                y: target.y,
                facing: crate::profile::direction_byte(*facing),
            }
            .write(),
        ]),
        _ => None,
    }
}

pub(super) fn appearances(monsters: &[MonsterSighting]) -> Vec<Result<Packet, WriteError>> {
    monsters
        .chunks(APPEAR_COUNT_LIMIT)
        .map(|chunk| {
            NpcsAppear {
                npcs: chunk.iter().map(record).collect(),
            }
            .write()
        })
        .collect()
}

/// The object number as an appearance writes it.
pub(super) fn wire_key(monster: &MonsterSighting) -> u16 {
    if monster.newborn {
        monster.index | NEWBORN_KEY
    } else {
        monster.index
    }
}

fn record(monster: &MonsterSighting) -> NpcsAppearNpc {
    NpcsAppearNpc {
        key: wire_key(monster),
        class: monster.number,
        effects: 0,
        x: monster.cell.x,
        y: monster.cell.y,
        target_x: monster.target.x,
        target_y: monster.target.y,
        // The high bits of a raw direction byte fall off, as in 1.02i.
        facing: monster.facing << 4,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::num::{NonZeroU16, NonZeroU32};
    use std::time::Duration;

    use game::{
        Arrival, Attribute, Cell, ClassKey, Dice, Direction, Location, MapNumber, MapRules, MonsterId, MonsterKind,
        PlayerId, ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
    };

    use super::*;

    fn monster(index: u16) -> MonsterSighting {
        MonsterSighting {
            monster: MonsterId::default(),
            index,
            number: 2,
            cell: Cell { x: 142, y: 71 },
            target: Cell { x: 143, y: 72 },
            facing: 0xfe,
            newborn: false,
        }
    }

    fn appeared(count: u16) -> Vec<Packet> {
        let fact = Fact::MonstersAppeared {
            to: PlayerId::default(),
            monsters: (0..count).map(monster).collect(),
        };
        written(&fact)
    }

    fn disappeared(count: u16) -> Vec<Packet> {
        let fact = Fact::MonstersDisappeared {
            to: PlayerId::default(),
            keys: (0..count).collect(),
        };
        written(&fact)
    }

    fn written(fact: &Fact) -> Vec<Packet> {
        packets(fact)
            .expect("a monster fact should be sent")
            .into_iter()
            .map(|packet| packet.expect("the packet should fit the wire"))
            .collect()
    }

    #[test]
    fn a_monster_appears_with_its_type_cells_and_shifted_raw_facing() {
        let packets = appeared(1);
        assert_eq!(
            packets[0].as_bytes(),
            [
                0xc2, 0x00, 0x15, 0x13, 1, 0, 0, 0, 2, 0, 0, 0, 0, 142, 71, 143, 72, 0xe0, 0, 0, 0
            ]
        );
    }

    #[test]
    fn a_newborn_monster_sets_the_high_bit_of_its_key() {
        let fact = Fact::MonstersAppeared {
            to: PlayerId::default(),
            monsters: vec![
                MonsterSighting {
                    newborn: true,
                    ..monster(0x02c3)
                },
                monster(0x02c4),
            ],
        };
        let packet = &written(&fact)[0];
        assert_eq!(packet.as_bytes()[5..7], [0x82, 0xc3]);
        assert_eq!(packet.as_bytes()[21..23], [0x02, 0xc4]);
    }

    #[test]
    fn only_those_watching_the_return_receive_the_mark() {
        let mut world = one_monster_world();
        let witness = arrive(&mut world, Cell { x: 102, y: 100 });
        let latecomer = arrive(&mut world, Cell { x: 200, y: 200 });
        kill_the_monster(&mut world, witness);
        let mut facts = Vec::new();

        world.advance(Duration::from_secs(12), &mut NoDice, &mut facts);

        assert_eq!(appearance_keys(&facts, witness), [[0x80, 0x01]]);
        facts.clear();
        relocate(&mut world, latecomer, Cell { x: 98, y: 100 }, &mut facts);
        assert_eq!(appearance_keys(&facts, latecomer), [[0x00, 0x01]]);
        // What a reconnection is sent comes from the view, which never keeps the mark.
        let snapshot = Fact::MonstersAppeared {
            to: witness,
            monsters: world.monster_sightings(witness),
        };
        assert_eq!(written(&snapshot)[0].as_bytes()[5..7], [0x00, 0x01]);
    }

    /// The key bytes of the first record of each appearance addressed to the player.
    fn appearance_keys(facts: &[Fact], player: PlayerId) -> Vec<[u8; 2]> {
        facts
            .iter()
            .filter(|fact| matches!(fact, Fact::MonstersAppeared { to, .. } if *to == player))
            .map(|fact| {
                let packet = &written(fact)[0];
                [packet.as_bytes()[5], packet.as_bytes()[6]]
            })
            .collect()
    }

    /// Point births with a fixed facing never roll.
    struct NoDice;

    impl Dice for NoDice {
        fn roll(&mut self, sides: NonZeroU32) -> u32 {
            panic!("unexpected roll with {sides} sides");
        }
    }

    fn one_life_bull_fighter() -> MonsterKind {
        MonsterKind {
            key: "bull_fighter".into(),
            number: 0,
            attribute: Attribute(2),
            level: 6,
            life: NonZeroU32::MIN,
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

    fn one_monster_world() -> World {
        let rules = MapRules {
            terrain: Terrain::new(vec![0; 65_536].into_boxed_slice().try_into().expect("size")),
            view_cells: 15,
            step: Duration::from_millis(10),
            start_tolerance_cells: 3,
            longest_path_steps: 14,
        };
        let mut world = World::new(
            BTreeMap::from([(MapNumber(0), rules)]),
            crate::test_monsters::HIT_RULES,
            crate::test_monsters::engagement_rules(),
        );
        let home = Cell { x: 100, y: 100 };
        let spawn = Spawn {
            id: None,
            monster: "bull_fighter".into(),
            map: MapNumber(0),
            start: home,
            end: home,
            distance: 5,
            facing: SpawnFacing::from(254),
            count: NonZeroU16::MIN,
            life: None,
            respawn: None,
        };
        let omitted = world
            .set_monsters(
                &[one_life_bull_fighter()],
                &[spawn],
                &mut NoDice,
                crate::test_monsters::monster_limits(),
            )
            .expect("spawn");
        assert!(omitted.is_empty());
        world
    }

    fn arrive(world: &mut World, cell: Cell) -> PlayerId {
        let arrival = Arrival {
            name: "Hero".into(),
            class: ClassKey("dark_knight".into()),
            map: MapNumber(0),
            cell,
            facing: Direction::South,
        };
        world.enter(arrival, &mut Vec::new()).expect("arrival")
    }

    fn relocate(world: &mut World, player: PlayerId, cell: Cell, facts: &mut Vec<Fact>) {
        let destination = Location {
            map: MapNumber(0),
            cell,
            facing: Direction::South,
        };
        world.relocate(player, destination, facts).expect("relocation");
    }

    fn kill_the_monster(world: &mut World, player: PlayerId) {
        let target = world.monster_at(player, 1).expect("a living monster");
        let strike = Strike {
            attacker: player,
            level: 1,
            mode: ShareMode::Individual,
            damage: 1,
        };
        world
            .strike_monster(target, strike, Duration::ZERO, &mut Vec::new())
            .expect("accepted hit");
    }

    #[test]
    fn a_full_view_of_monsters_takes_1205_bytes() {
        let packets = appeared(75);
        assert_eq!(packets.len(), 1);
        assert_eq!(packets[0].as_bytes().len(), 1205);
        assert_eq!(packets[0].as_bytes()[4], 75);
    }

    #[test]
    fn monster_appearances_split_at_the_wire_count_limit() {
        let counts: Vec<_> = appeared(256).iter().map(|packet| packet.as_bytes()[4]).collect();
        assert_eq!(counts, [255, 1]);
    }

    #[test]
    fn a_walking_monster_is_sent_as_moved_to_its_destination() {
        let fact = Fact::MonsterWalking {
            to: PlayerId::default(),
            key: 0x0102,
            target: Cell { x: 143, y: 72 },
            facing: Direction::West,
        };
        assert_eq!(written(&fact)[0].as_bytes(), [0xc1, 8, 0xd3, 1, 2, 143, 72, 0x70]);
    }

    #[test]
    fn departing_monsters_are_removed_by_their_keys() {
        assert_eq!(disappeared(2)[0].as_bytes(), [0xc1, 8, 0x14, 2, 0, 0, 0, 1]);
    }

    #[test]
    fn a_death_names_only_the_dead_monster() {
        let fact = Fact::MonsterDied {
            to: PlayerId::default(),
            key: 0x02b4,
        };
        assert_eq!(written(&fact)[0].as_bytes(), [0xc1, 5, 0x17, 0x02, 0xb4]);
    }

    #[test]
    fn monster_departures_split_at_the_short_packet_limit() {
        let counts: Vec<_> = disappeared(126).iter().map(|packet| packet.as_bytes()[3]).collect();
        assert_eq!(counts, [125, 1]);
    }
}

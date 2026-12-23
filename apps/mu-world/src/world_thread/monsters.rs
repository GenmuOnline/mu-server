//! Wire projection of the monsters a player sees.

use game::{Fact, MonsterSighting};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{Moved, NpcsAppear, NpcsAppearNpc};

const APPEAR_COUNT_LIMIT: usize = 255;

pub(super) fn packets(fact: &Fact) -> Option<Vec<Result<Packet, WriteError>>> {
    match fact {
        Fact::MonstersAppeared { monsters, .. } => Some(appearances(monsters)),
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

fn appearances(monsters: &[MonsterSighting]) -> Vec<Result<Packet, WriteError>> {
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

fn record(monster: &MonsterSighting) -> NpcsAppearNpc {
    NpcsAppearNpc {
        key: monster.index,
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
    use game::{Cell, Direction, MonsterId, PlayerId};

    use super::*;

    fn monster(index: u16) -> MonsterSighting {
        MonsterSighting {
            monster: MonsterId::default(),
            index,
            number: 2,
            cell: Cell { x: 142, y: 71 },
            target: Cell { x: 143, y: 72 },
            facing: 0xfe,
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
    fn monster_departures_split_at_the_short_packet_limit() {
        let counts: Vec<_> = disappeared(126).iter().map(|packet| packet.as_bytes()[3]).collect();
        assert_eq!(counts, [125, 1]);
    }
}

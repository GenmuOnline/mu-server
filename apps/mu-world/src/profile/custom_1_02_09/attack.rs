//! What the client is told about a basic attack.

use game::{Cell, Direction, Fact, Hit, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{ActionShown, AttackResult};

use super::{direction_byte, moved};

const NORMAL: u8 = 0;
const DEFENSE_IGNORED: u8 = 1;
const EXCELLENT: u8 = 2;
const CRITICAL: u8 = 3;
const MISSED: u8 = 4;
/// The action 1.02i sends for any monster attack, once its hook has rewritten it.
const MONSTER_SWING: u8 = 0x78;
/// The client draws these with its jumping model, which leaps on any move, even onto its own cell.
const JUMPING_MONSTERS: [u16; 3] = [71, 74, 301];

/// The swing for observers or the result of a blow; any other fact gives nothing.
pub(super) fn packets(
    fact: &Fact,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
) -> Vec<Result<Packet, WriteError>> {
    match *fact {
        Fact::Attacked {
            who, facing, action, ..
        } => appearance(who)
            .map(|(key, _)| {
                ActionShown {
                    key,
                    facing: direction_byte(facing),
                    action,
                }
                .write()
            })
            .into_iter()
            .collect(),
        Fact::AttackResult { target, hit, .. } => vec![result(target, hit).write()],
        Fact::MonsterAttacked {
            key,
            number,
            facing,
            align_at,
            ..
        } => {
            let align_at = align_at.filter(|_| !JUMPING_MONSTERS.contains(&number));
            monster_swing(key, facing, align_at)
        }
        // The blow is told to the victim alone, under their own object number.
        Fact::PlayerDamaged { to, hit } => appearance(to)
            .map(|(key, _)| result(key, hit).write())
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// A walk the client has yet to finish ends facing its last move, so a realignment is also sent as one.
fn monster_swing(key: u16, facing: Direction, align_at: Option<Cell>) -> Vec<Result<Packet, WriteError>> {
    let align = align_at.and_then(|at| moved(Some(key), at, facing));
    let swing = ActionShown {
        key,
        facing: direction_byte(facing),
        action: MONSTER_SWING,
    };
    align.into_iter().chain([swing.write()]).collect()
}

fn result(key: u16, hit: Hit) -> AttackResult {
    let Hit::Damaged {
        amount,
        critical,
        excellent,
        ignored_defense,
    } = hit
    else {
        return AttackResult {
            key,
            damage: 0,
            kind: MISSED,
        };
    };
    let kind = match (excellent, critical, ignored_defense) {
        (true, ..) => EXCELLENT,
        (false, true, _) => CRITICAL,
        (false, false, true) => DEFENSE_IGNORED,
        (false, false, false) => NORMAL,
    };
    // The field holds two bytes; a larger hit is shown as the largest number.
    let damage = u16::try_from(amount).unwrap_or(u16::MAX);
    AttackResult { key, damage, kind }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wire(hit: Hit) -> Vec<u8> {
        let packet = result(0x12c0, hit).write().expect("the result fits");
        packet.as_bytes().to_vec()
    }

    fn damaged(amount: u32, critical: bool, excellent: bool, ignored_defense: bool) -> Hit {
        Hit::Damaged {
            amount,
            critical,
            excellent,
            ignored_defense,
        }
    }

    #[test]
    fn a_miss_travels_as_no_damage_with_its_mark() {
        assert_eq!(wire(Hit::Missed), [0xc1, 0x08, 0xd7, 0x12, 0xc0, 0, 0, 4]);
    }

    #[test]
    fn an_ordinary_hit_carries_its_damage() {
        assert_eq!(
            wire(damaged(1, false, false, false)),
            [0xc1, 0x08, 0xd7, 0x12, 0xc0, 0, 1, 0]
        );
    }

    #[test]
    fn each_kind_of_hit_has_its_own_mark() {
        for (hit, mark) in [
            (damaged(60, false, false, true), 1),
            (damaged(60, false, true, true), 2),
            (damaged(60, true, false, true), 3),
        ] {
            assert_eq!(wire(hit)[7], mark, "{hit:?}");
        }
    }

    #[test]
    fn the_damage_keeps_sixteen_bits_and_never_spills_into_the_kind() {
        for (amount, field) in [(4095, [0x0f, 0xff]), (4096, [0x10, 0x00]), (65_536, [0xff, 0xff])] {
            let bytes = wire(damaged(amount, false, false, false));
            assert_eq!((&bytes[5..7], bytes[7]), (&field[..], 0), "damage {amount}");
        }
        assert_eq!(wire(damaged(4096, true, false, false))[5..8], [0x10, 0x00, 3]);
    }

    #[test]
    fn a_monster_swing_is_shown_with_the_attack_action() {
        let fact = Fact::MonsterAttacked {
            to: PlayerId::default(),
            key: 7,
            number: 0,
            facing: Direction::East,
            align_at: None,
        };
        assert_eq!(wires(&fact), [vec![0xc1, 7, 0x18, 0, 7, 3, 0x78]]);
    }

    #[test]
    fn a_monster_to_realign_is_moved_onto_its_own_cell_before_it_swings() {
        assert_eq!(
            wires(&aligned_swing(0)),
            [
                vec![0xc1, 8, 0xd3, 0, 7, 104, 100, 0x10],
                vec![0xc1, 7, 0x18, 0, 7, 1, 0x78],
            ]
        );
    }

    /// The client's memory of one monster: a walk left pending restores the direction of the last move.
    #[test]
    fn a_walk_the_client_finishes_late_leaves_the_monster_facing_its_swing() {
        let marched_east = vec![0xc1, 8, 0xd3, 0, 7, 104, 100, 0x30];
        let (mut remembered, mut shown) = (0, 0);
        for wire in std::iter::once(marched_east).chain(wires(&aligned_swing(0))) {
            match wire[2] {
                0xd3 => remembered = wire[7] >> 4,
                _ => shown = wire[5],
            }
        }
        assert_eq!(shown, 1);

        shown = remembered;

        assert_eq!(shown, 1);
    }

    #[test]
    fn a_monster_the_client_would_make_jump_is_only_shown_swinging() {
        for number in [71, 74, 301] {
            assert_eq!(
                wires(&aligned_swing(number)),
                [vec![0xc1, 7, 0x18, 0, 7, 1, 0x78]],
                "monster {number}"
            );
        }
    }

    fn aligned_swing(number: u16) -> Fact {
        Fact::MonsterAttacked {
            to: PlayerId::default(),
            key: 7,
            number,
            facing: Direction::North,
            align_at: Some(Cell { x: 104, y: 100 }),
        }
    }

    #[test]
    fn a_blow_on_a_player_is_addressed_to_their_own_number() {
        let fact = Fact::PlayerDamaged {
            to: PlayerId::default(),
            hit: damaged(16, false, false, false),
        };
        let expected = result(0x12c0, damaged(16, false, false, false))
            .write()
            .expect("the result fits");
        assert_eq!(wires(&fact), [expected.as_bytes().to_vec()]);
    }

    fn wires(fact: &Fact) -> Vec<Vec<u8>> {
        packets(fact, |_| Some((0x12c0, [0; 17])))
            .into_iter()
            .map(|packet| packet.expect("fits").as_bytes().to_vec())
            .collect()
    }
}

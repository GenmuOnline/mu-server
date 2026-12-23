//! What the client is told about a basic attack.

use game::{Fact, Hit, PlayerId};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{ActionShown, AttackResult};

use super::direction_byte;

const NORMAL: u8 = 0;
const DEFENSE_IGNORED: u8 = 1;
const EXCELLENT: u8 = 2;
const CRITICAL: u8 = 3;
const MISSED: u8 = 4;

/// The swing for observers or the result for the attacker; any other fact gives nothing.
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
        _ => Vec::new(),
    }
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
}

//! Wire projection for the configured client profile.

mod attack;
pub mod items;
pub(crate) mod skills;

use game::skills::SkillCatalog;
use game::{Cell, ClassKey, Direction, Fact, PlayerId, Sighting, World};
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::MAX_CHARACTER_NAME_BYTES;
use protocol::profiles::custom_1_02_09::game::{
    ActionShown, ExperienceGained, Moved, ObjectsDisappear, ObjectsDisappearObject, PlayersAppear, PlayersAppearPlayer,
};
use protocol::{Packet, TextEncoding};
use tracing::warn;

const NEW_PLAYER: u16 = 0x8000;
// The low half of the class byte; the client plays the arrival of a jump with it.
const TELEPORTED: u8 = 1;
pub(crate) const STANDING_TURN_ACTION: u8 = 0x7a;
const GUARDING_ACTION: u8 = 0x12;
const NORMAL_PK: u8 = 2;
const APPEAR_COUNT_LIMIT: usize = 255;
const DISAPPEAR_COUNT_LIMIT: usize = (255 - 4) / 2;
pub(crate) const EMPTY_APPEARANCE: [u8; 17] = [
    0xff, 0xf0, 0xff, 0xff, 0xff, 0, 0, 0, 0xf8, 0, 0, 0xf0, 0xff, 0xff, 0xff, 0xf0, 0,
];

/// Message `0x645` from the repack's `data/message_chs.wtf`, with `{fee}` in place of `%d`.
pub(crate) const VAULT_FEE_NOTICE: &str = "Usted necesita {fee} zen para retirar items del bault";

/// Message `0x646` from the repack's `data/message_chs.wtf`.
pub(crate) const VAULT_LOCKED_NOTICE: &str = "WareHouse";

pub(crate) fn class_byte(class: &ClassKey) -> Option<u8> {
    match class.0.as_str() {
        "dark_wizard" => Some(0x00),
        "dark_knight" => Some(0x20),
        "fairy_elf" => Some(0x40),
        "magic_gladiator" => Some(0x60),
        "dark_lord" => Some(0x80),
        _ => None,
    }
}

/// Why an appearance differs from a plain one.
#[derive(Clone, Copy)]
pub(crate) struct Arrivals {
    /// Who just entered the world.
    pub(crate) newcomer: Option<PlayerId>,
    /// Who just jumped.
    pub(crate) teleported: Option<PlayerId>,
}

pub(crate) fn packets(
    fact: Fact,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
    arrivals: Arrivals,
    world: &World,
    (encoding, skills): (TextEncoding, &SkillCatalog),
) -> Vec<Result<Packet, WriteError>> {
    match fact {
        Fact::GroundAppeared { .. }
        | Fact::GroundDisappeared { .. }
        | Fact::NpcsAppeared { .. }
        | Fact::NpcsDisappeared { .. }
        | Fact::MonstersAppeared { .. }
        | Fact::MonsterKilled(_)
        | Fact::MonsterStrike { .. }
        | Fact::PlayerBlow { .. }
        | Fact::MonsterDied { .. }
        | Fact::MonstersDisappeared { .. }
        | Fact::MonsterWalking { .. }
        | Fact::NpcRangeLost { .. }
        | Fact::ExperienceExpired(_)
        | Fact::LeveledUp { .. }
        | Fact::SummonLife { .. }
        | Fact::SummonPlayerStrike { .. }
        | Fact::SummonAggression { .. }
        | Fact::SummonKilled { .. }
        | Fact::SummonStrike { .. } => Vec::new(),
        Fact::ExperienceGained { .. } => experience_packets(&fact),
        Fact::SkillCast { .. } => cast_packets(&fact, skills, appearance, world),
        Fact::AreaSkillCast { .. } => skills::area_skill_shown(&fact, skills, appearance),
        Fact::Attacked { .. }
        | Fact::AttackResult { .. }
        | Fact::MonsterAttacked { .. }
        | Fact::PlayerDamaged { .. } => attack::packets(&fact, appearance),
        Fact::Appeared { who, .. } => {
            let marks = |player| {
                let buffs = world
                    .buffs(player)
                    .map_or(0, |buffs| skills::effect_marks(skills, buffs));
                let staff = if world.is_game_master(player) { 0x0100_0000 } else { 0 };
                (
                    buffs | staff,
                    world.reputation(player).map_or(NORMAL_PK, game::Reputation::grade),
                )
            };
            appearances(who, appearance, arrivals, encoding, marks)
        }
        Fact::Disappeared { who, .. } => disappearances(
            who.into_iter()
                .filter_map(|player| appearance(player).map(|(index, _)| index)),
        ),
        Fact::Walking {
            who, target, facing, ..
        } => moved(appearance(who).map(|(index, _)| index), target, facing)
            .into_iter()
            .collect(),
        Fact::Turned { who, facing, .. } => {
            acted(appearance(who).map(|(index, _)| index), facing, STANDING_TURN_ACTION)
        }
        Fact::WalkRefused { player, at } => world
            .facing(player)
            .and_then(|facing| moved(appearance(player).map(|(index, _)| index), at, facing))
            .into_iter()
            .collect(),
    }
}

fn appearances(
    who: Vec<Sighting>,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
    arrivals: Arrivals,
    encoding: TextEncoding,
    marks: impl Fn(PlayerId) -> (u32, u8),
) -> Vec<Result<Packet, WriteError>> {
    let players = who
        .into_iter()
        .filter_map(|sighting| {
            let (effects, rank) = marks(sighting.player);
            appeared_player(sighting, &appearance, arrivals, (effects, rank, encoding))
        })
        .collect::<Vec<_>>();
    players
        .chunks(APPEAR_COUNT_LIMIT)
        .map(|group| {
            PlayersAppear {
                players: group.to_vec(),
            }
            .write(encoding)
        })
        .collect()
}

fn cast_packets(
    fact: &Fact,
    catalog: &SkillCatalog,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
    world: &World,
) -> Vec<Result<Packet, WriteError>> {
    match fact {
        Fact::SkillCast { to, who, skill, .. } if skills::raises_shield(catalog, skill) => {
            // The caster's client already plays it on its own.
            let seen = world.facing(*who).filter(|_| to != who);
            seen.map_or_else(Vec::new, |facing| {
                acted(appearance(*who).map(|(index, _)| index), facing, GUARDING_ACTION)
            })
        }
        _ => skills::skill_shown(fact, catalog, appearance),
    }
}

fn acted(key: Option<u16>, facing: Direction, action: u8) -> Vec<Result<Packet, WriteError>> {
    key.map(|key| {
        ActionShown {
            key,
            facing: direction_byte(facing),
            action,
        }
        .write()
    })
    .into_iter()
    .collect()
}

fn experience_packets(fact: &Fact) -> Vec<Result<Packet, WriteError>> {
    let &Fact::ExperienceGained {
        monster,
        experience,
        finishing_damage,
        ..
    } = fact
    else {
        return Vec::new();
    };
    vec![experience_notice(monster, experience, u64::from(finishing_damage))]
}

fn experience_notice(monster: u16, experience: u64, damage: u64) -> Result<Packet, WriteError> {
    ExperienceGained {
        key: monster,
        experience: low_word(experience),
        damage: low_word(damage),
    }
    .write()
}

// The packet has two bytes for each amount and the original sends the low ones.
fn low_word(value: u64) -> u16 {
    u16::try_from(value & 0xffff).unwrap_or(u16::MAX)
}

pub(crate) fn disappearances(keys: impl Iterator<Item = u16>) -> Vec<Result<Packet, WriteError>> {
    let entries: Vec<_> = keys.map(|key| ObjectsDisappearObject { key }).collect();
    entries
        .chunks(DISAPPEAR_COUNT_LIMIT)
        .map(|chunk| {
            ObjectsDisappear {
                objects: chunk.to_vec(),
            }
            .write()
        })
        .collect()
}

fn moved(key: Option<u16>, target: Cell, facing: Direction) -> Option<Result<Packet, WriteError>> {
    Some(
        Moved {
            key: key?,
            x: target.x,
            y: target.y,
            facing: direction_byte(facing),
        }
        .write(),
    )
}

fn appeared_player(
    sighting: Sighting,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
    arrivals: Arrivals,
    (effects, rank, encoding): (u32, u8, TextEncoding),
) -> Option<PlayersAppearPlayer> {
    let (mut key, equipment) = appearance(sighting.player)?;
    if Some(sighting.player) == arrivals.newcomer {
        key |= NEW_PLAYER;
    }
    let Some(class) = class_byte(&sighting.class) else {
        warn!(class = %sighting.class.0, "cannot show unsupported player class");
        return None;
    };
    Some(PlayersAppearPlayer {
        key,
        x: sighting.cell.x,
        y: sighting.cell.y,
        class_and_state: if Some(sighting.player) == arrivals.teleported {
            class | TELEPORTED
        } else {
            class
        },
        equipment: equipment.to_vec(),
        effects,
        name: visible_name(sighting.player, sighting.name, encoding)?,
        target_x: sighting.target.x,
        target_y: sighting.target.y,
        facing_and_pk: (direction_byte(sighting.facing) << 4) | rank,
    })
}

fn visible_name(player: PlayerId, name: String, encoding: TextEncoding) -> Option<String> {
    if name_fits(&name, encoding) {
        return Some(name);
    }
    warn!(?player, %encoding, "cannot show player whose name cannot be sent");
    None
}

pub(crate) fn name_fits(name: &str, encoding: TextEncoding) -> bool {
    encoding
        .encode(name)
        .is_some_and(|bytes| !bytes.is_empty() && bytes.len() <= MAX_CHARACTER_NAME_BYTES && !bytes.contains(&0))
}

pub(crate) fn direction(value: u8) -> Option<Direction> {
    match value {
        0 => Some(Direction::NorthWest),
        1 => Some(Direction::North),
        2 => Some(Direction::NorthEast),
        3 => Some(Direction::East),
        4 => Some(Direction::SouthEast),
        5 => Some(Direction::South),
        6 => Some(Direction::SouthWest),
        7 => Some(Direction::West),
        _ => None,
    }
}

pub(crate) fn direction_byte(facing: Direction) -> u8 {
    match facing {
        Direction::NorthWest => 0,
        Direction::North => 1,
        Direction::NorthEast => 2,
        Direction::East => 3,
        Direction::SouthEast => 4,
        Direction::South => 5,
        Direction::SouthWest => 6,
        Direction::West => 7,
    }
}

#[cfg(test)]
mod tests {
    use protocol::profiles::custom_1_02_09::game::ExperienceGained;

    use super::experience_notice;

    fn shown(experience: u64, damage: u64) -> (u16, u16) {
        let packet = experience_notice(7, experience, damage).expect("a notice");
        let notice = ExperienceGained::read(&packet)
            .expect("readable")
            .expect("an experience notice");
        (notice.experience, notice.damage)
    }

    #[test]
    fn the_notice_keeps_only_the_low_word_of_the_experience() {
        // F57: the original sends the low 16 bits, so 65 536 travels as 0 and 65 537 as 1.
        assert_eq!(shown(65_535, 0).0, 65_535);
        assert_eq!(shown(65_536, 0).0, 0);
        assert_eq!(shown(65_537, 0).0, 1);
        assert_eq!(shown(87_500, 0).0, 21_964);
        assert_eq!(shown(250_000, 0).0, 53_392);
    }

    #[test]
    fn the_notice_keeps_only_the_low_word_of_the_damage() {
        assert_eq!(shown(1, 65_537).1, 1);
    }
}

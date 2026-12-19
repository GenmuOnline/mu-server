//! Wire projection for the configured client profile.

pub mod items;

use game::{Cell, ClassKey, Direction, Fact, PlayerId, Sighting, World};
use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::MAX_CHARACTER_NAME_BYTES;
use protocol::profiles::webzen_1_02i::game::{
    ActionShown, Moved, ObjectsDisappear, ObjectsDisappearObject, PlayersAppear, PlayersAppearPlayer,
};
use protocol::{Packet, TextEncoding};
use tracing::warn;

const NEW_PLAYER: u16 = 0x8000;
pub(crate) const STANDING_TURN_ACTION: u8 = 0x7a;
const NORMAL_PK: u8 = 2;
const APPEAR_COUNT_LIMIT: usize = 255;
const DISAPPEAR_COUNT_LIMIT: usize = (255 - 4) / 2;
pub(crate) const EMPTY_APPEARANCE: [u8; 17] = [
    0xff, 0xf0, 0xff, 0xff, 0xff, 0, 0, 0, 0xf8, 0, 0, 0xf0, 0xff, 0xff, 0xff, 0xf0, 0,
];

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

pub(crate) fn packets(
    fact: Fact,
    appearance: impl Fn(PlayerId) -> Option<(u16, [u8; 17])>,
    newcomer: Option<PlayerId>,
    world: &World,
    encoding: TextEncoding,
) -> Vec<Result<Packet, WriteError>> {
    match fact {
        Fact::GroundAppeared { .. }
        | Fact::GroundDisappeared { .. }
        | Fact::NpcsAppeared { .. }
        | Fact::NpcsDisappeared { .. }
        | Fact::NpcRangeLost { .. } => Vec::new(),
        Fact::Appeared { who, .. } => {
            let players = who
                .into_iter()
                .filter_map(|sighting| appeared_player(sighting, &appearance, newcomer, encoding))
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
        Fact::Disappeared { who, .. } => {
            let objects = who
                .into_iter()
                .filter_map(|player| appearance(player).map(|(index, _)| index))
                .map(|key| ObjectsDisappearObject { key })
                .collect::<Vec<_>>();
            objects
                .chunks(DISAPPEAR_COUNT_LIMIT)
                .map(|group| {
                    ObjectsDisappear {
                        objects: group.to_vec(),
                    }
                    .write()
                })
                .collect()
        }
        Fact::Walking {
            who, target, facing, ..
        } => moved(appearance(who).map(|(index, _)| index), target, facing)
            .into_iter()
            .collect(),
        Fact::Turned { who, facing, .. } => appearance(who)
            .map(|(key, _)| {
                ActionShown {
                    key,
                    facing: direction_byte(facing),
                    action: STANDING_TURN_ACTION,
                }
                .write()
            })
            .into_iter()
            .collect(),
        Fact::WalkRefused { player, at } => world
            .facing(player)
            .and_then(|facing| moved(appearance(player).map(|(index, _)| index), at, facing))
            .into_iter()
            .collect(),
    }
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
    newcomer: Option<PlayerId>,
    encoding: TextEncoding,
) -> Option<PlayersAppearPlayer> {
    let (mut key, equipment) = appearance(sighting.player)?;
    if Some(sighting.player) == newcomer {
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
        // State 1 makes the original client cast teleport; ordinary visibility uses zero.
        class_and_state: class,
        equipment: equipment.to_vec(),
        effects: 0,
        name: visible_name(sighting.player, sighting.name, encoding)?,
        target_x: sighting.target.x,
        target_y: sighting.target.y,
        facing_and_pk: (direction_byte(sighting.facing) << 4) | NORMAL_PK,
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

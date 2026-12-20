use game::{Cell, Direction};
use protocol::profiles::custom_1_02_09::game::Walk;
use runtime::Flow;

use super::{PlayingService, walk_path};

#[test]
fn every_walk_facing_keeps_its_byte_for_saves_and_reentry() {
    use Direction::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};
    for (byte, facing) in [
        (0, NorthWest),
        (1, North),
        (2, NorthEast),
        (3, East),
        (4, SouthEast),
        (5, South),
        (6, SouthWest),
        (7, West),
    ] {
        assert_eq!(super::direction(byte), Some(facing));
        assert_eq!(crate::profile::direction_byte(facing), byte);
    }
    assert_eq!(super::direction(8), None);
}

#[test]
fn walking_translates_the_start_facing_and_steps_independently() {
    let path = walk_path(Walk {
        from_x: 141,
        from_y: 74,
        facing: 6,
        steps: vec![1, 3],
    })
    .unwrap();
    assert_eq!(path.from, Cell { x: 141, y: 74 });
    assert_eq!(path.facing, Direction::SouthWest);
    assert_eq!(path.steps, [Direction::North, Direction::East]);
}

#[test]
fn a_character_without_quests_gets_no_state_bytes() {
    let Flow::Reply(packets) = PlayingService::quests() else {
        panic!("request did not receive a reply");
    };
    assert_eq!(packets.len(), 1);
    assert_eq!(packets[0].as_bytes(), [0xc1, 4, 0xa0, 0]);
}

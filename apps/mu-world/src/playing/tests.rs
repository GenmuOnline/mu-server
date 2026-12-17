use std::time::Duration;

use game::{Cell, Direction};
use protocol::profiles::webzen_1_02i::game::Walk;
use runtime::Flow;
use tokio::time::Instant;

use super::{PlayingService, admit_walk, walk_path};

#[test]
fn ignored_walks_do_not_postpone_the_next_accepted_request() {
    let first = Instant::now();
    let interval = Duration::from_millis(100);
    let mut last = None;
    assert!(admit_walk(&mut last, first, interval));
    assert!(!admit_walk(&mut last, first + Duration::from_millis(99), interval));
    assert!(admit_walk(&mut last, first + interval, interval));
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

//! Movement and visibility as observed through world facts.

mod engagement_rules;

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;
use std::time::Duration;

use game::{
    Arrival, Cell, ClassKey, Dice, Direction, EnterError, Fact, GroundIdentity, Location, MapNumber, MapRules, Path,
    PlayerId, RelocateError, Sighting, Terrain, VisibilityUpdate, World,
};
use proptest::prelude::{Just, proptest};
use proptest::prop_oneof;
use proptest::sample::select;

use Direction::{East, North, NorthEast, NorthWest, South, SouthEast, SouthWest, West};

const MAP: MapNumber = MapNumber(0);
const OTHER_MAP: MapNumber = MapNumber(1);
const STEP: Duration = Duration::from_millis(10);

struct NoRolls;

impl Dice for NoRolls {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        panic!("unexpected roll with {sides} sides during a world turn");
    }
}

fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn terrain(attributes: &[(Cell, u8)]) -> Terrain {
    let Ok(mut cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    for &(cell, attribute) in attributes {
        cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = attribute;
    }
    Terrain::new(cells)
}

fn rules(view_cells: u8, attributes: &[(Cell, u8)]) -> MapRules {
    MapRules {
        terrain: terrain(attributes),
        view_cells,
        step: STEP,
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    }
}

fn world(view_cells: u8, attributes: &[(Cell, u8)]) -> World {
    World::new(
        BTreeMap::from([(MAP, rules(view_cells, attributes))]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    )
}

fn arrival(name: &str, cell: Cell) -> Arrival {
    Arrival {
        name: name.into(),
        class: ClassKey("TestClass".into()),
        map: MAP,
        cell,
        facing: South,
    }
}

fn sighting(player: PlayerId, name: &str, cell: Cell) -> Sighting {
    Sighting {
        player,
        name: name.into(),
        class: ClassKey("TestClass".into()),
        cell,
        target: cell,
        facing: South,
    }
}

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    match world.enter(arrival(name, at), &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place {name} at {at:?}: {error}"),
    }
}

fn path(from: Cell, steps: impl Into<Vec<Direction>>, facing: Direction) -> Path {
    Path {
        from,
        steps: steps.into(),
        facing,
    }
}

fn test_path() -> Path {
    path(cell(0xB6, 0x73), [West, SouthWest, West], West)
}

#[test]
fn walking_a_player_does_not_roll_the_dice() {
    let mut world = world(2, &[]);
    let player = enter(&mut world, "Walker", cell(9, 10));
    start_walk(&mut world, player, East, Duration::ZERO);

    world.advance(STEP, &mut NoRolls, &mut Vec::new());

    assert_eq!(world.where_is(player), Some((MAP, cell(10, 10))));
}

#[test]
fn ground_interaction_uses_the_authoritative_map_cell_and_terrain() {
    let mut world = World::new(
        BTreeMap::from([
            (MAP, rules(3, &[(cell(11, 10), 0x04), (cell(10, 11), 0x08)])),
            (OTHER_MAP, rules(3, &[])),
        ]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let player = enter(&mut world, "Collector", cell(10, 10));
    assert!(world.can_drop_at(player, cell(9, 10)));
    assert!(!world.can_drop_at(player, cell(11, 10)));
    assert!(!world.can_drop_at(player, cell(10, 11)));
    assert!(world.can_pick_up_at(player, MAP, cell(12, 8)));
    assert!(!world.can_pick_up_at(player, MAP, cell(13, 10)));
    assert!(!world.can_pick_up_at(player, OTHER_MAP, cell(10, 10)));
    world.leave(player, &mut Vec::new());
    assert!(!world.can_pick_up_at(player, MAP, cell(10, 10)));
}

#[test]
fn pickup_distance_uses_the_last_completed_step() {
    let mut world = world(3, &[]);
    let player = enter(&mut world, "Walking", cell(10, 10));
    world.walk(
        player,
        path(cell(10, 10), [East, East], East),
        Duration::ZERO,
        &mut Vec::new(),
    );
    assert!(!world.can_pick_up_at(player, MAP, cell(13, 10)));
    world.advance(STEP, &mut NoRolls, &mut Vec::new());
    assert!(world.can_pick_up_at(player, MAP, cell(13, 10)));
}

#[test]
fn confirmed_ground_items_follow_the_viewport() {
    let mut world = world(2, &[]);
    let owner = enter(&mut world, "Owner", cell(10, 10));
    let observer = enter(&mut world, "Observer", cell(14, 10));
    let reservation = world.reserve_ground_drop(owner, 42, cell(11, 10)).unwrap();
    let key = reservation.key;
    let mut facts = Vec::new();
    assert!(world.confirm_ground_drop(reservation, &mut facts));
    assert!(facts.iter().any(
        |fact| matches!(fact, Fact::GroundAppeared { to, items, new: true } if *to == owner && items[0].key == key)
    ));
    assert!(
        !facts
            .iter()
            .any(|fact| matches!(fact, Fact::GroundAppeared { to, .. } if *to == observer))
    );
    facts.clear();
    world.walk(observer, path(cell(14, 10), [West], West), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(facts.iter().any(
        |fact| matches!(fact, Fact::GroundAppeared { to, items, new: false } if *to == observer && items[0].key == key)
    ));
}

#[test]
fn only_an_in_range_player_can_reserve_and_remove_a_confirmed_item() {
    let mut world = world(3, &[]);
    let owner = enter(&mut world, "Owner", cell(10, 10));
    let distant = enter(&mut world, "Distant", cell(14, 10));
    let drop = world.reserve_ground_drop(owner, 42, cell(11, 10)).unwrap();
    assert!(world.confirm_ground_drop(drop, &mut Vec::new()));
    assert!(
        world
            .reserve_ground_pickup(distant, drop.key, Duration::ZERO, None)
            .is_none()
    );
    let pickup = world
        .reserve_ground_pickup(owner, drop.key, Duration::ZERO, None)
        .unwrap();
    assert!(
        world
            .reserve_ground_pickup(owner, drop.key, Duration::ZERO, None)
            .is_none()
    );
    let mut facts = Vec::new();
    assert!(world.finish_ground_pickup(pickup, true, &mut facts));
    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::GroundDisappeared { to, keys } if *to == owner && keys == &[drop.key]))
    );
    assert!(
        world
            .reserve_ground_pickup(owner, drop.key, Duration::ZERO, None)
            .is_none()
    );
}

fn confirmed_test_drop(world: &mut World, owner: PlayerId) -> Option<game::GroundDropReservation> {
    let drop = world.reserve_ground_drop(owner, 42, cell(11, 10))?;
    world.confirm_ground_drop(drop, &mut Vec::new()).then_some(drop)
}

#[test]
fn expiration_and_pickup_reserve_the_exact_same_drop() {
    let mut world = world(3, &[]);
    assert!(world.set_ground_capacity(1));
    let owner = enter(&mut world, "Owner", cell(10, 10));
    let first = confirmed_test_drop(&mut world, owner).unwrap();
    let pickup = world
        .reserve_ground_pickup(owner, first.key, Duration::ZERO, None)
        .unwrap();
    assert!(world.reserve_ground_expiration(first).is_none());
    assert!(world.finish_ground_pickup(pickup, false, &mut Vec::new()));
    let expiration = world.reserve_ground_expiration(first).unwrap();
    assert!(
        world
            .reserve_ground_pickup(owner, first.key, Duration::ZERO, None)
            .is_none()
    );
    assert!(world.finish_ground_pickup(expiration, true, &mut Vec::new()));
    let replacement = confirmed_test_drop(&mut world, owner).unwrap();
    assert_eq!(first.key, replacement.key);
    assert!(world.reserve_ground_expiration(first).is_none());
    assert!(world.reserve_ground_expiration(replacement).is_some());
}

#[test]
fn relocation_reintroduces_existing_items_without_the_creation_flag() {
    let mut world = world(2, &[]);
    let owner = enter(&mut world, "Owner", cell(10, 10));
    let traveler = enter(&mut world, "Traveler", cell(30, 30));
    let drop = world.reserve_ground_drop(owner, 42, cell(11, 10)).unwrap();
    assert!(world.confirm_ground_drop(drop, &mut Vec::new()));
    let mut facts = Vec::new();
    world
        .relocate(
            traveler,
            Location {
                map: MAP,
                cell: cell(12, 10),
                facing: South,
            },
            &mut facts,
        )
        .unwrap();
    assert!(facts.iter().any(|fact| matches!(fact, Fact::GroundAppeared { to, items, new: false } if *to == traveler && items[0].key == drop.key)));
    assert_eq!(world.ground_sightings(traveler)[0].item, GroundIdentity::Stored(42));
}

#[test]
fn a_standing_turn_updates_facing_and_only_tells_its_observers() {
    let mut world = World::new(
        BTreeMap::from([(MAP, rules(3, &[])), (OTHER_MAP, rules(3, &[]))]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let player = enter(&mut world, "Turning", cell(10, 10));
    let observer = enter(&mut world, "Observer", cell(11, 10));
    enter(&mut world, "Distant", cell(20, 10));
    world
        .enter(
            Arrival {
                map: OTHER_MAP,
                ..arrival("Other map", cell(10, 10))
            },
            &mut Vec::new(),
        )
        .unwrap();
    let mut facts = Vec::new();

    world.turn(player, East, &mut facts);

    assert_eq!(world.facing(player), Some(East));
    assert_eq!(world.where_is(player), Some((MAP, cell(10, 10))));
    assert_eq!(
        facts,
        [Fact::Turned {
            to: observer,
            who: player,
            facing: East
        }]
    );
    assert_eq!(world.sightings(observer)[0].facing, East);
}

#[test]
fn a_standing_turn_does_not_cancel_an_active_walk() {
    let mut world = world(3, &[]);
    let player = enter(&mut world, "Walking", cell(10, 10));
    enter(&mut world, "Observer", cell(11, 10));
    world.walk(
        player,
        path(cell(10, 10), [East], East),
        Duration::ZERO,
        &mut Vec::new(),
    );
    let mut facts = Vec::new();

    world.turn(player, North, &mut facts);

    assert!(facts.is_empty());
    assert_eq!(world.facing(player), Some(East));
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(player), Some((MAP, cell(11, 10))));
}

#[test]
fn relocation_keeps_the_player_id_and_rebuilds_visibility_on_the_destination_map() {
    let mut world = World::new(
        BTreeMap::from([(MAP, rules(3, &[])), (OTHER_MAP, rules(3, &[]))]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let origin = cell(10, 10);
    let destination = cell(20, 20);
    let player = enter(&mut world, "Traveler", origin);
    let old_observer = enter(&mut world, "Old observer", origin);
    let new_observer = world
        .enter(
            Arrival {
                map: OTHER_MAP,
                ..arrival("New observer", destination)
            },
            &mut Vec::new(),
        )
        .unwrap();
    start_walk(&mut world, player, East, Duration::ZERO);
    let mut facts = Vec::new();

    world
        .relocate(
            player,
            Location {
                map: OTHER_MAP,
                cell: destination,
                facing: North,
            },
            &mut facts,
        )
        .unwrap();
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(world.where_is(player), Some((OTHER_MAP, destination)));
    assert_eq!(world.facing(player), Some(North));
    assert!(world.sightings(old_observer).is_empty());
    assert_eq!(
        facts,
        [
            Fact::Disappeared {
                to: old_observer,
                who: vec![player]
            },
            Fact::Appeared {
                to: new_observer,
                who: vec![Sighting {
                    facing: North,
                    ..sighting(player, "Traveler", destination)
                }]
            },
            Fact::Appeared {
                to: player,
                who: vec![sighting(new_observer, "New observer", destination)]
            },
        ]
    );
    start_walk(&mut world, player, West, STEP);
    world.advance(STEP * 2, &mut NoRolls, &mut Vec::new());
    assert_eq!(world.where_is(player), Some((OTHER_MAP, cell(19, 20))));
}

#[test]
fn relocation_refreshes_observers_who_can_see_both_cells_of_the_same_map() {
    let mut world = world(3, &[]);
    let start = cell(10, 10);
    let destination = cell(11, 10);
    let player = enter(&mut world, "Traveler", start);
    let observer = enter(&mut world, "Observer", start);
    let mut facts = Vec::new();

    world
        .relocate(
            player,
            Location {
                map: MAP,
                cell: destination,
                facing: South,
            },
            &mut facts,
        )
        .unwrap();

    assert_eq!(
        facts,
        [
            Fact::Disappeared {
                to: observer,
                who: vec![player]
            },
            Fact::Appeared {
                to: observer,
                who: vec![sighting(player, "Traveler", destination)]
            },
            Fact::Appeared {
                to: player,
                who: vec![sighting(observer, "Observer", start)]
            },
        ]
    );
}

#[test]
fn rejected_relocations_leave_the_player_and_pending_walk_in_place() {
    let blocked = cell(50, 50);
    let unknown_map = MapNumber(99);
    let start = cell(10, 10);
    let mut world = World::new(
        BTreeMap::from([(MAP, rules(3, &[])), (OTHER_MAP, rules(3, &[(blocked, 4)]))]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let player = enter(&mut world, "Traveler", start);
    let observer = enter(&mut world, "Observer", start);
    start_walk(&mut world, player, East, Duration::ZERO);
    let mut facts = Vec::new();

    for (map, error) in [
        (
            OTHER_MAP,
            EnterError::BlockedCell {
                map: OTHER_MAP,
                cell: blocked,
            },
        ),
        (unknown_map, EnterError::UnknownMap(unknown_map)),
    ] {
        assert_eq!(
            world.relocate(
                player,
                Location {
                    map,
                    cell: blocked,
                    facing: North
                },
                &mut facts
            ),
            Err(RelocateError::InvalidDestination(error))
        );
        assert_eq!(world.where_is(player), Some((MAP, start)));
        assert_eq!(world.facing(player), Some(East));
        assert_eq!(world.sightings(player), [sighting(observer, "Observer", start)]);
        assert!(facts.is_empty());
    }
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(player), Some((MAP, cell(11, 10))));
}

#[test]
fn a_player_who_left_cannot_relocate_a_replacement() {
    let mut world = world(3, &[]);
    let start = cell(10, 10);
    let player = enter(&mut world, "Traveler", start);
    world.leave(player, &mut Vec::new());
    let replacement = enter(&mut world, "Replacement", start);
    let mut facts = Vec::new();

    assert_eq!(
        world.relocate(
            player,
            Location {
                map: MAP,
                cell: cell(20, 20),
                facing: North
            },
            &mut facts
        ),
        Err(RelocateError::UnknownPlayer(player))
    );
    assert_eq!(world.where_is(replacement), Some((MAP, start)));
    assert!(facts.is_empty());
}

#[test]
fn two_players_in_view_see_each_other_appear() {
    let mut world = world(3, &[]);
    let first_cell = cell(10, 10);
    let second_cell = cell(13, 13);
    let first = enter(&mut world, "First", first_cell);
    let mut facts = Vec::new();
    let second = world.enter(arrival("Second", second_cell), &mut facts).unwrap();
    assert_eq!(facts.len(), 2);
    assert!(facts.contains(&Fact::Appeared {
        to: first,
        who: vec![sighting(second, "Second", second_cell)],
    }));
    assert!(facts.contains(&Fact::Appeared {
        to: second,
        who: vec![sighting(first, "First", first_cell)],
    }));
}

#[test]
fn a_player_out_of_view_sees_nothing() {
    let mut world = world(3, &[]);
    enter(&mut world, "First", cell(10, 10));
    let mut facts = Vec::new();
    world.enter(arrival("Second", cell(14, 10)), &mut facts).unwrap();
    assert!(facts.is_empty());
}

#[test]
fn a_walk_is_told_to_the_walker_and_to_whoever_sees_it() {
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", test_path().from);
    let observer = enter(&mut world, "Observer", cell(0xB6, 0x74));
    enter(&mut world, "Far", cell(0, 0));

    let mut facts = Vec::new();
    world.walk(walker, test_path(), Duration::ZERO, &mut facts);
    world.advance(STEP * 3, &mut NoRolls, &mut facts);

    assert_eq!(facts.len(), 2);
    for to in [walker, observer] {
        assert!(facts.contains(&Fact::Walking {
            to,
            who: walker,
            target: cell(0xB3, 0x74),
            facing: West,
        }));
    }
}

#[test]
fn the_position_advances_one_cell_per_step_time() {
    let mut world = world(5, &[]);
    let player = enter(&mut world, "Walker", test_path().from);
    let mut facts = Vec::new();
    world.walk(player, test_path(), Duration::ZERO, &mut facts);
    world.advance(STEP - Duration::from_nanos(1), &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(player), Some((MAP, cell(0xB6, 0x73))));
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(player), Some((MAP, cell(0xB5, 0x73))));
    world.advance(STEP * 3, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(player), Some((MAP, cell(0xB3, 0x74))));
}

#[test]
fn a_sighting_during_a_walk_shows_the_latest_step_direction_and_final_target() {
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", test_path().from);
    let mut facts = Vec::new();
    let target = cell(0xB3, 0x74);

    world.walk(walker, test_path(), Duration::ZERO, &mut facts);
    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(
        facts,
        vec![Fact::Walking {
            to: walker,
            who: walker,
            target,
            facing: West,
        }]
    );
    facts.clear();

    let observer = world.enter(arrival("Observer", cell(0xB4, 0x75)), &mut facts).unwrap();
    assert_eq!(facts.len(), 2);
    assert!(facts.contains(&Fact::Appeared {
        to: observer,
        who: vec![Sighting {
            target,
            facing: SouthWest,
            ..sighting(walker, "Walker", cell(0xB4, 0x74))
        }],
    }));
}

#[test]
fn walking_into_view_makes_both_appear_and_out_of_it_disappear() {
    let mut world = world(1, &[]);
    let observer = enter(&mut world, "Observer", cell(16, 10));
    let walker = enter(&mut world, "Walker", cell(14, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(cell(14, 10), [East; 4], East), Duration::ZERO, &mut facts);
    facts.clear();

    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(facts.len(), 2);
    let mut walker_sighting = sighting(walker, "Walker", cell(15, 10));
    walker_sighting.target = cell(18, 10);
    walker_sighting.facing = East;
    assert!(facts.contains(&Fact::Appeared {
        to: observer,
        who: vec![walker_sighting]
    }));
    assert!(facts.contains(&Fact::Appeared {
        to: walker,
        who: vec![sighting(observer, "Observer", cell(16, 10))],
    }));

    facts.clear();
    world.advance(STEP * 4, &mut NoRolls, &mut facts);
    assert_eq!(facts.len(), 2);
    assert!(facts.contains(&Fact::Disappeared {
        to: observer,
        who: vec![walker]
    }));
    assert!(facts.contains(&Fact::Disappeared {
        to: walker,
        who: vec![observer]
    }));
}

#[test]
fn equal_deadline_steps_keep_out_of_view_players_out_regardless_of_entry_order() {
    for reversed in [false, true] {
        let mut world = world(1, &[]);
        let (left, right) = if reversed {
            let right = enter(&mut world, "Right", cell(12, 10));
            (enter(&mut world, "Left", cell(10, 10)), right)
        } else {
            let left = enter(&mut world, "Left", cell(10, 10));
            (left, enter(&mut world, "Right", cell(12, 10)))
        };
        start_walk(&mut world, left, East, Duration::ZERO);
        start_walk(&mut world, right, East, Duration::ZERO);

        let mut facts = Vec::new();
        world.advance(STEP, &mut NoRolls, &mut facts);

        assert_eq!(world.where_is(left), Some((MAP, cell(11, 10))));
        assert_eq!(world.where_is(right), Some((MAP, cell(13, 10))));
        assert!(facts.is_empty(), "{facts:?}");
    }
}

#[test]
fn sequential_visibility_reports_a_transient_sighting_between_equal_deadline_steps() {
    let mut world = World::with_visibility(
        BTreeMap::from([(MAP, rules(1, &[]))]),
        VisibilityUpdate::Sequential,
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let left = enter(&mut world, "Left", cell(10, 10));
    let right = enter(&mut world, "Right", cell(12, 10));
    start_walk(&mut world, left, East, Duration::ZERO);
    start_walk(&mut world, right, East, Duration::ZERO);

    let mut facts = Vec::new();
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_transient_eastward_sightings(&facts, left, right);
}

#[test]
fn players_who_enter_each_others_view_with_equal_deadlines_appear_once_each() {
    let mut world = world(1, &[]);
    let left = enter(&mut world, "Left", cell(10, 10));
    let right = enter(&mut world, "Right", cell(13, 10));
    start_walk(&mut world, left, East, Duration::ZERO);
    start_walk(&mut world, right, West, Duration::ZERO);

    let mut facts = Vec::new();
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(facts.len(), 2);
    assert!(facts.contains(&Fact::Appeared {
        to: left,
        who: vec![Sighting {
            facing: West,
            ..sighting(right, "Right", cell(12, 10))
        }],
    }));
    assert!(facts.contains(&Fact::Appeared {
        to: right,
        who: vec![Sighting {
            facing: East,
            ..sighting(left, "Left", cell(11, 10))
        }],
    }));
}

#[test]
fn players_who_leave_each_others_view_with_equal_deadlines_disappear_once_each() {
    let mut world = world(1, &[]);
    let left = enter(&mut world, "Left", cell(15, 10));
    let right = enter(&mut world, "Right", cell(16, 10));
    start_walk(&mut world, left, West, Duration::ZERO);
    start_walk(&mut world, right, East, Duration::ZERO);

    let mut facts = Vec::new();
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(facts.len(), 2);
    assert!(facts.contains(&Fact::Disappeared {
        to: left,
        who: vec![right]
    }));
    assert!(facts.contains(&Fact::Disappeared {
        to: right,
        who: vec![left]
    }));
}

#[test]
fn a_late_advance_reports_a_visibility_change_between_distinct_deadlines() {
    let mut world = world(1, &[]);
    let left = enter(&mut world, "Left", cell(10, 10));
    let right = enter(&mut world, "Right", cell(12, 10));
    start_walk(&mut world, left, East, Duration::ZERO);
    start_walk(&mut world, right, East, STEP / 2);

    let mut facts = Vec::new();
    world.advance(STEP * 2, &mut NoRolls, &mut facts);

    assert_transient_eastward_sightings(&facts, left, right);
}

fn start_walk(world: &mut World, player: PlayerId, direction: Direction, now: Duration) {
    let Some((_, from)) = world.where_is(player) else {
        panic!("player missing before walk");
    };
    world.walk(player, path(from, [direction], direction), now, &mut Vec::new());
}

fn assert_transient_eastward_sightings(facts: &[Fact], left: PlayerId, right: PlayerId) {
    assert_eq!(facts.len(), 4);
    let (appearances, disappearances) = facts.split_at(2);
    assert!(appearances.contains(&Fact::Appeared {
        to: left,
        who: vec![Sighting {
            facing: East,
            target: cell(13, 10),
            ..sighting(right, "Right", cell(12, 10))
        }],
    }));
    assert!(appearances.contains(&Fact::Appeared {
        to: right,
        who: vec![Sighting {
            facing: East,
            ..sighting(left, "Left", cell(11, 10))
        }],
    }));
    assert!(disappearances.contains(&Fact::Disappeared {
        to: left,
        who: vec![right]
    }));
    assert!(disappearances.contains(&Fact::Disappeared {
        to: right,
        who: vec![left]
    }));
}

#[test]
fn a_path_through_a_blocked_cell_is_refused_and_nobody_sees_it() {
    let from = cell(10, 10);
    let mut world = world(5, &[(cell(12, 10), 4)]);
    let walker = enter(&mut world, "Walker", from);
    enter(&mut world, "Observer", cell(10, 11));

    let mut facts = Vec::new();
    world.walk(walker, path(from, [East; 3], East), Duration::ZERO, &mut facts);
    world.advance(STEP * 3, &mut NoRolls, &mut facts);
    assert_eq!(
        facts,
        vec![Fact::WalkRefused {
            player: walker,
            at: from
        }]
    );
    assert_eq!(world.where_is(walker), Some((MAP, from)));
}

#[test]
fn a_path_that_starts_too_far_from_the_player_is_refused() {
    let from = cell(10, 10);
    let mut world = world(5, &[]);
    let player = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();
    world.walk(player, path(cell(14, 10), [East], East), Duration::ZERO, &mut facts);
    assert_eq!(facts, vec![Fact::WalkRefused { player, at: from }]);
}

#[test]
fn a_diagonal_offset_beyond_the_distance_tolerance_is_refused() {
    let from = cell(10, 10);
    let mut world = world(3, &[]);
    let walker = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();

    world.walk(walker, path(cell(13, 11), [East], East), Duration::ZERO, &mut facts);

    assert_eq!(
        facts,
        vec![Fact::WalkRefused {
            player: walker,
            at: from
        }]
    );
    assert_eq!(world.where_is(walker), Some((MAP, from)));
}

#[test]
fn a_valid_offset_changes_visibility_before_announcing_the_walk_from_the_reported_origin() {
    let from = cell(14, 10);
    let reported = cell(17, 10);
    let target = cell(18, 10);
    let mut world = world(1, &[]);
    let walker = enter(&mut world, "Walker", from);
    let previous_observer = enter(&mut world, "Previous", cell(13, 10));
    let new_observer = enter(&mut world, "New", target);
    let mut facts = Vec::new();

    world.walk(walker, path(reported, [East], East), Duration::ZERO, &mut facts);

    assert_eq!(world.where_is(walker), Some((MAP, reported)));
    assert_eq!(facts.len(), 6);
    let (visibility, walking) = facts.split_at(4);
    let expected_visibility = [
        Fact::Disappeared {
            to: previous_observer,
            who: vec![walker],
        },
        Fact::Disappeared {
            to: walker,
            who: vec![previous_observer],
        },
        Fact::Appeared {
            to: new_observer,
            who: vec![Sighting {
                target,
                facing: East,
                ..sighting(walker, "Walker", reported)
            }],
        },
        Fact::Appeared {
            to: walker,
            who: vec![sighting(new_observer, "New", target)],
        },
    ];
    assert!(expected_visibility.iter().all(|fact| visibility.contains(fact)));
    let expected_walks = [walker, new_observer].map(|to| Fact::Walking {
        to,
        who: walker,
        target,
        facing: East,
    });
    assert!(expected_walks.iter().all(|fact| walking.contains(fact)));

    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, target)));
}

#[test]
fn an_offset_path_cannot_cross_or_start_on_a_blocked_cell_and_is_validated_before_moving() {
    for blocked in [cell(11, 10), cell(12, 10), cell(13, 11)] {
        let from = cell(10, 10);
        let mut world = world(3, &[(blocked, 4)]);
        let walker = enter(&mut world, "Walker", from);
        let mut facts = Vec::new();

        world.walk(
            walker,
            path(cell(12, 10), [SouthEast], SouthEast),
            Duration::ZERO,
            &mut facts,
        );

        assert_eq!(
            facts,
            vec![Fact::WalkRefused {
                player: walker,
                at: from
            }],
            "{blocked:?}"
        );
        assert_eq!(world.where_is(walker), Some((MAP, from)));
    }
}

#[test]
fn an_oblique_offset_cannot_skip_a_cell_crossed_between_steps() {
    let from = cell(10, 10);
    let mut world = world(3, &[(cell(11, 10), 4)]);
    let walker = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();

    world.walk(walker, path(cell(12, 11), [East], East), Duration::ZERO, &mut facts);

    assert_eq!(
        facts,
        vec![Fact::WalkRefused {
            player: walker,
            at: from
        }]
    );
}

#[test]
fn a_new_path_replaces_the_one_in_progress() {
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", cell(10, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East; 3], East), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);
    world.walk(walker, path(cell(11, 10), [South], South), STEP, &mut facts);
    world.advance(STEP * 3, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 11))));
}

#[test]
fn a_replacement_applies_due_steps_using_the_maps_visibility_mode() {
    for mode in [VisibilityUpdate::Simultaneous, VisibilityUpdate::Sequential] {
        let mut world = World::with_visibility(
            BTreeMap::from([(MAP, rules(1, &[]))]),
            mode,
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let left = enter(&mut world, "Left", cell(10, 10));
        let right = enter(&mut world, "Right", cell(12, 10));
        start_walk(&mut world, left, East, Duration::ZERO);
        start_walk(&mut world, right, East, Duration::ZERO);
        let mut facts = Vec::new();

        world.walk(left, path(cell(11, 10), [], North), STEP, &mut facts);

        assert_eq!(world.where_is(left), Some((MAP, cell(11, 10))), "{mode:?}");
        assert_eq!(world.where_is(right), Some((MAP, cell(13, 10))), "{mode:?}");
        assert_eq!(
            facts.pop(),
            Some(Fact::Walking {
                to: left,
                who: left,
                target: cell(11, 10),
                facing: North,
            })
        );
        match mode {
            VisibilityUpdate::Simultaneous => assert!(facts.is_empty(), "{facts:?}"),
            VisibilityUpdate::Sequential => assert_transient_eastward_sightings(&facts, left, right),
        }
    }
}

#[test]
fn a_refused_replacement_cancels_the_path_in_progress() {
    for mode in [VisibilityUpdate::Simultaneous, VisibilityUpdate::Sequential] {
        let from = cell(10, 10);
        let stopped_at = cell(11, 10);
        let mut world = World::with_visibility(
            BTreeMap::from([(MAP, rules(5, &[(cell(11, 11), 8)]))]),
            mode,
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let walker = enter(&mut world, "Walker", from);
        let observer = enter(&mut world, "Observer", cell(9, 10));
        enter(&mut world, "Far", cell(50, 10));
        let mut facts = Vec::new();
        world.walk(walker, path(from, [East; 2], North), Duration::ZERO, &mut facts);
        world.advance(STEP, &mut NoRolls, &mut facts);
        facts.clear();

        world.walk(walker, path(stopped_at, [South], South), STEP, &mut facts);
        world.advance(STEP * 2, &mut NoRolls, &mut facts);

        assert_eq!(
            facts,
            vec![
                Fact::WalkRefused {
                    player: walker,
                    at: stopped_at
                },
                Fact::Walking {
                    to: observer,
                    who: walker,
                    target: stopped_at,
                    facing: East
                },
            ],
            "{mode:?}"
        );
        assert_eq!(world.where_is(walker), Some((MAP, stopped_at)));
    }
}

#[test]
fn a_path_at_the_limit_is_accepted() {
    let from = cell(10, 10);
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();

    world.walk(walker, path(from, [East; 14], East), Duration::ZERO, &mut facts);

    assert_eq!(
        facts,
        vec![Fact::Walking {
            to: walker,
            who: walker,
            target: cell(24, 10),
            facing: East
        }]
    );
}

#[test]
fn a_path_longer_than_the_limit_is_refused() {
    for (longest_path_steps, requested_steps) in [(14, 15), (2, 3)] {
        let from = cell(10, 10);
        let mut map_rules = rules(5, &[]);
        map_rules.longest_path_steps = longest_path_steps;
        let mut world = World::new(
            BTreeMap::from([(MAP, map_rules)]),
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let walker = enter(&mut world, "Walker", from);
        enter(&mut world, "Observer", cell(9, 10));
        let mut facts = Vec::new();

        world.walk(
            walker,
            path(cell(11, 10), vec![East; requested_steps], East),
            Duration::ZERO,
            &mut facts,
        );
        world.advance(STEP * 15, &mut NoRolls, &mut facts);

        assert_eq!(
            facts,
            vec![Fact::WalkRefused {
                player: walker,
                at: from
            }]
        );
        assert_eq!(world.where_is(walker), Some((MAP, from)));
    }
}

#[test]
fn a_turn_in_place_replaces_a_walk_and_announces_the_current_cell() {
    let from = cell(10, 10);
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", from);
    let observer = enter(&mut world, "Observer", cell(9, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(from, [East], East), Duration::ZERO, &mut facts);
    facts.clear();

    world.walk(walker, path(cell(11, 10), [], North), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(world.where_is(walker), Some((MAP, from)));
    assert_eq!(facts.len(), 2);
    for to in [walker, observer] {
        assert!(facts.contains(&Fact::Walking {
            to,
            who: walker,
            target: from,
            facing: North,
        }));
    }
}

#[test]
fn a_turn_reporting_a_blocked_origin_is_refused() {
    assert_turn_refused(cell(12, 10));
}

#[test]
fn a_turn_reporting_an_origin_across_a_wall_is_refused() {
    assert_turn_refused(cell(11, 10));
}

fn assert_turn_refused(blocked: Cell) {
    let from = cell(10, 10);
    let mut world = world(5, &[(blocked, 4)]);
    let walker = enter(&mut world, "Walker", from);
    let observer = enter(&mut world, "Observer", cell(9, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(from, [South], South), Duration::ZERO, &mut facts);
    facts.clear();

    world.walk(walker, path(cell(12, 10), [], North), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(
        facts,
        vec![
            Fact::WalkRefused {
                player: walker,
                at: from
            },
            Fact::Walking {
                to: observer,
                who: walker,
                target: from,
                facing: South
            },
        ]
    );
    assert_eq!(world.where_is(walker), Some((MAP, from)));
}

#[test]
fn zero_step_time_applies_the_whole_walk_at_the_requested_time() {
    let mut rules = rules(1, &[]);
    rules.step = Duration::ZERO;
    let mut world = World::new(
        BTreeMap::from([(MAP, rules)]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let from = cell(10, 10);
    let walker = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();

    world.walk(walker, path(from, [East; 2], East), STEP, &mut facts);

    assert_eq!(world.where_is(walker), Some((MAP, cell(12, 10))));
    assert_eq!(
        facts,
        vec![Fact::Walking {
            to: walker,
            who: walker,
            target: cell(12, 10),
            facing: East,
        }]
    );
}

#[test]
fn a_player_who_leaves_is_seen_to_disappear() {
    let mut world = world(3, &[]);
    let leaving = enter(&mut world, "Leaving", cell(10, 10));
    let observer = enter(&mut world, "Observer", cell(11, 10));
    enter(&mut world, "Far", cell(50, 50));
    let mut facts = Vec::new();
    world.leave(leaving, &mut facts);
    assert_eq!(
        facts,
        vec![Fact::Disappeared {
            to: observer,
            who: vec![leaving]
        }]
    );
}

#[test]
fn an_old_id_does_nothing_once_its_slot_was_reused() {
    let mut world = world(3, &[]);
    let old = enter(&mut world, "Old", cell(10, 10));
    let mut facts = Vec::new();
    world.walk(old, path(cell(10, 10), [East], East), Duration::ZERO, &mut facts);
    world.leave(old, &mut facts);
    let new = enter(&mut world, "New", cell(10, 10));
    facts.clear();

    world.walk(old, path(cell(10, 10), [East], East), Duration::ZERO, &mut facts);
    world.leave(old, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(facts.is_empty());
    assert_eq!(world.where_is(old), None);
    assert_eq!(world.where_is(new), Some((MAP, cell(10, 10))));
}

#[test]
fn nobody_enters_on_a_blocked_cell_or_an_unknown_map() {
    let wall = cell(10, 10);
    let mut world = world(3, &[(wall, 4)]);
    let mut facts = Vec::new();
    assert!(matches!(
        world.enter(arrival("Wall", wall), &mut facts),
        Err(EnterError::BlockedCell { .. })
    ));
    let mut unknown = arrival("Unknown", cell(20, 20));
    unknown.map = OTHER_MAP;
    assert!(matches!(
        world.enter(unknown, &mut facts),
        Err(EnterError::UnknownMap(_))
    ));
    assert!(facts.is_empty());
}

#[test]
fn separate_maps_do_not_share_visibility_or_player_ids() {
    let mut world = World::new(
        BTreeMap::from([(MAP, rules(3, &[])), (OTHER_MAP, rules(3, &[]))]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let position = cell(10, 10);
    let first = enter(&mut world, "First", position);
    let mut other = arrival("Other", position);
    other.map = OTHER_MAP;

    let mut facts = Vec::new();
    let second = world.enter(other, &mut facts).unwrap();
    assert_ne!(first, second);
    assert!(facts.is_empty());
    assert_eq!(world.where_is(first), Some((MAP, position)));
    assert_eq!(world.where_is(second), Some((OTHER_MAP, position)));
}

#[test]
fn a_step_past_the_edge_does_not_wrap() {
    let from = cell(255, 10);
    let mut world = world(3, &[]);
    let player = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();
    world.walk(player, path(from, [East], East), Duration::ZERO, &mut facts);
    assert_eq!(facts, vec![Fact::WalkRefused { player, at: from }]);
}

#[test]
fn a_safe_zone_is_reported_at_the_current_cell() {
    let from = cell(10, 10);
    let mut world = world(3, &[(cell(11, 10), 1)]);
    let player = enter(&mut world, "Walker", from);
    let mut facts = Vec::new();
    world.walk(player, path(from, [East], East), Duration::ZERO, &mut facts);
    assert!(!world.is_in_a_safe_zone(player));
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(world.is_in_a_safe_zone(player));
    world.leave(player, &mut facts);
    assert!(!world.is_in_a_safe_zone(player));
}

proptest! {
    #[test]
    fn whatever_the_paths_nobody_stands_on_a_blocked_cell(
        paths in proptest::collection::vec((
            -3_i8..=3,
            -3_i8..=3,
            proptest::collection::vec(
                prop_oneof![Just(NorthWest), Just(North), Just(NorthEast), Just(East),
                            Just(SouthEast), Just(South), Just(SouthWest), Just(West)],
                0..8,
            ),
        ), 0..12),
    ) {
        let mut world = world(3, &[(cell(3, 2), 4), (cell(2, 3), 8)]);
        let player = enter(&mut world, "Walker", cell(2, 2));
        let mut facts = Vec::new();
        let mut now = Duration::ZERO;
        for (offset_x, offset_y, steps) in paths {
            let (_, from) = world.where_is(player).unwrap();
            let reported = cell(
                from.x.saturating_add_signed(offset_x),
                from.y.saturating_add_signed(offset_y),
            );
            let step_count = steps.len();
            world.walk(player, path(reported, steps, East), now, &mut facts);
            for _ in 0..=step_count {
                now += STEP;
                world.advance(now, &mut NoRolls, &mut facts);
                let (_, current) = world.where_is(player).unwrap();
                proptest::prop_assert_ne!(current, cell(3, 2));
                proptest::prop_assert_ne!(current, cell(2, 3));
            }
        }
    }
}

#[test]
fn the_last_step_keeps_the_facing_announced_to_other_players() {
    let mut world = world(1, &[]);
    let walker = enter(&mut world, "Walker", cell(14, 10));
    world.walk(
        walker,
        path(cell(14, 10), [East, East], West),
        Duration::ZERO,
        &mut Vec::new(),
    );
    world.advance(STEP, &mut NoRolls, &mut Vec::new());
    assert_eq!(world.facing(walker), Some(East));
    world.advance(STEP * 2, &mut NoRolls, &mut Vec::new());
    assert_eq!(world.facing(walker), Some(West));
}

#[test]
fn a_diagonal_step_at_the_corner_reports_the_lost_then_gained_players_in_id_order() {
    for mode in [VisibilityUpdate::Simultaneous, VisibilityUpdate::Sequential] {
        let mut world = World::with_visibility(
            BTreeMap::from([(MAP, rules(1, &[]))]),
            mode,
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let walker = enter(&mut world, "Walker", cell(253, 253));
        let left = enter(&mut world, "Left", cell(252, 254));
        let above = enter(&mut world, "Above", cell(253, 252));
        let below = enter(&mut world, "Below", cell(253, 255));
        let right = enter(&mut world, "Right", cell(255, 253));
        enter(&mut world, "Still visible", cell(254, 254));
        start_walk(&mut world, walker, SouthEast, Duration::ZERO);
        let mut facts = Vec::new();

        world.advance(STEP, &mut NoRolls, &mut facts);

        let moved = Sighting {
            facing: SouthEast,
            ..sighting(walker, "Walker", cell(254, 254))
        };
        assert_eq!(
            facts,
            [
                Fact::Disappeared {
                    to: left,
                    who: vec![walker]
                },
                Fact::Disappeared {
                    to: above,
                    who: vec![walker]
                },
                Fact::Disappeared {
                    to: walker,
                    who: vec![left, above]
                },
                Fact::Appeared {
                    to: below,
                    who: vec![moved.clone()]
                },
                Fact::Appeared {
                    to: right,
                    who: vec![moved]
                },
                Fact::Appeared {
                    to: walker,
                    who: vec![
                        sighting(below, "Below", cell(253, 255)),
                        sighting(right, "Right", cell(255, 253))
                    ],
                },
            ],
            "{mode:?}"
        );
    }
}

#[test]
fn simultaneous_walkers_report_a_shared_cell_only_once_with_zero_view_radius() {
    let mut world = world(0, &[]);
    let left = enter(&mut world, "Left", cell(0, 0));
    let right = enter(&mut world, "Right", cell(2, 0));
    let staying = enter(&mut world, "Staying", cell(0, 0));
    start_walk(&mut world, left, East, Duration::ZERO);
    start_walk(&mut world, right, West, Duration::ZERO);
    let mut facts = Vec::new();

    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(
        facts,
        [
            Fact::Disappeared {
                to: staying,
                who: vec![left]
            },
            Fact::Disappeared {
                to: left,
                who: vec![staying]
            },
            Fact::Appeared {
                to: right,
                who: vec![Sighting {
                    facing: East,
                    ..sighting(left, "Left", cell(1, 0))
                }],
            },
            Fact::Appeared {
                to: left,
                who: vec![Sighting {
                    facing: West,
                    ..sighting(right, "Right", cell(1, 0))
                }],
            },
        ]
    );
}

#[test]
fn an_immediate_walk_reports_the_final_view_even_when_it_moves_farther_than_the_radius() {
    let mut rules = rules(1, &[]);
    rules.step = Duration::ZERO;
    let mut world = World::new(
        BTreeMap::from([(MAP, rules)]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    let walker = enter(&mut world, "Walker", cell(0, 0));
    enter(&mut world, "Passed", cell(12, 0));
    let observer = enter(&mut world, "Observer", cell(15, 0));
    let mut facts = Vec::new();

    world.walk(walker, path(cell(0, 0), [East; 14], East), Duration::ZERO, &mut facts);

    assert_eq!(
        facts,
        [
            Fact::Walking {
                to: walker,
                who: walker,
                target: cell(14, 0),
                facing: East
            },
            Fact::Appeared {
                to: observer,
                who: vec![Sighting {
                    facing: East,
                    ..sighting(walker, "Walker", cell(14, 0))
                }],
            },
            Fact::Appeared {
                to: walker,
                who: vec![sighting(observer, "Observer", cell(15, 0))],
            },
        ]
    );
}

#[test]
fn the_largest_radius_keeps_players_in_view_across_opposite_corners() {
    let mut world = world(u8::MAX, &[]);
    let walker = enter(&mut world, "Walker", cell(1, 1));
    let far = enter(&mut world, "Far", cell(255, 255));
    let near = enter(&mut world, "Near", cell(0, 0));
    let mut facts = Vec::new();

    world.walk(
        walker,
        path(cell(1, 1), [NorthWest], NorthWest),
        Duration::ZERO,
        &mut facts,
    );
    world.advance(STEP, &mut NoRolls, &mut facts);

    assert_eq!(
        facts,
        [walker, far, near].map(|to| Fact::Walking {
            to,
            who: walker,
            target: cell(0, 0),
            facing: NorthWest,
        })
    );
    assert_eq!(
        world.sightings(walker),
        [sighting(far, "Far", cell(255, 255)), sighting(near, "Near", cell(0, 0))]
    );
}

proptest! {
    #[test]
    fn visibility_facts_match_player_positions(
        radius in select(vec![0, 1, 2, 3, 5, 15, 254, 255]),
        center in select(vec![0_u8, 127, 255]),
        step in select(vec![Duration::ZERO, STEP]),
        actions in proptest::collection::vec((
            0_usize..4, -2_i8..=2, -2_i8..=2,
            proptest::option::of(proptest::collection::vec(
                select(vec![NorthWest, North, NorthEast, East, SouthEast, South, SouthWest, West]), 1..=4,
            )),
            proptest::bool::ANY,
        ), 1..=16),
    ) {
        let low = center.saturating_sub(radius);
        let high = center.saturating_add(radius);
        for mode in [VisibilityUpdate::Simultaneous, VisibilityUpdate::Sequential] {
            let mut map = rules(radius, &[]);
            map.step = step;
            let mut world = World::with_visibility(BTreeMap::from([(MAP, map)]), mode, hit_rules::REPACK, engagement_rules::engagement_rules());
            let mut views = PlayerViews::new();
            let mut facts = Vec::new();
            let starts = [cell(center, center), cell(low, high), cell(high, low), cell(high, high)];
            let mut players = starts.map(|at| {
                let player = world.enter(arrival("Player", at), &mut facts).unwrap();
                views.insert(player, BTreeSet::new());
                player
            });
            check_views(&world, radius, &mut views, &mut facts);

            let mut now = Duration::ZERO;
            for &(index, offset_x, offset_y, ref steps, advance) in &actions {
                let player = players[index];
                let (_, at) = world.where_is(player).unwrap();
                let from = cell(at.x.saturating_add_signed(offset_x), at.y.saturating_add_signed(offset_y));
                if let Some(steps) = steps {
                    world.walk(player, path(from, steps.as_slice(), East), now, &mut facts);
                } else {
                    world.leave(player, &mut facts);
                    views.remove(&player);
                    check_views(&world, radius, &mut views, &mut facts);
                    let replacement = world.enter(arrival("Replacement", from), &mut facts).unwrap();
                    players[index] = replacement;
                    views.insert(replacement, BTreeSet::new());
                }
                check_views(&world, radius, &mut views, &mut facts);
                if advance {
                    now += STEP;
                    world.advance(now, &mut NoRolls, &mut facts);
                    check_views(&world, radius, &mut views, &mut facts);
                }
            }
            world.advance(Duration::MAX, &mut NoRolls, &mut facts);
            check_views(&world, radius, &mut views, &mut facts);
        }
    }
}

type PlayerViews = BTreeMap<PlayerId, BTreeSet<PlayerId>>;

fn apply_visibility_fact(views: &mut PlayerViews, fact: Fact) {
    match fact {
        Fact::Appeared { to, who } => {
            let Some(seen) = views.get_mut(&to) else {
                panic!("appearance for missing player {to:?}");
            };
            assert!(!who.is_empty() && who.iter().map(|sighting| sighting.player).is_sorted());
            for sighting in who {
                assert!(seen.insert(sighting.player), "duplicate appearance for {to:?}");
            }
        }
        Fact::Disappeared { to, who } => {
            let Some(seen) = views.get_mut(&to) else {
                panic!("disappearance for missing player {to:?}");
            };
            assert!(!who.is_empty() && who.is_sorted());
            for player in who {
                assert!(seen.remove(&player), "unknown player {player:?} for {to:?}");
            }
        }
        Fact::Walking { .. }
        | Fact::Turned { .. }
        | Fact::WalkRefused { .. }
        | Fact::GroundAppeared { .. }
        | Fact::GroundDisappeared { .. }
        | Fact::MonstersAppeared { .. }
        | Fact::MonsterKilled(_)
        | Fact::MonsterDied { .. }
        | Fact::MonstersDisappeared { .. }
        | Fact::MonsterWalking { .. }
        | Fact::NpcsAppeared { .. }
        | Fact::NpcsDisappeared { .. }
        | Fact::NpcRangeLost { .. }
        | Fact::Attacked { .. }
        | Fact::AttackResult { .. }
        | Fact::SkillCast { .. }
        | Fact::AreaSkillCast { .. }
        | Fact::MonsterAttacked { .. }
        | Fact::MonsterStrike { .. }
        | Fact::ExperienceExpired(_)
        | Fact::PlayerDamaged { .. }
        | Fact::ExperienceGained { .. }
        | Fact::LeveledUp { .. }
        | Fact::SummonLife { .. }
        | Fact::PlayerBlow { .. }
        | Fact::SummonPlayerStrike { .. }
        | Fact::SummonAggression { .. }
        | Fact::SummonKilled { .. }
        | Fact::SummonStrike { .. } => {}
    }
}

fn check_views(world: &World, radius: u8, views: &mut PlayerViews, facts: &mut Vec<Fact>) {
    for fact in facts.drain(..) {
        apply_visibility_fact(views, fact);
    }
    let mut positions = BTreeMap::new();
    for &player in views.keys() {
        let Some((_, at)) = world.where_is(player) else {
            panic!("missing player {player:?}");
        };
        positions.insert(player, at);
    }
    for (&observer, &here) in &positions {
        let expected: BTreeSet<_> = positions
            .iter()
            .filter_map(|(&other, &there)| {
                let distance = here.x.abs_diff(there.x).max(here.y.abs_diff(there.y));
                (observer != other && distance <= radius).then_some(other)
            })
            .collect();
        assert_eq!(views[&observer], expected, "view of {observer:?} at {here:?}");
        let sightings = world.sightings(observer);
        assert!(
            sightings.iter().map(|sighting| sighting.player).eq(expected),
            "unexpected sightings of {observer:?} at {here:?}: {sightings:?}"
        );
    }
}

#[test]
#[ignore = "measures crowded walks in release mode"]
fn crowded_walks() {
    for mode in [VisibilityUpdate::Simultaneous, VisibilityUpdate::Sequential] {
        let mut world = World::with_visibility(
            BTreeMap::from([(MAP, rules(15, &[]))]),
            mode,
            hit_rules::REPACK,
            engagement_rules::engagement_rules(),
        );
        let mut crowd = Vec::new();
        let mut views = PlayerViews::new();
        for column in 0..50 {
            for row in 0..60 {
                let at = cell(78 + 2 * column, 78 + row + 2 * row / 3);
                let mut facts = Vec::new();
                let player = world
                    .enter(arrival(&format!("Player{}", crowd.len()), at), &mut facts)
                    .unwrap();
                views.insert(player, BTreeSet::new());
                facts
                    .into_iter()
                    .for_each(|fact| apply_visibility_fact(&mut views, fact));
                crowd.push((player, at));
            }
        }
        measure_walks(world, mode, &crowd, views);
    }
}

fn measure_walks(mut world: World, mode: VisibilityUpdate, crowd: &[(PlayerId, Cell)], mut views: PlayerViews) {
    use std::time::Instant;

    let mut now = Duration::ZERO;
    let mut facts = Vec::new();
    for stride in [1, 2] {
        let moving: BTreeSet<_> = crowd.iter().step_by(stride).map(|pair| pair.0).collect();
        for round in 0..10 {
            let expected = moving.len()
                + views
                    .values()
                    .map(|view| view.intersection(&moving).count())
                    .sum::<usize>();
            let mut announcements = 0;
            let start = Instant::now();
            for &(player, from) in crowd.iter().step_by(stride) {
                world.walk(player, path(from, [East], East), now, &mut facts);
                announcements += facts.len();
                facts.clear();
            }
            let walk = start.elapsed();
            now += STEP;
            let start = Instant::now();
            world.advance(now, &mut NoRolls, &mut facts);
            let advance = start.elapsed();
            println!(
                "{mode:?} movers={} round={round} walk={walk:?} announcements={announcements} \
                     advance={advance:?} changes={}",
                crowd.len() / stride,
                facts.len()
            );
            assert_eq!(announcements, expected);
            if stride == 1 && mode == VisibilityUpdate::Simultaneous {
                assert!(facts.is_empty(), "relative positions did not change");
            }
            check_crowd(&world, &mut views, &mut facts);

            for &(player, _) in crowd.iter().step_by(stride) {
                start_walk(&mut world, player, West, now);
            }
            now += STEP;
            world.advance(now, &mut NoRolls, &mut facts);
            check_crowd(&world, &mut views, &mut facts);
        }
    }
}

fn check_crowd(world: &World, views: &mut PlayerViews, facts: &mut Vec<Fact>) {
    for fact in facts.drain(..) {
        apply_visibility_fact(views, fact);
    }
    for (&player, view) in views.iter() {
        // Even at a corner the nearest eight columns and ten rows include 79 other players.
        assert_eq!(view.len(), 75);
        let Some((_, cell)) = world.where_is(player) else {
            panic!("crowd member disappeared");
        };
        let actual = world.sightings(player);
        assert!(actual.iter().map(|s| s.player).eq(view.iter().copied()));
        assert!(
            actual
                .iter()
                .all(|s| s.player != player && cell.x.abs_diff(s.cell.x) <= 15 && cell.y.abs_diff(s.cell.y) <= 15)
        );
    }
}

#[test]
fn stationary_npc_enters_and_leaves_a_players_view() {
    let mut world = world(2, &[]);
    let npc = game::Npc {
        key: "merchant".into(),
        kind: game::NpcKind::Shop("shop".into()),
        map: MAP,
        cell: cell(12, 10),
        facing: East,
        class: 251,
        interaction_range: 5,
    };
    assert!(world.set_npcs(vec![npc]));
    let mut facts = Vec::new();
    let player = world.enter(arrival("Tester", cell(10, 10)), &mut facts).unwrap();
    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::NpcsAppeared { to, npcs } if *to == player && npcs == &[1]))
    );
    facts.clear();
    world.walk(player, path(cell(10, 10), [West], West), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::NpcsDisappeared { to, keys } if *to == player && keys == &[1]))
    );
}

#[test]
fn walking_out_of_npc_interaction_range_reports_the_loss() {
    let mut world = world(15, &[]);
    let npc = game::Npc {
        key: "merchant".into(),
        kind: game::NpcKind::Shop("shop".into()),
        map: MAP,
        cell: cell(10, 10),
        facing: East,
        class: 251,
        interaction_range: 5,
    };
    assert!(world.set_npcs(vec![npc]));
    let player = enter(&mut world, "Tester", cell(15, 10));
    let mut facts = Vec::new();
    world.walk(player, path(cell(15, 10), [East], East), Duration::ZERO, &mut facts);
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(
        facts
            .iter()
            .any(|fact| matches!(fact, Fact::NpcRangeLost { to, keys } if *to == player && keys == &[1]))
    );
}

#[test]
fn a_death_drop_is_reserved_on_its_own_map_wherever_the_player_is_by_then() {
    let mut world = world(3, &[]);
    let gone = enter(&mut world, "Gone", cell(10, 10));
    let witness = enter(&mut world, "Witness", cell(10, 10));
    world.leave(gone, &mut Vec::new());
    assert!(world.reserve_ground_drop_on(MapNumber(200), 42, cell(11, 10)).is_none());
    let drop = world.reserve_ground_drop_on(MAP, 42, cell(11, 10)).unwrap();
    let mut facts = Vec::new();
    assert!(world.confirm_ground_drop(drop, &mut facts));
    assert!(facts.iter().any(
        |fact| matches!(fact, Fact::GroundAppeared { to, items, new: true } if *to == witness && items[0].key == drop.key)
    ));
}

#[test]
fn an_arriving_player_never_sees_a_hidden_player() {
    let mut world = world(3, &[]);
    let hidden = enter(&mut world, "Hidden", cell(10, 10));
    world.set_hidden(hidden, true, &mut Vec::new());
    let mut facts = Vec::new();
    let newcomer = world.enter(arrival("Newcomer", cell(11, 10)), &mut facts).unwrap();

    assert_eq!(
        facts,
        [Fact::Appeared {
            to: hidden,
            who: vec![sighting(newcomer, "Newcomer", cell(11, 10))],
        }]
    );
}

#[test]
fn hiding_and_unhiding_update_every_holder_without_resetting_the_staff_view() {
    let mut world = world(3, &[]);
    let hidden = enter(&mut world, "Hidden", cell(10, 10));
    let first = enter(&mut world, "First", cell(11, 10));
    let second = enter(&mut world, "Second", cell(10, 11));
    let mut facts = Vec::new();
    world.set_hidden(hidden, true, &mut facts);
    assert_eq!(
        facts,
        [
            Fact::Disappeared {
                to: first,
                who: vec![hidden]
            },
            Fact::Disappeared {
                to: second,
                who: vec![hidden]
            },
        ]
    );

    facts.clear();
    world.set_hidden(hidden, false, &mut facts);
    assert_eq!(
        facts,
        [
            Fact::Appeared {
                to: first,
                who: vec![sighting(hidden, "Hidden", cell(10, 10))]
            },
            Fact::Appeared {
                to: second,
                who: vec![sighting(hidden, "Hidden", cell(10, 10))]
            },
        ]
    );
}

#[test]
fn a_disconnected_player_stays_hidden_until_leaving_the_world() {
    let mut world = world(3, &[]);
    let at = cell(10, 10);
    let hidden = enter(&mut world, "Hidden", at);
    world.set_hidden(hidden, true, &mut Vec::new());
    world.set_connected(hidden, false);
    let observer = enter(&mut world, "Observer", at);

    assert!(world.sightings(observer).is_empty());
    world.set_connected(hidden, true);
    assert!(world.sightings(observer).is_empty());

    world.leave(hidden, &mut Vec::new());
    let returned = enter(&mut world, "Hidden", at);
    assert_eq!(world.sightings(observer), [sighting(returned, "Hidden", at)]);
}

mod hit_rules;

#[test]
fn a_walk_cannot_claim_a_step_before_it_is_due_by_reporting_a_new_origin() {
    let from = cell(10, 10);
    let mut world = world(5, &[]);
    let walker = enter(&mut world, "Walker", from);
    let observer = enter(&mut world, "Observer", cell(9, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(from, [East; 2], East), Duration::ZERO, &mut facts);

    facts.clear();
    world.walk(walker, path(cell(11, 10), [East], East), STEP / 2, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, from)));
    assert_eq!(
        facts,
        [
            Fact::WalkRefused {
                player: walker,
                at: from
            },
            Fact::Walking {
                to: observer,
                who: walker,
                target: from,
                facing: East
            },
        ]
    );

    facts.clear();
    world.walk(walker, path(cell(11, 10), [East], East), STEP, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
    facts.clear();
    world.walk(walker, path(cell(12, 10), [East], East), STEP + STEP / 2, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
    assert!(facts.contains(&Fact::WalkRefused {
        player: walker,
        at: cell(11, 10)
    }));
}

fn jogging() -> (World, PlayerId) {
    let mut world = world(8, &[]);
    world.set_walk_arrival_margin(Duration::from_millis(3));
    let walker = enter(&mut world, "Walker", cell(10, 10));
    (world, walker)
}

#[test]
fn early_reroutes_keep_the_step_that_the_client_already_predicted() {
    let early = Duration::from_millis(2);
    for (heading, predicted) in [(East, cell(11, 10)), (SouthEast, cell(11, 11))] {
        let (mut world, walker) = jogging();
        let mut facts = Vec::new();
        world.walk(
            walker,
            path(cell(10, 10), [heading; 2], heading),
            Duration::ZERO,
            &mut facts,
        );

        for (turn, received) in [(South, STEP - early), (North, STEP - early / 2)] {
            world.walk_received(walker, path(predicted, [turn], turn), (received, received), &mut facts);
            assert_eq!(world.where_is(walker), Some((MAP, cell(10, 10))));
        }
        world.advance(STEP, &mut NoRolls, &mut facts);
        assert_eq!(world.where_is(walker), Some((MAP, predicted)));
        assert_eq!(world.walk_refusals(walker), 0);
        world.advance(STEP * 2, &mut NoRolls, &mut facts);
        assert_eq!(world.where_is(walker), Some((MAP, cell(predicted.x, predicted.y - 1))));
    }
}

#[test]
fn a_recent_origin_behind_the_walker_is_rebased_without_rewinding() {
    let variation = Duration::from_millis(2);
    for (heading, current, received) in [
        (East, cell(11, 10), STEP - variation),
        (SouthEast, cell(11, 11), STEP + variation / 2),
    ] {
        let (mut world, walker) = jogging();
        let mut facts = Vec::new();
        world.walk(
            walker,
            path(cell(10, 10), [heading; 2], heading),
            Duration::ZERO,
            &mut facts,
        );

        let turn = STEP + variation;
        world.walk_received(walker, path(cell(10, 10), [North], North), (received, turn), &mut facts);
        assert_eq!(world.where_is(walker), Some((MAP, current)));
        assert_eq!(world.walk_refusals(walker), 0);
        world.advance(turn + STEP, &mut NoRolls, &mut facts);
        assert_eq!(world.where_is(walker), Some((MAP, cell(current.x, current.y - 1))));
    }
}

#[test]
fn arrival_time_still_rejects_a_premature_origin_on_a_later_turn() {
    let (mut world, walker) = jogging();
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East; 2], East), Duration::ZERO, &mut facts);

    let turn = STEP + Duration::from_millis(2);
    world.walk_received(walker, path(cell(11, 10), [North], North), (STEP / 2, turn), &mut facts);
    assert!(facts.contains(&Fact::WalkRefused {
        player: walker,
        at: cell(11, 10)
    }));
    assert_eq!(world.walk_refusals(walker), 1);
    world.advance(turn + STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
}

#[test]
fn a_timely_predicted_origin_survives_a_queue_delay_past_its_step() {
    let (mut world, walker) = jogging();
    let mut facts = Vec::new();
    world.walk(
        walker,
        path(cell(10, 10), [SouthEast; 2], SouthEast),
        Duration::ZERO,
        &mut facts,
    );

    let turn = STEP + Duration::from_millis(5);
    world.walk_received(
        walker,
        path(cell(11, 11), [North], North),
        (STEP - Duration::from_millis(2), turn),
        &mut facts,
    );
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 11))));
    assert_eq!(world.walk_refusals(walker), 0);
    world.advance(turn + STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
}

fn reroute_world(view_cells: u8, walls: &[(Cell, u8)]) -> (World, PlayerId) {
    let mut map = rules(view_cells, walls);
    map.start_tolerance_cells = 1;
    let mut world = World::new(
        BTreeMap::from([(MAP, map)]),
        hit_rules::REPACK,
        engagement_rules::engagement_rules(),
    );
    world.set_walk_arrival_margin(Duration::from_millis(3));
    let walker = enter(&mut world, "Walker", cell(10, 10));
    (world, walker)
}

#[test]
fn rerouting_from_a_recent_cell_ignores_a_wall_on_the_discarded_route() {
    let (mut world, walker) = reroute_world(8, &[(cell(10, 9), 4)]);
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East], East), Duration::ZERO, &mut facts);
    world.walk(walker, path(cell(10, 10), [North], North), STEP, &mut facts);

    assert_eq!(world.walk_refusals(walker), 0);
    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 9))));
}

#[test]
fn rerouting_from_a_recent_cell_refuses_a_wall_on_the_effective_route() {
    let (mut world, walker) = reroute_world(8, &[(cell(11, 9), 4)]);
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East], East), Duration::ZERO, &mut facts);
    world.walk(walker, path(cell(10, 10), [North], North), STEP, &mut facts);

    assert!(facts.contains(&Fact::WalkRefused {
        player: walker,
        at: cell(11, 10),
    }));
    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
}

#[test]
fn a_predicted_diagonal_step_is_kept_with_a_one_cell_origin_tolerance() {
    let (mut world, walker) = reroute_world(8, &[]);
    let mut facts = Vec::new();
    world.walk(
        walker,
        path(cell(10, 10), [SouthEast], SouthEast),
        Duration::ZERO,
        &mut facts,
    );
    world.walk(
        walker,
        path(cell(11, 11), [North], North),
        STEP - Duration::from_millis(2),
        &mut facts,
    );

    assert_eq!(world.walk_refusals(walker), 0);
    world.advance(STEP, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 11))));
    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 10))));
}

#[test]
fn a_recent_origin_does_not_repeat_the_step_already_walked() {
    let (mut world, walker) = reroute_world(8, &[]);
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East], East), Duration::ZERO, &mut facts);
    world.walk(walker, path(cell(10, 10), [East, North], West), STEP, &mut facts);

    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 9))));
    assert_eq!(world.facing(walker), Some(West));
    world.advance(STEP * 3, &mut NoRolls, &mut facts);
    assert_eq!(world.where_is(walker), Some((MAP, cell(11, 9))));
}

#[test]
fn a_new_observer_sees_the_heading_of_the_preserved_intermediate_step() {
    let (mut world, walker) = reroute_world(1, &[]);
    let observer = enter(&mut world, "Observer", cell(12, 10));
    let mut facts = Vec::new();
    world.walk(walker, path(cell(10, 10), [East], South), Duration::ZERO, &mut facts);
    world.walk(
        walker,
        path(cell(11, 10), [North], West),
        STEP - Duration::from_millis(2),
        &mut facts,
    );

    world.advance(STEP, &mut NoRolls, &mut facts);
    assert!(facts.contains(&Fact::Appeared {
        to: observer,
        who: vec![Sighting {
            facing: East,
            target: cell(11, 9),
            ..sighting(walker, "Walker", cell(11, 10))
        }],
    }));
    world.advance(STEP * 2, &mut NoRolls, &mut facts);
    assert_eq!(world.facing(walker), Some(West));
}

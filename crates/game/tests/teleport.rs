//! The jump of a character within its map, as players see it.

use std::collections::BTreeMap;
use std::time::Duration;

use game::{
    Arrival, Cell, ClassKey, Direction, Fact, MapNumber, MapRules, Path, PlayerId, Sighting, TeleportOrder,
    TeleportRefusal, Terrain, World,
};

const MAP: MapNumber = MapNumber(0);
const REACH: u8 = 8;
const START: Cell = cell(100, 100);

const fn cell(x: u8, y: u8) -> Cell {
    Cell { x, y }
}

fn world(attributes: &[(Cell, u8)]) -> World {
    let Ok(mut cells): Result<Box<[u8; 65_536]>, _> = vec![0; 65_536].into_boxed_slice().try_into() else {
        panic!("terrain must have 65,536 cells");
    };
    for &(cell, attribute) in attributes {
        cells[usize::from(cell.y) * 256 + usize::from(cell.x)] = attribute;
    }
    let rules = MapRules {
        terrain: Terrain::new(cells),
        view_cells: 10,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    World::new(BTreeMap::from([(MAP, rules)]))
}

fn enter(world: &mut World, name: &str, at: Cell) -> PlayerId {
    let arrival = Arrival {
        name: name.into(),
        class: ClassKey("dark_wizard".into()),
        map: MAP,
        cell: at,
        facing: Direction::South,
    };
    match world.enter(arrival, &mut Vec::new()) {
        Ok(player) => player,
        Err(error) => panic!("could not place {name} at {at:?}: {error}"),
    }
}

fn sighting(player: PlayerId, name: &str, at: Cell) -> Sighting {
    Sighting {
        player,
        name: name.into(),
        class: ClassKey("dark_wizard".into()),
        cell: at,
        target: at,
        facing: Direction::South,
    }
}

fn to(at: Cell) -> TeleportOrder {
    TeleportOrder {
        to: at,
        reach: REACH,
        skill_known: true,
    }
}

fn assert_refused(world: &mut World, player: PlayerId, order: TeleportOrder, refusal: TeleportRefusal) {
    let before = world.where_is(player);
    let mut facts = Vec::new();
    assert_eq!(world.teleport(player, order, &mut facts), Err(refusal));
    assert_eq!(world.where_is(player), before);
    assert_eq!(facts, []);
}

#[test]
fn a_teleport_moves_up_to_eight_cells_along_each_axis() {
    for destination in [cell(108, 100), cell(100, 92), cell(92, 108), cell(108, 108)] {
        let mut world = world(&[]);
        let wizard = enter(&mut world, "wizard", START);

        assert_eq!(world.teleport(wizard, to(destination), &mut Vec::new()), Ok(()));

        assert_eq!(world.where_is(wizard), Some((MAP, destination)));
    }
}

#[test]
fn a_teleport_nine_cells_away_is_refused() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);

    for destination in [cell(109, 100), cell(100, 91)] {
        assert_refused(&mut world, wizard, to(destination), TeleportRefusal::OutOfReach);
    }
}

#[test]
fn a_teleport_needs_a_cell_without_any_attribute() {
    let destination = cell(104, 100);
    for attribute in [0x01, 0x02, 0x04, 0x08] {
        let mut world = world(&[(destination, attribute)]);
        let wizard = enter(&mut world, "wizard", START);

        assert_refused(&mut world, wizard, to(destination), TeleportRefusal::ClosedCell);
    }
}

#[test]
fn a_teleport_out_of_a_safe_zone_is_refused() {
    let mut world = world(&[(START, 0x01)]);
    let wizard = enter(&mut world, "wizard", START);

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::FromSafeZone);
}

#[test]
fn a_dead_character_does_not_teleport() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    world.set_fallen(wizard, true);

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::Dead);
}

#[test]
fn a_character_without_the_skill_does_not_teleport() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let order = TeleportOrder {
        skill_known: false,
        ..to(cell(104, 100))
    };

    assert_refused(&mut world, wizard, order, TeleportRefusal::UnknownSkill);
}

#[test]
fn a_character_who_left_does_not_teleport() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    world.leave(wizard, &mut Vec::new());

    assert_refused(&mut world, wizard, to(cell(104, 100)), TeleportRefusal::UnknownPlayer);
}

#[test]
fn a_teleport_keeps_the_view() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let kept = enter(&mut world, "kept", cell(103, 100));
    let lost = enter(&mut world, "lost", cell(90, 100));
    let found = enter(&mut world, "found", cell(118, 100));
    let destination = cell(108, 100);
    let mut facts = Vec::new();

    assert_eq!(world.teleport(wizard, to(destination), &mut facts), Ok(()));

    let arrived = sighting(wizard, "wizard", destination);
    let expected = [
        Fact::Disappeared {
            to: lost,
            who: vec![wizard],
        },
        Fact::Disappeared {
            to: wizard,
            who: vec![lost],
        },
        Fact::Appeared {
            to: found,
            who: vec![arrived.clone()],
        },
        Fact::Appeared {
            to: wizard,
            who: vec![sighting(found, "found", cell(118, 100))],
        },
        Fact::Appeared {
            to: kept,
            who: vec![arrived],
        },
    ];
    assert_eq!(facts.len(), expected.len(), "{facts:?}");
    for fact in expected {
        assert!(facts.contains(&fact), "missing {fact:?} in {facts:?}");
    }
}

#[test]
fn a_teleport_drops_the_walk_in_progress() {
    let mut world = world(&[]);
    let wizard = enter(&mut world, "wizard", START);
    let path = Path {
        from: START,
        steps: vec![Direction::South; 3],
        facing: Direction::South,
    };
    world.walk(wizard, path, Duration::ZERO, &mut Vec::new());

    assert_eq!(world.teleport(wizard, to(cell(104, 100)), &mut Vec::new()), Ok(()));

    assert!(!world.is_walking(wizard));
}

//! Where a wandering monster may head and the route it takes there.

use game::{Cell, Direction, Emotion, Terrain, accepts_destination, path};

const SAFE: u8 = 0x01;
const OCCUPIED: u8 = 0x02;
const WALL: u8 = 0x04;
const WATER: u8 = 0x08;
const LIMITS: path::Limits = path::Limits { nodes: 14, retreats: 9 };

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

/// Every cell the route visits, starting cell included.
fn nodes(terrain: &Terrain, from: Cell, to: Cell) -> Option<Vec<Cell>> {
    nodes_within(terrain, from, to, LIMITS)
}

fn nodes_within(terrain: &Terrain, from: Cell, to: Cell, limits: path::Limits) -> Option<Vec<Cell>> {
    let route = path::walk(terrain, from, to, limits)?;
    let mut at = route.from;
    let mut cells = vec![at];
    for direction in route.steps {
        let (x, y) = match direction {
            Direction::NorthWest => (-1, -1),
            Direction::North => (0, -1),
            Direction::NorthEast => (1, -1),
            Direction::East => (1, 0),
            Direction::SouthEast => (1, 1),
            Direction::South => (0, 1),
            Direction::SouthWest => (-1, 1),
            Direction::West => (-1, 0),
        };
        at = cell(at.x.wrapping_add_signed(x), at.y.wrapping_add_signed(y));
        cells.push(at);
    }
    Some(cells)
}

fn row(y: u8, columns: std::ops::RangeInclusive<u8>) -> Vec<Cell> {
    columns.map(|x| cell(x, y)).collect()
}

#[test]
fn a_straight_corridor_takes_thirteen_steps() {
    let route = nodes(&terrain(&[]), cell(10, 10), cell(23, 10));

    assert_eq!(route, Some(row(10, 10..=23)));
}

#[test]
fn a_fourteenth_step_gives_no_route_even_onto_the_destination() {
    assert_eq!(nodes(&terrain(&[]), cell(10, 10), cell(24, 10)), None);
}

fn wall_at_column(x: u8) -> Vec<(Cell, u8)> {
    (0..=255).map(|y| (cell(x, y), WALL)).collect()
}

#[test]
fn a_wall_with_no_detour_leaves_the_route_up_to_it() {
    let route = nodes(&terrain(&wall_at_column(13)), cell(10, 10), cell(20, 10));

    assert_eq!(route, Some(row(10, 10..=12)));
}

#[test]
fn a_walker_blocked_where_it_stands_has_no_route() {
    assert_eq!(nodes(&terrain(&wall_at_column(11)), cell(10, 10), cell(20, 10)), None);
}

#[test]
fn a_walker_already_at_its_destination_has_no_route() {
    assert_eq!(nodes(&terrain(&[]), cell(10, 10), cell(10, 10)), None);
}

/// Rows 10 and 11 between walls, with one obstacle in row 10.
fn corridor_with_an_obstacle(attribute: u8) -> Terrain {
    let mut attributes: Vec<_> = (0..=255)
        .flat_map(|x| [(cell(x, 9), WALL), (cell(x, 12), WALL)])
        .collect();
    attributes.push((cell(12, 10), attribute));
    terrain(&attributes)
}

#[test]
fn a_walker_goes_round_fixed_obstacles_through_the_only_detour() {
    let detour = vec![cell(10, 10), cell(11, 10), cell(12, 11), cell(13, 11), cell(14, 10)];

    for attribute in [OCCUPIED, WALL, WATER] {
        let route = nodes(&corridor_with_an_obstacle(attribute), cell(10, 10), cell(14, 10));

        assert_eq!(route.as_ref(), Some(&detour), "attribute {attribute:#04x}");
    }
}

#[test]
fn a_walker_crosses_a_safe_cell_on_its_way() {
    let route = nodes(&corridor_with_an_obstacle(SAFE), cell(10, 10), cell(14, 10));

    assert_eq!(route, Some(row(10, 10..=14)));
}

#[test]
fn a_route_faces_the_way_its_last_step_goes() {
    let route = path::walk(&corridor_with_an_obstacle(WALL), cell(10, 10), cell(14, 10), LIMITS);

    assert_eq!(route.map(|route| route.facing), Some(Direction::NorthEast));
}

fn allows(terrain: &Terrain, distance: u8, to: Cell, emotion: Emotion) -> bool {
    accepts_destination(terrain, cell(180, 127), distance, to, emotion)
}

#[test]
fn a_calm_monster_keeps_within_the_truncated_distance_of_its_birthplace() {
    let open = terrain(&[]);

    assert!(allows(&open, 5, cell(185, 129), Emotion::Calm));
    assert!(!allows(&open, 5, cell(186, 127), Emotion::Calm));
}

#[test]
fn a_spawn_without_distance_admits_no_calm_destination() {
    let open = terrain(&[]);

    assert!(!allows(&open, 0, cell(180, 127), Emotion::Calm));
    assert!(!allows(&open, 0, cell(181, 127), Emotion::Calm));
}

#[test]
fn a_provoked_monster_ignores_its_distance_but_not_the_terrain() {
    let marked = terrain(&[(cell(190, 127), WALL)]);

    assert!(allows(&marked, 0, cell(189, 127), Emotion::Provoked));
    assert!(!allows(&marked, 0, cell(190, 127), Emotion::Provoked));
}

#[test]
fn an_ordinary_destination_needs_open_terrain() {
    for attribute in [SAFE, OCCUPIED, WALL, WATER] {
        let marked = terrain(&[(cell(181, 127), attribute)]);

        assert!(
            !allows(&marked, 5, cell(181, 127), Emotion::Calm),
            "attribute {attribute:#04x}"
        );
    }
}

#[test]
fn a_walker_heads_for_the_cell_closest_to_the_destination_at_every_step() {
    let route = nodes(&terrain(&[]), cell(10, 10), cell(20, 11));

    let mut expected = vec![cell(10, 10)];
    expected.extend(row(11, 11..=20));
    assert_eq!(route, Some(expected));
}

/// Walls at these offsets from (10,10), inside a closed 12 by 8 room.
fn room(walls: &[(u8, u8)]) -> Terrain {
    let border = (9..=22)
        .flat_map(|x| [cell(x, 9), cell(x, 18)])
        .chain((9..=18).flat_map(|y| [cell(9, y), cell(22, y)]));
    let inside = walls.iter().map(|&(x, y)| cell(10 + x, 10 + y));
    terrain(&border.chain(inside).map(|at| (at, WALL)).collect::<Vec<_>>())
}

#[test]
fn a_walker_may_wander_as_far_as_the_limit_before_backing_out() {
    let maze = room(&[
        (7, 0),
        (10, 0),
        (11, 1),
        (8, 2),
        (0, 3),
        (5, 3),
        (8, 3),
        (0, 4),
        (0, 5),
        (6, 5),
        (0, 6),
        (6, 7),
    ]);

    let route = nodes(&maze, cell(20, 16), cell(15, 17));

    assert_eq!(
        route,
        Some(vec![
            cell(20, 16),
            cell(19, 17),
            cell(18, 17),
            cell(17, 17),
            cell(16, 16),
            cell(15, 16),
            cell(15, 17),
        ])
    );
}

#[test]
fn a_search_allowed_no_step_back_stops_where_it_first_gets_stuck() {
    let border = (9..=16)
        .flat_map(|x| [cell(x, 9), cell(x, 15)])
        .chain((9..=15).flat_map(|y| [cell(9, y), cell(16, y)]));
    let walls: Vec<_> = border
        .chain([cell(11, 12), cell(13, 12)])
        .map(|at| (at, WALL))
        .collect();
    let limits = path::Limits { retreats: 0, ..LIMITS };
    let end = |limits| nodes_within(&terrain(&walls), cell(13, 14), cell(11, 11), limits)?.pop();

    assert_eq!(end(LIMITS), Some(cell(11, 11)));
    assert_eq!(end(limits), Some(cell(12, 13)));
}

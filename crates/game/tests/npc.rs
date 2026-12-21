use game::{Cell, Direction, MapNumber, Npc, NpcKind};

#[test]
fn interaction_range_is_square_inclusive_and_map_specific() {
    let npc = Npc {
        key: "shop".into(),
        kind: NpcKind::Shop("weapons".into()),
        map: MapNumber(0),
        cell: Cell { x: 100, y: 100 },
        facing: Direction::East,
        class: 251,
        interaction_range: 5,
    };
    assert!(npc.reachable(MapNumber(0), Cell { x: 105, y: 95 }));
    assert!(!npc.reachable(MapNumber(0), Cell { x: 106, y: 100 }));
    assert!(!npc.reachable(MapNumber(3), Cell { x: 100, y: 100 }));
}

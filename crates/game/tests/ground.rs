use game::{Cell, GroundIndex};

#[test]
fn reservations_hide_unconfirmed_drops_and_serialize_pickups() {
    let mut ground = GroundIndex::new(2).unwrap();
    let cell = Cell { x: 10, y: 20 };
    let (first, first_drop) = ground.reserve_drop("first", cell).unwrap();
    let (second, second_drop) = ground.reserve_drop("second", cell).unwrap();
    assert!(ground.reserve_drop("third", cell).is_none());
    assert!(ground.visible(cell, 0).is_empty());
    assert!(ground.confirm_drop(first, first_drop, &"first"));
    assert!(ground.confirm_drop(second, second_drop, &"second"));
    assert_eq!(ground.visible(cell, 0).len(), 2);
    let (_, _, pickup) = ground.reserve_pickup(first).unwrap();
    assert!(ground.reserve_pickup(first).is_none());
    assert!(!ground.finish_pickup(first, pickup, &"second", true));
    assert!(ground.finish_pickup(first, pickup, &"first", true));
}

#[test]
fn late_results_do_not_change_a_reused_key_or_a_later_attempt() {
    let mut ground = GroundIndex::new(1).unwrap();
    let cell = Cell { x: 10, y: 20 };
    let (first, first_drop) = ground.reserve_drop("first", cell).unwrap();
    assert!(ground.confirm_drop(first, first_drop, &"first"));
    let (_, _, pickup) = ground.reserve_pickup(first).unwrap();
    assert!(ground.finish_pickup(first, pickup, &"first", true));
    let (replacement, replacement_drop) = ground.reserve_drop("first", cell).unwrap();
    assert_eq!(replacement, first);
    assert!(!ground.confirm_drop(replacement, first_drop, &"first"));
    assert!(ground.confirm_drop(replacement, replacement_drop, &"first"));
    let (_, _, later_pickup) = ground.reserve_pickup(replacement).unwrap();
    assert!(!ground.finish_pickup(replacement, pickup, &"first", true));
    assert!(ground.finish_pickup(replacement, later_pickup, &"first", true));
}

#[test]
fn rejected_pickup_keeps_the_item_and_releases_its_key() {
    let mut ground = GroundIndex::new(1).unwrap();
    let cell = Cell { x: 0, y: 255 };
    let (key, drop) = ground.reserve_drop(42, cell).unwrap();
    assert!(ground.confirm_drop(key, drop, &42));
    let (_, _, pickup) = ground.reserve_pickup(key).unwrap();
    assert!(ground.finish_pickup(key, pickup, &42, false));
    let (_, _, next) = ground.reserve_pickup(key).unwrap();
    assert!(!ground.finish_pickup(key, pickup, &42, true));
    assert!(ground.finish_pickup(key, next, &42, true));
}

#[test]
fn sightings_are_limited_to_the_inclusive_square() {
    let mut ground = GroundIndex::new(4).unwrap();
    for (id, x, y) in [(1, 8, 8), (2, 12, 12), (3, 13, 10), (4, 10, 13)] {
        let (key, drop) = ground.reserve_drop(id, Cell { x, y }).unwrap();
        assert!(ground.confirm_drop(key, drop, &id));
    }
    let visible = ground.visible(Cell { x: 10, y: 10 }, 2);
    assert_eq!(visible.into_iter().map(|(_, _, id)| *id).collect::<Vec<_>>(), [1, 2]);
    assert!(GroundIndex::<u8>::new(1001).is_none());
}

#[test]
fn a_released_key_is_not_reused_until_the_cursor_wraps() {
    let mut ground = GroundIndex::new(3).unwrap();
    let cell = Cell { x: 1, y: 1 };
    let (first, ticket) = ground.reserve_drop(1, cell).unwrap();
    assert!(ground.cancel_drop(first, ticket, &1));
    let (second, ticket) = ground.reserve_drop(2, cell).unwrap();
    assert_eq!(second, 1);
    assert!(ground.cancel_drop(second, ticket, &2));
    let (third, ticket) = ground.reserve_drop(3, cell).unwrap();
    assert_eq!(third, 2);
    assert!(ground.cancel_drop(third, ticket, &3));
    assert_eq!(ground.reserve_drop(4, cell).unwrap().0, first);
}

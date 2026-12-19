use game::{CharacterSlot, Grid, Inventory, InventoryError, Position, Size};

const ONE: Size = Size { width: 1, height: 1 };

#[test]
fn character_slots_separate_equipment_and_backpack() {
    assert_eq!(CharacterSlot::from_index(0), Some(CharacterSlot::Equipment(0)));
    assert_eq!(CharacterSlot::from_index(11), Some(CharacterSlot::Equipment(11)));
    assert_eq!(CharacterSlot::from_index(12), Some(CharacterSlot::Backpack(0)));
    assert_eq!(CharacterSlot::from_index(75), Some(CharacterSlot::Backpack(63)));
    assert_eq!(CharacterSlot::from_index(76), None);
}

#[test]
fn board_geometries_and_last_cells_are_valid() {
    for (grid, index, last) in [
        (Grid::backpack(), 63, Position { x: 7, y: 7 }),
        (Grid::vault(), 119, Position { x: 7, y: 14 }),
        (Grid::offer(), 31, Position { x: 7, y: 3 }),
    ] {
        assert_eq!(grid.position(index), Ok(last));
        assert_eq!(grid.position(index + 1), Err(InventoryError::OutOfBounds));
        let mut inventory = Inventory::new(grid);
        inventory.place(1, last, ONE).unwrap();
        assert_eq!(inventory.len(), 1);
    }
}

#[test]
fn backpack_edges_and_zero_dimensions_are_checked() {
    let mut inventory = Inventory::new(Grid::backpack());
    let tall = Size { width: 1, height: 2 };
    inventory.place(1, Position { x: 3, y: 7 }, tall).unwrap_err();
    inventory
        .place(2, Position { x: 0, y: 0 }, Size { width: 0, height: 1 })
        .unwrap_err();
    inventory
        .place(3, Position { x: 0, y: 0 }, Size { width: 1, height: 0 })
        .unwrap_err();
    inventory.place(4, Position { x: 8, y: 0 }, ONE).unwrap_err();
}

#[test]
fn edge_67_is_valid_but_68_and_row_crossing_19_are_not() {
    let mut inventory = Inventory::new(Grid::backpack());
    let slot = |index| {
        let Some(CharacterSlot::Backpack(offset)) = CharacterSlot::from_index(index) else {
            panic!("expected a backpack slot");
        };
        Grid::backpack().position(offset).unwrap()
    };
    let tall = Size { width: 1, height: 2 };
    inventory.place(1, slot(67), tall).unwrap();
    assert_eq!(inventory.get(1).unwrap().0, Position { x: 7, y: 6 });
    assert_eq!(inventory.place(2, slot(75), ONE), Err(InventoryError::Overlap));
    assert_eq!(inventory.place(2, slot(68), tall), Err(InventoryError::OutOfBounds));
    assert_eq!(
        inventory.place(2, slot(19), Size { width: 2, height: 1 }),
        Err(InventoryError::OutOfBounds)
    );
    assert_eq!(
        inventory.place(3, Position { x: 3, y: 2 }, Size { width: 2, height: 1 }),
        Ok(())
    );
}

#[test]
fn rejected_moves_preserve_both_items_and_count() {
    let mut inventory = Inventory::new(Grid::backpack());
    inventory
        .place(1, Position { x: 0, y: 0 }, Size { width: 2, height: 1 })
        .unwrap();
    inventory.place(2, Position { x: 4, y: 0 }, ONE).unwrap();
    assert_eq!(
        inventory.move_to(1, Position { x: 4, y: 0 }),
        Err(InventoryError::Overlap)
    );
    assert_eq!(inventory.get(1).unwrap().0, Position { x: 0, y: 0 });
    assert_eq!(inventory.get(2).unwrap().0, Position { x: 4, y: 0 });
    assert_eq!(inventory.len(), 2);
}

#[test]
fn self_overlap_move_and_swap_are_atomic() {
    let mut inventory = Inventory::new(Grid::backpack());
    inventory
        .place(1, Position { x: 0, y: 0 }, Size { width: 2, height: 1 })
        .unwrap();
    inventory.place(2, Position { x: 3, y: 0 }, ONE).unwrap();
    inventory.move_to(1, Position { x: 1, y: 0 }).unwrap();
    assert_eq!(inventory.get(1).unwrap().0, Position { x: 1, y: 0 });
    inventory.swap(1, 2).unwrap();
    assert_eq!(inventory.get(1).unwrap().0, Position { x: 3, y: 0 });
    assert_eq!(inventory.get(2).unwrap().0, Position { x: 1, y: 0 });
    assert_eq!(inventory.len(), 2);
}

#[test]
fn reconstruction_rejects_overlap_and_is_order_independent() {
    let rows = [
        (1, Position { x: 0, y: 0 }, Size { width: 2, height: 1 }),
        (2, Position { x: 1, y: 0 }, ONE),
    ];
    assert_eq!(
        Inventory::from_rows(Grid::backpack(), rows).unwrap_err(),
        InventoryError::Overlap
    );
    let a = Inventory::from_rows(
        Grid::backpack(),
        [(1, Position { x: 0, y: 0 }, ONE), (2, Position { x: 2, y: 0 }, ONE)],
    )
    .unwrap();
    let b = Inventory::from_rows(
        Grid::backpack(),
        [(2, Position { x: 2, y: 0 }, ONE), (1, Position { x: 0, y: 0 }, ONE)],
    )
    .unwrap();
    assert_eq!(a.get(1), b.get(1));
}

#[test]
fn remove_returns_identity_rectangle() {
    let mut inventory = Inventory::new(Grid::vault());
    inventory.place(9, Position { x: 1, y: 1 }, ONE).unwrap();
    assert_eq!(inventory.remove(9), Ok((Position { x: 1, y: 1 }, ONE)));
    assert!(inventory.is_empty());
}

#[test]
fn one_item_cannot_appear_at_two_locations() {
    let first = (1, Position { x: 0, y: 0 }, ONE);
    let second = (1, Position { x: 7, y: 7 }, ONE);
    for rows in [[first, second], [second, first]] {
        assert!(Inventory::from_rows(Grid::backpack(), rows).is_err());
    }
}

#[test]
fn a_rejected_exchange_preserves_both_items_even_when_only_the_second_one_fails() {
    let mut inventory = Inventory::new(Grid::backpack());
    let edge = Position { x: 7, y: 0 };
    let origin = Position { x: 3, y: 1 };
    let wide = Size { width: 2, height: 1 };
    inventory.place(1, edge, ONE).unwrap();
    inventory.place(2, origin, wide).unwrap();
    assert_eq!(inventory.swap(1, 2), Err(InventoryError::OutOfBounds));
    assert_eq!(inventory.get(1), Some((edge, ONE)));
    assert_eq!(inventory.get(2), Some((origin, wide)));
    assert_eq!(inventory.len(), 2);
}

#[test]
fn a_fixed_rectangle_identifies_every_conflicting_item_before_placement() {
    let mut bag = Inventory::new(Grid::backpack());
    bag.place(12, Position { x: 0, y: 0 }, Size { width: 1, height: 2 })
        .unwrap();
    bag.place(21, Position { x: 1, y: 1 }, ONE).unwrap();
    bag.place(22, Position { x: 2, y: 1 }, ONE).unwrap();
    let mut conflicts = bag
        .overlapping(Position { x: 0, y: 1 }, Size { width: 2, height: 1 })
        .unwrap()
        .collect::<Vec<_>>();
    conflicts.sort_unstable();
    assert_eq!(conflicts, [12, 21]);
    assert!(matches!(
        bag.overlapping(Position { x: 255, y: 0 }, ONE),
        Err(InventoryError::OutOfBounds)
    ));
}

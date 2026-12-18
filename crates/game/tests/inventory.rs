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
    for (grid, last) in [
        (Grid::backpack(), Position { x: 7, y: 7 }),
        (Grid::vault(), Position { x: 7, y: 14 }),
        (Grid::offer(), Position { x: 7, y: 3 }),
    ] {
        let mut inv = Inventory::new(grid);
        inv.place(1, last, ONE).unwrap();
        assert_eq!(inv.len(), 1);
    }
}
#[test]
fn backpack_edges_and_zero_dimensions_are_checked() {
    let mut inv = Inventory::new(Grid::backpack());
    let tall = Size { width: 1, height: 2 };
    inv.place(1, Position { x: 3, y: 7 }, tall).unwrap_err();
    inv.place(2, Position { x: 0, y: 0 }, Size { width: 0, height: 1 })
        .unwrap_err();
    inv.place(3, Position { x: 0, y: 0 }, Size { width: 1, height: 0 })
        .unwrap_err();
    inv.place(4, Position { x: 8, y: 0 }, ONE).unwrap_err();
}
#[test]
fn edge_67_is_valid_but_68_and_row_crossing_19_are_not() {
    let mut inv = Inventory::new(Grid::backpack());
    inv.place(1, Position { x: 3, y: 6 }, Size { width: 1, height: 2 })
        .unwrap();
    assert_eq!(inv.get(1).unwrap().0, Position { x: 3, y: 6 });
    assert_eq!(
        inv.place(2, Position { x: 4, y: 7 }, Size { width: 1, height: 2 }),
        Err(InventoryError::OutOfBounds)
    );
    assert_eq!(
        inv.place(3, Position { x: 3, y: 2 }, Size { width: 2, height: 1 }),
        Ok(())
    );
}
#[test]
fn rejected_moves_preserve_both_items_and_count() {
    let mut inv = Inventory::new(Grid::backpack());
    inv.place(1, Position { x: 0, y: 0 }, Size { width: 2, height: 1 })
        .unwrap();
    inv.place(2, Position { x: 4, y: 0 }, ONE).unwrap();
    assert_eq!(inv.move_to(1, Position { x: 4, y: 0 }), Err(InventoryError::Overlap));
    assert_eq!(inv.get(1).unwrap().0, Position { x: 0, y: 0 });
    assert_eq!(inv.get(2).unwrap().0, Position { x: 4, y: 0 });
    assert_eq!(inv.len(), 2);
}
#[test]
fn self_overlap_move_and_swap_are_atomic() {
    let mut inv = Inventory::new(Grid::backpack());
    inv.place(1, Position { x: 0, y: 0 }, Size { width: 2, height: 1 })
        .unwrap();
    inv.place(2, Position { x: 3, y: 0 }, ONE).unwrap();
    inv.move_to(1, Position { x: 1, y: 0 }).unwrap();
    assert_eq!(inv.get(1).unwrap().0, Position { x: 1, y: 0 });
    inv.swap(1, 2).unwrap();
    assert_eq!(inv.get(1).unwrap().0, Position { x: 3, y: 0 });
    assert_eq!(inv.get(2).unwrap().0, Position { x: 1, y: 0 });
    assert_eq!(inv.len(), 2);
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
    let mut inv = Inventory::new(Grid::vault());
    inv.place(9, Position { x: 1, y: 1 }, ONE).unwrap();
    assert_eq!(inv.remove(9), Ok((Position { x: 1, y: 1 }, ONE)));
    assert!(inv.is_empty());
}

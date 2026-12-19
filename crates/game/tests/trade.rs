use game::trade::{OfferedItem, TradeBook, TradeError};
use game::{Position, Size};

#[test]
fn invitations_are_exclusive_and_expire_at_deadline() {
    let mut book = TradeBook::<u8, u8, &'static str>::new();
    book.invite(1, 2, 10).unwrap();
    assert_eq!(book.invite(2, 1, 10), Err(TradeError::Busy));
    assert_eq!(book.accept_invite(2, 10), Err(TradeError::Expired));
    book.invite(2, 1, 20).unwrap();
    book.decline(1).unwrap();
    book.invite(1, 2, 30).unwrap();
}

#[test]
fn edits_reset_approvals_and_handoff_happens_once() {
    let mut book = TradeBook::<u8, u8, &'static str>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 9).unwrap();
    book.confirm(1).unwrap();
    book.offer_zen(2, 10).unwrap();
    assert!(book.confirm(2).unwrap().is_none());
    let plan = book.confirm(1).unwrap().unwrap();
    assert_eq!(plan.offers[1].zen, 10);
    assert_eq!(book.confirm(2), Err(TradeError::Submitted));
    assert_eq!(book.cancel(1), Err(TradeError::Submitted));
}

#[test]
fn items_have_unique_identity_and_rectangular_footprints() {
    let mut book = TradeBook::<u8, u8, &'static str>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 0).unwrap();
    let size = Size { width: 2, height: 2 };
    book.add_item(
        1,
        OfferedItem {
            id: 7,
            state: "original",
            position: Position { x: 0, y: 0 },
            size,
        },
    )
    .unwrap();
    assert!(
        book.add_item(
            2,
            OfferedItem {
                id: 7,
                state: "other",
                position: Position { x: 0, y: 0 },
                size
            }
        )
        .is_err()
    );
    assert!(
        book.add_item(
            1,
            OfferedItem {
                id: 8,
                state: "other",
                position: Position { x: 1, y: 1 },
                size
            }
        )
        .is_err()
    );
    assert!(book.move_item(1, 7, Position { x: 7, y: 3 }).is_err());
    book.confirm(2).unwrap();
    book.move_item(1, 7, Position { x: 2, y: 0 }).unwrap();
    assert!(book.confirm(1).unwrap().is_none());
    let plan = book.confirm(2).unwrap().unwrap();
    assert_eq!(plan.offers[0].items[0].state, "original");
}

#[test]
fn no_op_and_rejected_edits_preserve_approval() {
    let mut book = TradeBook::<u8, u8, ()>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 0).unwrap();
    book.confirm(1).unwrap();
    book.offer_zen(2, 0).unwrap();
    assert!(book.remove_item(2, 1).is_err());
    assert!(book.confirm(2).unwrap().is_some());
}

#[test]
fn removal_clears_approval_and_cancel_releases_both_players() {
    let mut book = TradeBook::<u8, u8, ()>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 0).unwrap();
    book.add_item(
        1,
        OfferedItem {
            id: 1,
            state: (),
            position: Position { x: 0, y: 0 },
            size: Size { width: 1, height: 1 },
        },
    )
    .unwrap();
    book.confirm(2).unwrap();
    book.remove_item(1, 1).unwrap();
    assert!(book.confirm(1).unwrap().is_none());
    book.cancel(2).unwrap();
    book.invite(1, 2, 20).unwrap();
    assert_eq!(book.expire(20), vec![[1, 2]]);
    book.invite(2, 1, 30).unwrap();
}

#[test]
fn submitted_trade_stays_exclusive_until_resolved() {
    let mut book = TradeBook::<u8, u8, ()>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 0).unwrap();
    book.confirm(2).unwrap();
    let plan = book.confirm(1).unwrap().unwrap();
    assert_eq!(book.invite(2, 3, 20), Err(TradeError::Busy));
    book.finish(1, plan.id).unwrap();
    book.invite(2, 3, 20).unwrap();
}

#[test]
fn old_completion_cannot_release_a_new_submitted_trade() {
    let mut book = TradeBook::<u8, u8, ()>::new();
    book.invite(1, 2, 10).unwrap();
    book.accept_invite(2, 0).unwrap();
    book.confirm(1).unwrap();
    let old = book.confirm(2).unwrap().unwrap();
    book.finish(1, old.id).unwrap();
    book.invite(1, 2, 20).unwrap();
    book.accept_invite(2, 10).unwrap();
    book.confirm(2).unwrap();
    let current = book.confirm(1).unwrap().unwrap();
    assert_ne!(old.id, current.id);
    assert!(book.finish(1, old.id).is_err());
    assert_eq!(book.invite(1, 3, 30), Err(TradeError::Busy));
    book.finish(2, current.id).unwrap();
    book.invite(1, 3, 30).unwrap();
}

#[test]
fn replacing_an_invitation_changes_its_identity() {
    let mut book = TradeBook::<u8, u8, ()>::new();
    book.invite(1, 2, 10).unwrap();
    let first = book.trade_id(1).unwrap();
    book.cancel(1).unwrap();
    book.invite(1, 2, 20).unwrap();
    assert_ne!(book.trade_id(1), Some(first));
}

#[test]
fn settlement_uses_space_released_by_both_offers() {
    use game::trade::settlement::pack;
    use game::{Grid, Inventory, Position, Size};
    let mut left = Inventory::new(Grid::backpack());
    let mut right = Inventory::new(Grid::backpack());
    left.place(10_u8, Position { x: 0, y: 0 }, Size { width: 8, height: 8 })
        .unwrap();
    right
        .place(20_u8, Position { x: 0, y: 0 }, Size { width: 8, height: 8 })
        .unwrap();
    let placements = pack([&left, &right], [&[10], &[20]]).unwrap();
    assert_eq!(placements[0][0].id, 20);
    assert_eq!(placements[0][0].slot, 0);
    assert_eq!(placements[1][0].id, 10);
    assert_eq!(placements[1][0].slot, 0);
    assert!(left.get(10).is_some());
    assert!(right.get(20).is_some());
}

#[test]
fn settlement_refuses_when_one_recipient_has_no_room() {
    use game::trade::settlement::{PackingError, pack};
    use game::{Grid, Inventory, Position, Size};
    let mut left = Inventory::new(Grid::backpack());
    let mut right = Inventory::new(Grid::backpack());
    left.place(10_u8, Position { x: 0, y: 0 }, Size { width: 1, height: 1 })
        .unwrap();
    right
        .place(20_u8, Position { x: 0, y: 0 }, Size { width: 8, height: 8 })
        .unwrap();
    assert_eq!(
        pack([&left, &right], [&[10], &[]]),
        Err(PackingError::NoRoom { recipient: 1 })
    );
    assert!(left.get(10).is_some());
    assert!(right.get(20).is_some());
}

#[test]
fn settlement_places_full_footprints_in_first_available_cells() {
    use game::trade::settlement::pack;
    use game::{Grid, Inventory, Position, Size};
    let mut left = Inventory::new(Grid::backpack());
    let mut right = Inventory::new(Grid::backpack());
    left.place(10_u8, Position { x: 4, y: 0 }, Size { width: 2, height: 2 })
        .unwrap();
    right
        .place(20_u8, Position { x: 0, y: 0 }, Size { width: 2, height: 1 })
        .unwrap();
    let placements = pack([&left, &right], [&[10], &[]]).unwrap();
    assert_eq!(placements[1][0].slot, 2);
}

#[test]
fn settlement_rejects_a_duplicate_item_across_offers() {
    use game::trade::settlement::{PackingError, pack};
    use game::{Grid, Inventory, Position, Size};
    let mut left = Inventory::new(Grid::backpack());
    let mut right = Inventory::new(Grid::backpack());
    for inventory in [&mut left, &mut right] {
        inventory
            .place(10_u8, Position { x: 0, y: 0 }, Size { width: 1, height: 1 })
            .unwrap();
    }
    assert_eq!(pack([&left, &right], [&[10], &[10]]), Err(PackingError::Duplicate));
}

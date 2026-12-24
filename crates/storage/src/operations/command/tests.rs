use super::encode;
use crate::{CharacterId, InventoryOperation, ItemId, ItemPosition, ItemSlot, OperationId, StoredSkill};

// Persisted receipts compare these bytes, so tag 9 and the layout must not move.
#[test]
fn a_learning_command_is_tagged_nine_with_its_item_and_skill() {
    let at = ItemPosition {
        character: CharacterId(4),
        slot: ItemSlot::Inventory(12),
    };
    let skill = StoredSkill {
        key: "energy_ball".to_owned(),
        position: 2,
        level: 1,
    };
    let item = ItemId::from_u128(0x0102_0304);
    let id = OperationId::from_u128(0x7000_8000_0000_0000_0001);

    let bytes = encode(&InventoryOperation::learn_from_item(id, item, at, skill)).unwrap();

    let mut expected = vec![1, 0, 0, 0, 1, 9];
    expected.extend(0x0102_0304_u128.to_be_bytes());
    expected.extend(4_i64.to_be_bytes());
    expected.extend([1, 12]);
    expected.extend(11_u32.to_be_bytes());
    expected.extend(b"energy_ball");
    expected.extend([2, 1]);
    assert_eq!(bytes, expected);
}

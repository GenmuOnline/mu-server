use crate::{InventoryChange, InventoryOperation, ItemId, ItemPosition, OperationId};

impl InventoryOperation {
    /// Destroys a spent stack without checking its stored count, which lags until the next save.
    pub fn spend_last_unit(id: OperationId, item: ItemId, at: ItemPosition) -> Self {
        Self {
            id,
            changes: vec![InventoryChange::Destroy { id: item, at }],
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{CharacterId, ItemSlot};

    use super::*;

    #[test]
    fn the_last_unit_destroys_exactly_that_item() {
        let at = ItemPosition {
            character: CharacterId(7),
            slot: ItemSlot::Inventory(30),
        };
        let item = ItemId::from_u128(1);
        let operation = InventoryOperation::spend_last_unit(OperationId::from_u128(9), item, at);
        assert_eq!(operation.changes, [InventoryChange::Destroy { id: item, at }]);
        // A retry built from the same parts is the same command, which the receipt recognizes.
        let retry = InventoryOperation::spend_last_unit(OperationId::from_u128(9), item, at);
        assert_eq!(retry, operation);
    }
}

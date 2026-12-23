use super::{repeats_owner, validate};
use crate::characters::CharacterId;
use crate::operations::command::encode;
use crate::{
    DeathVaultLosses, InventoryChange, InventoryOperation, InventoryRejection, OperationId, VaultPosition,
    VaultZenChange, ZenLoss,
};

fn change(vaults: &[(u16, u64, u64)]) -> VaultZenChange {
    let loss = |&(position, expected, balance): &(u16, u64, u64)| {
        (VaultPosition::new(position), ZenLoss::new(expected, balance).unwrap())
    };
    VaultZenChange {
        character: CharacterId(4),
        vaults: DeathVaultLosses {
            selected: VaultPosition::new(1),
            losses: vaults.iter().map(loss).collect(),
        },
    }
}

fn command(change: VaultZenChange) -> Vec<u8> {
    encode(&InventoryOperation {
        id: OperationId::from_u128(0x7000_8000_0000_0000_0001),
        changes: vec![InventoryChange::SetVaultZen(change)],
    })
    .unwrap()
}

// Persisted receipts compare these bytes, so tag 8 and the layout must not move.
#[test]
fn a_vault_command_is_tagged_eight_with_its_vaults_in_position_order() {
    let bytes = command(change(&[(2, 30, 20), (0, 50, 50)]));

    let mut expected = vec![1, 0, 0, 0, 1, 8];
    expected.extend(4_i64.to_be_bytes());
    expected.extend(1_u16.to_be_bytes());
    expected.extend(2_u32.to_be_bytes());
    for (position, before, after) in [(0_u16, 50_u64, 50_u64), (2, 30, 20)] {
        expected.extend(position.to_be_bytes());
        expected.extend(before.to_be_bytes());
        expected.extend(after.to_be_bytes());
    }
    assert_eq!(bytes, expected);
}

#[test]
fn a_vault_listed_twice_or_that_cannot_be_stored_is_invalid() {
    let beyond_position = 0x8000;
    let beyond_zen = u64::MAX;
    for vaults in [
        vec![(1, 10, 10), (1, 10, 0)],
        vec![(beyond_position, 0, 0)],
        vec![(0, beyond_zen, 0)],
    ] {
        assert_eq!(
            validate(&change(&vaults)),
            Err(InventoryRejection::InvalidChange),
            "{vaults:?}"
        );
    }
    assert_eq!(validate(&change(&[(0, 10, 0), (1, 10, 0)])), Ok(()));
}

#[test]
fn one_operation_charges_the_vaults_of_a_character_once() {
    let once = InventoryChange::SetVaultZen(change(&[(0, 10, 0)]));
    let again = InventoryChange::SetVaultZen(change(&[(1, 10, 0)]));

    assert!(!repeats_owner(std::slice::from_ref(&once)));
    assert!(repeats_owner(&[once, again]));
}

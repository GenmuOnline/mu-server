use game::{Grid, VaultFee, VaultPosition, VaultPositions, VaultTransfer, VaultTransferError};

#[test]
fn main_and_configured_extra_positions_are_selectable() {
    let positions = VaultPositions::new(3);
    assert!(positions.contains(VaultPosition::new(0)));
    assert!(positions.contains(VaultPosition::new(3)));
    assert!(!positions.contains(VaultPosition::new(4)));
}

#[test]
fn vault_grid_reuses_the_eight_by_fifteen_container() {
    let grid = Grid::vault();
    assert_eq!(grid.position(119).unwrap().x, 7);
    assert_eq!(grid.position(119).unwrap().y, 14);
    assert!(grid.position(120).is_err());
}

#[test]
fn withdrawal_fee_uses_level_pin_and_evidence_rounding() {
    let fee = VaultFee::withdrawal(10, true);
    assert_eq!(fee.amount(), 24);
    assert_eq!(VaultFee::withdrawal(50, false).amount(), 100);
    assert_eq!(VaultFee::withdrawal(100, false).amount(), 400);
}

#[test]
fn withdrawals_charge_carried_before_vault_and_leave_fee_source_positive() {
    let fee = VaultFee::fixed(10);
    let carried = VaultTransfer::withdraw(100, 20, 10, fee).unwrap();
    assert_eq!(carried.fee_source(), game::VaultFeeSource::Carried);
    assert_eq!((carried.carried_zen(), carried.vault_zen()), (100, 10));

    let vault = VaultTransfer::withdraw(10, 40, 20, fee).unwrap();
    assert_eq!(vault.fee_source(), game::VaultFeeSource::Vault);
    assert_eq!((vault.carried_zen(), vault.vault_zen()), (30, 10));
}

#[test]
fn withdrawal_rejects_empty_fee_source_and_locked_withdrawals() {
    assert_eq!(
        VaultTransfer::withdraw(10, 10, 10, VaultFee::fixed(10)),
        Err(VaultTransferError::NoPositiveFeeSource)
    );
    assert_eq!(
        VaultTransfer::withdrawal_eligibility(true, true),
        Err(VaultTransferError::Locked)
    );
}

#[test]
fn locked_vault_still_allows_deposits() {
    assert_eq!(VaultTransfer::deposit(100, 0, 20).unwrap().vault_zen(), 20);
}

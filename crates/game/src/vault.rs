//! Pure account-vault selection and Zen transfer rules.

use thiserror::Error;

/// Largest carried Zen balance observed in the reconstructed client rules.
pub const MAX_CARRIED_ZEN: u32 = 2_000_000_000;
/// Largest vault Zen balance observed in the reconstructed server rules.
pub const MAX_VAULT_ZEN: u32 = 100_000_000;

/// A numbered vault position, with zero reserved for the main vault.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VaultPosition(u16);

impl VaultPosition {
    /// Creates a vault position from its persisted number.
    pub const fn new(position: u16) -> Self {
        Self(position)
    }

    /// Returns the persisted position number.
    pub const fn number(self) -> u16 {
        self.0
    }
}

/// The main vault and a configured number of additional vaults.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VaultPositions {
    extra_count: u16,
}

impl VaultPositions {
    /// Creates the allowed range; `extra_count` excludes main position zero.
    pub const fn new(extra_count: u16) -> Self {
        Self { extra_count }
    }

    /// Returns whether the position is main or within the configured extras.
    pub const fn contains(self, position: VaultPosition) -> bool {
        position.0 <= self.extra_count
    }
}

/// Fee charged when withdrawing Zen or an item from a vault.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VaultFee(u32);

impl VaultFee {
    /// Computes the observed fee from level and the configured PIN lock.
    pub fn withdrawal(level: u16, unlock_enabled: bool, has_pin: bool) -> Self {
        let level = u64::from(level);
        let mut amount = (level * level) / 25 + if unlock_enabled && has_pin { 2 * level } else { 0 };
        amount = amount.max(1);
        let unit = if amount >= 1_000 {
            100
        } else if amount >= 100 {
            10
        } else {
            1
        };
        let rounded = amount / unit * unit;
        Self(u32::try_from(rounded).unwrap_or(u32::MAX))
    }

    /// Creates a fixed fee, useful when policy is supplied by a caller.
    pub const fn fixed(amount: u32) -> Self {
        Self(amount)
    }

    /// Returns the fee in Zen.
    pub const fn amount(self) -> u32 {
        self.0
    }
}

/// Source from which the vault withdrawal fee is charged.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultFeeSource {
    /// The carried balance pays first when it remains strictly positive.
    Carried,
    /// The vault balance pays when carried Zen cannot pay and remain positive.
    Vault,
}

/// A validated resulting pair of carried and vault balances.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VaultTransfer {
    carried_zen: u32,
    vault_zen: u32,
    fee_source: VaultFeeSource,
}

/// A rejected vault balance operation.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum VaultTransferError {
    /// The configured withdrawal lock is still active.
    #[error("vault is locked")]
    Locked,
    /// The withdrawal amount exceeds the vault balance.
    #[error("vault balance is insufficient")]
    InsufficientVaultZen,
    /// The deposit amount exceeds the carried balance.
    #[error("carried balance is insufficient")]
    InsufficientCarriedZen,
    /// An input balance exceeds its captured limit.
    #[error("input Zen balance exceeds its limit")]
    InvalidBalance,
    /// The carried balance cannot receive the transfer within its cap.
    #[error("carried Zen limit exceeded")]
    CarriedLimit,
    /// The vault balance cannot receive the transfer within its cap.
    #[error("vault Zen limit exceeded")]
    VaultLimit,
    /// The fee could not be paid while leaving its source strictly positive.
    #[error("no fee source remains positive after payment")]
    NoPositiveFeeSource,
    /// A Zen withdrawal amount cannot be zero.
    #[error("Zen withdrawal amount must be positive")]
    ZeroAmount,
}

impl VaultTransfer {
    /// Computes a withdrawal, charging carried Zen before vault Zen.
    pub fn withdraw(carried_zen: u32, vault_zen: u32, amount: u32, fee: VaultFee) -> Result<Self, VaultTransferError> {
        if carried_zen > MAX_CARRIED_ZEN || vault_zen > MAX_VAULT_ZEN {
            return Err(VaultTransferError::InvalidBalance);
        }
        if amount == 0 {
            return Err(VaultTransferError::ZeroAmount);
        }
        if amount > vault_zen {
            return Err(VaultTransferError::InsufficientVaultZen);
        }
        let credited_carried = carried_zen
            .checked_add(amount)
            .filter(|balance| *balance <= MAX_CARRIED_ZEN)
            .ok_or(VaultTransferError::CarriedLimit)?;
        Self::charge_fee(credited_carried, vault_zen - amount, fee)
    }

    /// Charges an item withdrawal fee without transferring vault Zen.
    pub fn withdraw_item(carried_zen: u32, vault_zen: u32, fee: VaultFee) -> Result<Self, VaultTransferError> {
        if carried_zen > MAX_CARRIED_ZEN || vault_zen > MAX_VAULT_ZEN {
            return Err(VaultTransferError::InvalidBalance);
        }
        Self::charge_fee(carried_zen, vault_zen, fee)
    }

    fn charge_fee(carried_zen: u32, vault_zen: u32, fee: VaultFee) -> Result<Self, VaultTransferError> {
        let (fee_source, carried_zen, vault_zen) = if carried_zen > fee.0 {
            (VaultFeeSource::Carried, carried_zen - fee.0, vault_zen)
        } else if vault_zen > fee.0 {
            (VaultFeeSource::Vault, carried_zen, vault_zen - fee.0)
        } else {
            return Err(VaultTransferError::NoPositiveFeeSource);
        };
        Ok(Self {
            carried_zen,
            vault_zen,
            fee_source,
        })
    }

    /// Checks whether the configured lock permits a withdrawal.
    pub const fn withdrawal_eligibility(locked: bool, unlock_required: bool) -> Result<(), VaultTransferError> {
        if locked && unlock_required {
            Err(VaultTransferError::Locked)
        } else {
            Ok(())
        }
    }

    /// Deposits Zen; a locked vault permits deposits in the captured behavior.
    pub fn deposit(carried_zen: u32, vault_zen: u32, amount: u32) -> Result<Self, VaultTransferError> {
        if carried_zen > MAX_CARRIED_ZEN || vault_zen > MAX_VAULT_ZEN {
            return Err(VaultTransferError::InvalidBalance);
        }
        if amount > carried_zen {
            return Err(VaultTransferError::InsufficientCarriedZen);
        }
        let new_vault = vault_zen
            .checked_add(amount)
            .filter(|balance| *balance <= MAX_VAULT_ZEN)
            .ok_or(VaultTransferError::VaultLimit)?;
        Ok(Self {
            carried_zen: carried_zen - amount,
            vault_zen: new_vault,
            fee_source: VaultFeeSource::Carried,
        })
    }

    /// Carried balance after the operation.
    pub const fn carried_zen(self) -> u32 {
        self.carried_zen
    }

    /// Vault balance after the operation.
    pub const fn vault_zen(self) -> u32 {
        self.vault_zen
    }

    /// Fee source; deposits designate carried Zen because there is no fee.
    pub const fn fee_source(self) -> VaultFeeSource {
        self.fee_source
    }
}

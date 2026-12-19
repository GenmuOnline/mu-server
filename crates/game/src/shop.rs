//! Prices for supported shop items.

/// The ordinary gear formula discounts only one-handed weapons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GearKind {
    /// An ordinary weapon whose source definition says it is one-handed.
    OneHandedWeapon,
    /// Ordinary two-handed weapons and armor.
    OtherGear,
}

/// A price cannot be represented within the supported source arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PriceError {
    /// Zero selects the calculated branch in the source rather than a fixed price.
    #[error("fixed price must be nonzero")]
    ZeroFixedPrice,
    /// The input exceeds the checked source arithmetic range.
    #[error("price calculation exceeds the supported arithmetic range")]
    Overflow,
}

/// Returns buy and sell prices for plain, level-zero ordinary gear at full durability.
///
/// This does not classify catalog entries or support options, upgrades, or partial durability.
/// Callers must establish that the item's source category uses this formula.
///
/// # Errors
/// Returns an error if an intermediate exceeds the signed source arithmetic range.
pub fn plain_gear_price(base_level: u16, kind: GearKind) -> Result<(u32, u32), PriceError> {
    let base = i32::from(base_level);
    let cube = (base + 40)
        .checked_mul(base)
        .and_then(|value| value.checked_mul(base))
        .ok_or(PriceError::Overflow)?;
    let raw = u32::try_from(cube / 8 + 100).map_err(|_| PriceError::Overflow)?;
    let raw = match kind {
        GearKind::OneHandedWeapon => raw.checked_mul(80).ok_or(PriceError::Overflow)? / 100,
        GearKind::OtherGear => raw,
    };
    Ok((round(raw), round(raw / 3)))
}

/// Returns buy and sell prices for a nonzero fixed source price, regardless of durability.
///
/// # Errors
/// Returns an error if the price is zero or exceeds the signed source field.
pub fn fixed_price(price: u32) -> Result<(u32, u32), PriceError> {
    if price == 0 {
        return Err(PriceError::ZeroFixedPrice);
    }
    if i32::try_from(price).is_err() {
        return Err(PriceError::Overflow);
    }
    Ok((round(price), round(price / 3)))
}

fn round(price: u32) -> u32 {
    if price >= 1_000 {
        price / 100 * 100
    } else if price >= 100 {
        price / 10 * 10
    } else {
        price
    }
}

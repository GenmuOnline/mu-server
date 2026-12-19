use game::shop::{GearKind, PriceError, fixed_price, plain_gear_price};

#[test]
fn plain_full_durability_sample_weapons_match_client_prices() {
    assert_eq!(plain_gear_price(6, GearKind::OneHandedWeapon), Ok((240, 81)));
    assert_eq!(plain_gear_price(1, GearKind::OneHandedWeapon), Ok((84, 28)));
}

#[test]
fn gear_sale_is_based_on_unrounded_purchase_price() {
    assert_eq!(plain_gear_price(10, GearKind::OtherGear), Ok((720, 240)));
    assert_eq!(plain_gear_price(6, GearKind::OtherGear), Ok((300, 100)));
}

#[test]
fn fixed_prices_ignore_durability_and_round_each_side_independently() {
    assert_eq!(fixed_price(1_999), Ok((1_900, 660)));
    assert_eq!(fixed_price(0), Err(PriceError::ZeroFixedPrice));
}

#[test]
fn unsupported_gear_arithmetic_is_rejected() {
    assert_eq!(
        plain_gear_price(u16::MAX, GearKind::OtherGear),
        Err(PriceError::Overflow)
    );
}

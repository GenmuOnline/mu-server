use std::num::{NonZeroU8, NonZeroU32};

use super::{
    AdditionalTier, CellOffset, ExtraZenRules, MonsterDropNumbers, MonsterDropRules, OptionOdds, ZenAmounts, ZenLoss,
    ZenRoll, zen_amount,
};
use crate::{ExactDecimal, ExperienceProposal, ExperienceShare, KillId, KillRates, PlayerId};

const BOTH: ZenRoll = ZenRoll {
    ordinary: true,
    extra_offsets: Some([CellOffset { x: 0, y: 0 }; 4]),
};

fn decimal(value: f64) -> ExactDecimal {
    ExactDecimal::canonical(value).unwrap()
}

/// The numbers of the original server.
pub(super) fn numbers() -> MonsterDropNumbers {
    MonsterDropNumbers {
        common_threshold: 70,
        excellent_one_in: NonZeroU32::new(60),
        zen_threshold: 10,
        zen_extra: decimal(7.0),
        extra_zen: Some(ExtraZenRules {
            one_in: NonZeroU32::new(400).unwrap(),
            remainder: 1,
            offset_from: -2,
            offset_count: NonZeroU8::new(3).unwrap(),
        }),
        common_options: OptionOdds {
            skill_below: 6,
            luck_below: 4,
        },
        excellent_options: OptionOdds {
            skill_below: 100,
            luck_below: 1,
        },
        excellent_mask_below: [100, 32, 32, 0, 0, 0],
        additional: [(4, 3), (8, 2), (12, 1)].map(|(below, grade)| AdditionalTier { below, grade }),
    }
}

fn rules(extra: f64) -> MonsterDropRules {
    MonsterDropRules::new(MonsterDropNumbers {
        zen_extra: decimal(extra),
        ..numbers()
    })
    .unwrap()
}

fn individual(shares: &[u64]) -> ExperienceProposal {
    ExperienceProposal {
        kill: KillId::EXAMPLE,
        shares: shares
            .iter()
            .map(|&base_experience| ExperienceShare {
                recipient: PlayerId::default(),
                base_experience,
            })
            .collect(),
        party_total: None,
    }
}

fn party(total: u64, shares: &[u64]) -> ExperienceProposal {
    ExperienceProposal {
        party_total: Some(total),
        ..individual(shares)
    }
}

fn amounts(proposal: &ExperienceProposal, rate: f64, percent: f64, extra: f64) -> ZenAmounts {
    let rates = KillRates::new(1.0, 1.0, rate).unwrap();
    zen_amount(&BOTH, proposal, rates, &rules(extra), decimal(percent))
}

fn paid(amount: u32) -> Option<Result<NonZeroU32, ZenLoss>> {
    NonZeroU32::new(amount).map(Ok)
}

fn pays(amounts: ZenAmounts, ordinary: u32, extra: u32) {
    assert_eq!((amounts.ordinary, amounts.extra), (paid(ordinary), paid(extra)));
}

fn pays_nothing(amounts: ZenAmounts) {
    assert_eq!((amounts.ordinary, amounts.extra), (None, None));
}

#[test]
fn individual_shares_are_added_before_the_rate() {
    pays(amounts(&individual(&[1, 1]), 0.5, 0.0, 7.0), 8, 1);
    pays(amounts(&individual(&[3, 5]), 1.0, 0.0, 7.0), 15, 8);
}

#[test]
fn the_rate_is_applied_once_and_truncated() {
    pays(amounts(&individual(&[3]), 1.0, 0.0, 7.0), 10, 3);
    pays(amounts(&individual(&[3]), 2.0, 0.0, 7.0), 13, 6);
    pays(amounts(&individual(&[3]), 1.5, 40.0, 7.0), 12, 4);
}

#[test]
fn zen_ignores_the_experience_rate() {
    for experience in [1.5, 5.0] {
        let rates = KillRates::new(experience, 1.0, 2500.0).unwrap();
        let zen = zen_amount(&BOTH, &individual(&[3]), rates, &rules(7.0), decimal(0.0));
        pays(zen, 7_507, 7_500);
    }
}

#[test]
fn a_party_pays_over_the_common_total() {
    pays(amounts(&party(24, &[14, 14]), 1.0, 0.0, 7.0), 31, 24);
}

#[test]
fn extra_piles_carry_the_plain_product() {
    pays(amounts(&individual(&[24]), 2500.0, 40.0, 7.0), 84_007, 60_000);
}

#[test]
fn the_decimal_product_is_exact() {
    pays(amounts(&individual(&[100]), 0.29, 0.0, 7.0), 36, 29);
    pays(
        amounts(&individual(&[20_000_000]), 1.0, 0.0, 7.0),
        20_000_007,
        20_000_000,
    );
}

#[test]
fn a_rate_tied_between_two_writings_uses_the_even_one() {
    pays_nothing(amounts(
        &individual(&[33_554_432]),
        2.980_232_238_769_531_2e-8,
        0.0,
        7.0,
    ));
    pays_nothing(amounts(
        &individual(&[33_554_432]),
        2.980_232_238_769_531_3e-8,
        0.0,
        7.0,
    ));
}

#[test]
fn the_percent_and_the_extra_are_added_before_truncating() {
    pays(amounts(&individual(&[1]), 1.0, 50.0, 7.5), 9, 1);
}

#[test]
fn percent_and_extra_keep_every_decimal() {
    pays(
        amounts(&individual(&[1_000_000_000]), 1.0, 0.000_000_1, 7.0),
        1_000_000_008,
        1_000_000_000,
    );
    pays(amounts(&individual(&[1]), 1.0, 1e-300, 7.0), 8, 1);
}

#[test]
fn nothing_falls_from_a_zero_product() {
    pays_nothing(amounts(&individual(&[0]), 1.0, 0.0, 7.0));
    pays_nothing(amounts(&individual(&[]), 1.0, 0.0, 7.0));
    pays_nothing(amounts(&party(0, &[]), 1.0, 0.0, 7.0));
    pays_nothing(amounts(&individual(&[3]), 0.0, 0.0, 7.0));
    pays_nothing(amounts(&individual(&[3]), 0.1, 0.0, 7.0));
    pays_nothing(amounts(&individual(&[u64::MAX]), 5e-324, 0.0, 7.0));
}

#[test]
fn a_pile_that_was_not_drawn_has_no_amount() {
    let rates = KillRates::new(1.0, 1.0, 1.0).unwrap();
    let none = ZenRoll {
        ordinary: false,
        extra_offsets: None,
    };
    pays_nothing(zen_amount(&none, &individual(&[24]), rates, &rules(7.0), decimal(0.0)));
}

#[test]
fn shares_that_overflow_lose_every_drawn_pile() {
    let lost = amounts(&individual(&[1 << 62; 4]), 1.0, 0.0, 7.0);
    assert_eq!(lost.ordinary, Some(Err(ZenLoss::BaseOverflow)));
    assert_eq!(lost.extra, Some(Err(ZenLoss::BaseOverflow)));
}

#[test]
fn a_product_that_overflows_loses_every_drawn_pile() {
    let lost = amounts(&individual(&[1 << 62]), 4.0, 0.0, 7.0);
    let loss = Some(Err(ZenLoss::ProductOverflow { base: 1 << 62 }));
    assert_eq!((lost.ordinary, lost.extra), (loss, loss));
}

#[test]
fn a_rate_beyond_every_integer_loses_the_piles_instead_of_wrapping() {
    let lost = amounts(&individual(&[1]), f64::MAX, 0.0, 7.0);
    assert_eq!(lost.extra, Some(Err(ZenLoss::ProductOverflow { base: 1 })));
}

#[test]
fn the_cap_is_checked_pile_by_pile() {
    let split = amounts(&individual(&[1_999_999_994]), 1.0, 0.0, 7.0);
    let above = ZenLoss::AboveCap { amount: 2_000_000_001 };
    assert_eq!(split.ordinary, Some(Err(above)));
    assert_eq!(split.extra, paid(1_999_999_994));
}

#[test]
fn a_tenth_of_a_percent_keeps_its_decimal_place() {
    // 1 + 0.05 + 7.9 = 8.95.
    pays(amounts(&individual(&[1]), 1.0, 5.0, 7.9), 8, 1);
}

#[test]
fn an_amount_above_thirty_two_bits_is_never_wrapped() {
    let lost = amounts(&individual(&[4_294_967_297]), 1.0, 0.0, 7.0);
    assert_eq!(lost.ordinary, Some(Err(ZenLoss::AboveCap { amount: 4_294_967_304 })));
    assert_eq!(lost.extra, Some(Err(ZenLoss::AboveCap { amount: 4_294_967_297 })));
}

#[test]
fn an_extra_beyond_every_integer_is_reported_as_an_overflow() {
    let lost = amounts(&individual(&[1]), 1.0, 0.0, 1e40);
    let overflow = ZenLoss::OrdinaryOverflow {
        product: 1,
        percent: decimal(0.0),
        extra: decimal(1e40),
    };
    assert_eq!((lost.ordinary, lost.extra), (Some(Err(overflow)), paid(1)));
}

#[test]
fn a_percent_beyond_every_integer_is_reported_as_an_overflow() {
    let lost = amounts(&individual(&[1_000]), 1.0, 1e38, 7.0);
    let overflow = ZenLoss::OrdinaryOverflow {
        product: 1_000,
        percent: decimal(1e38),
        extra: decimal(7.0),
    };
    assert_eq!((lost.ordinary, lost.extra), (Some(Err(overflow)), paid(1_000)));
}

#[test]
fn a_pile_may_hold_exactly_the_most_a_character_carries() {
    pays(
        amounts(&individual(&[1_999_999_993]), 1.0, 0.0, 7.0),
        2_000_000_000,
        1_999_999_993,
    );
}

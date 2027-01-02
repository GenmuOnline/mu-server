//! Purchase value of gear instances, with numbers worked from `CItem::Value`.

use std::collections::{BTreeMap, BTreeSet};

use game::ClassKey;
use game::items::{
    ClassRequirement, ClientItem, EquipKind, ItemDefinition, ItemInstance, ItemKey, ItemProblem, OptionKind,
    Requirements,
};
use game::shop::{PriceError, PurchaseValueError, gear_purchase_value};

use OptionKind::{Additional, Excellent, Luck, Skill, WingSpecial};

fn definition(
    (group, number): (u8, u8),
    width: u8,
    base_level: u16,
    equip: Option<EquipKind>,
    classes: &[&str],
) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("item".into()),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [width, 2],
        durability: 20,
        base_level,
        requirements: Requirements::default(),
        classes: classes
            .iter()
            .map(|&class| ClassRequirement {
                key: ClassKey(class.into()),
                promoted: false,
            })
            .collect(),
        equip,
        weapon: None,
        defense: None,
        blocking: 0,
        resistance: [0; 4],
        max_level: 13,
        upgrade_profile: None,
        options: BTreeSet::from([Skill, Luck, Additional, Excellent, WingSpecial]),
        skill: None,
    }
}

fn kris() -> ItemDefinition {
    definition((0, 0), 1, 6, Some(EquipKind::OneHand), &["dark_knight", "fairy_elf"])
}

fn small_axe() -> ItemDefinition {
    definition((1, 0), 1, 1, Some(EquipKind::OneHand), &["dark_knight", "fairy_elf"])
}

fn short_bow() -> ItemDefinition {
    definition((4, 0), 2, 2, Some(EquipKind::Bow), &["fairy_elf"])
}

fn instance(level: u8, options: &[(OptionKind, u8)]) -> ItemInstance {
    ItemInstance {
        definition: ItemKey("item".into()),
        level,
        durability: 1,
        options: BTreeMap::from_iter(options.iter().copied()),
    }
}

fn value(definition: &ItemDefinition, level: u8, options: &[(OptionKind, u8)]) -> u32 {
    gear_purchase_value(definition, &instance(level, options))
        .unwrap_or_else(|error| panic!("cannot price level {level}: {error:?}"))
}

#[test]
fn plain_weapons_discount_only_one_handed_ones() {
    assert_eq!(value(&kris(), 0, &[]), 240);
    assert_eq!(value(&small_axe(), 0, &[]), 84);
    assert_eq!(value(&short_bow(), 0, &[]), 120);
}

#[test]
fn upgrades_add_the_source_table_and_nothing_beyond_eleven() {
    assert_eq!(value(&kris(), 3, &[]), 1_300);
    assert_eq!(value(&kris(), 11, &[]), 647_900);
    assert_eq!(value(&kris(), 12, &[]), 14_500);
}

#[test]
fn luck_and_additional_compound_in_order() {
    assert_eq!(value(&kris(), 3, &[(Luck, 1)]), 1_600);
    assert_eq!(value(&kris(), 3, &[(Luck, 1), (Additional, 1)]), 2_600);
}

#[test]
fn additional_grades_above_four_add_nothing() {
    assert_eq!(value(&kris(), 3, &[(Additional, 5)]), 1_300);
}

#[test]
fn skill_is_priced_only_where_the_source_grants_one() {
    assert_eq!(value(&short_bow(), 0, &[(Skill, 1)]), 300);
    assert_eq!(value(&kris(), 0, &[(Skill, 1)]), 240);
}

#[test]
fn excellent_raises_the_level_once_and_doubles_per_property() {
    let options = [(Luck, 1), (Additional, 4), (Excellent, 1)];
    assert_eq!(value(&kris(), 3, &options), 212_500);
    let options = [(Skill, 1), (Luck, 1), (Additional, 2), (Excellent, 0b10_0001)];
    assert_eq!(value(&short_bow(), 0, &options), 186_100);
}

#[test]
fn wings_have_a_flat_price_by_generation() {
    let wings = |number| definition((12, number), 3, 100, Some(EquipKind::Wings), &[]);
    assert_eq!(value(&wings(0), 0, &[]), 30_000_000);
    assert_eq!(value(&wings(3), 11, &[(Luck, 1)]), 60_000_000 / 2);
    assert_eq!(value(&wings(4), 0, &[]), 60_000_000);
    assert_eq!(value(&wings(5), 9, &[(WingSpecial, 1), (Additional, 4)]), 60_000_000);
}

#[test]
fn ring_variants_use_their_identity_level() {
    for (level, price) in [(0, 100), (1, 120), (2, 310)] {
        let mut ring = definition((13, 20), 1, 0, Some(EquipKind::Ring), &[]);
        ring.client.level = Some(level);
        ring.max_level = 0;
        assert_eq!(value(&ring, 0, &[]), price);
    }
}

#[test]
fn unsupported_families_are_refused() {
    for unsupported in [
        definition((4, 15), 1, 0, Some(EquipKind::Arrow), &[]),
        definition((4, 7), 1, 0, Some(EquipKind::Arrow), &[]),
        definition((2, 8), 1, 30, Some(EquipKind::OneHand), &[]),
        definition((12, 7), 1, 0, Some(EquipKind::Wings), &[]),
        definition((13, 5), 1, 50, Some(EquipKind::Raven), &[]),
        definition((14, 11), 1, 0, None, &[]),
    ] {
        assert_eq!(
            gear_purchase_value(&unsupported, &instance(0, &[])),
            Err(PurchaseValueError::Unsupported),
            "{:?}",
            unsupported.client
        );
    }
}

#[test]
fn an_invalid_instance_is_refused() {
    let error = gear_purchase_value(&kris(), &instance(14, &[])).expect_err("level above the definition");
    assert!(matches!(error, PurchaseValueError::Instance(error) if error.problem == ItemProblem::InvalidLevel));
}

#[test]
fn prices_beyond_the_source_range_are_refused() {
    let mut huge = kris();
    huge.base_level = u16::MAX;
    assert_eq!(
        gear_purchase_value(&huge, &instance(0, &[])),
        Err(PurchaseValueError::Price(PriceError::Overflow))
    );
    let mut doubled = short_bow();
    doubled.base_level = 1_500;
    assert_eq!(
        gear_purchase_value(&doubled, &instance(0, &[(Skill, 1), (Excellent, 0x3f)])),
        Err(PurchaseValueError::Price(PriceError::Overflow))
    );
}

#[test]
fn repack_weapons_with_a_built_in_skill_always_pay_for_it() {
    for number in [(0, 22), (4, 21)] {
        let weapon = definition(number, 2, 2, Some(EquipKind::OneHand), &[]);
        assert_eq!(value(&weapon, 0, &[]), 300, "{number:?}");
        assert_eq!(value(&weapon, 0, &[(Skill, 1)]), 300, "{number:?}");
    }
}

#[test]
fn maces_with_a_second_additional_special_are_refused() {
    for number in [13, 14] {
        let mace = definition((2, number), 1, 30, Some(EquipKind::OneHand), &[]);
        assert_eq!(
            gear_purchase_value(&mace, &instance(0, &[])),
            Err(PurchaseValueError::Unsupported)
        );
    }
}

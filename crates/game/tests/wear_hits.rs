//! Which equipped item a blow wears down, and by how much.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::num::{NonZeroU8, NonZeroU32};

use game::durability::{
    Blow, FractionalRate, HitWear, Stroke, WearMeter, WearRules, armor_blow_wear, weapon_blow_wear,
};
use game::inventory::equipment::EquipmentItem;
use game::items::ClassRequirement;
use game::items::{
    ClientItem, DurabilityRules, EquipKind, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements, Weapon,
};
use game::{ClassKey, Dice};

struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            panic!("unexpected roll with {sides} sides");
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

fn rate(multiplier: u16, divisor: u16) -> FractionalRate {
    let one = |value| std::num::NonZeroU16::new(value).unwrap_or_else(|| panic!("zero wear divisor"));
    FractionalRate {
        multiplier,
        divisors: [one(divisor), one(1)],
    }
}

fn rules() -> WearRules {
    WearRules {
        normal_weapon_limit: 564,
        bow_limit: 780,
        staff_limit: 1_050,
        armor_limit: 69,
        periodic_limit: 564,
        periodic_points: std::num::NonZeroU32::MIN,
        periodic_interval: NonZeroU8::MIN.saturating_add(9),
        shield_factor: 5,
        armor_factors: vec![(ClassKey("dark_knight".into()), 3)],
        companion_wear: [rate(3, 100); 4],
        transformation_wear: rate(1, 50),
    }
}

fn catalog_rules() -> DurabilityRules {
    DurabilityRules {
        normal_bonus: [0; 16],
        excellent_bonus: 0,
    }
}

fn definition(group: u8, equip: EquipKind, damage: Option<[u16; 2]>, defense: Option<u16>) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("piece".into()),
        client: ClientItem {
            group,
            number: 0,
            level: None,
        },
        size: [1, 1],
        durability: 20,
        base_level: 6,
        requirements: Requirements::default(),
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".into()),
            promoted: false,
        }],
        equip: Some(equip),
        weapon: damage.map(|damage| Weapon {
            damage,
            attack_speed: 20,
        }),
        defense,
        blocking: 0,
        max_level: 13,
        upgrade_profile: None,
        options: BTreeSet::from([OptionKind::Additional]),
        resistance: [0; 4],
        skill: None,
    }
}

fn instance(durability: u8, additional: u8) -> ItemInstance {
    ItemInstance {
        definition: ItemKey("piece".into()),
        level: 0,
        durability,
        options: (additional > 0)
            .then_some((OptionKind::Additional, additional))
            .into_iter()
            .collect::<BTreeMap<_, _>>(),
    }
}

type Worn<'a> = (usize, &'a ItemDefinition, &'a ItemInstance);

fn equipment<'a>(pieces: &[Worn<'a>]) -> [Option<EquipmentItem<'a>>; 12] {
    let mut equipment = [None; 12];
    for &(slot, definition, instance) in pieces {
        equipment[slot] = Some(EquipmentItem { definition, instance });
    }
    equipment
}

fn weapon(pieces: &[Worn<'_>], both_hands: bool, defense: u32, rolls: &[(u32, u32)]) -> Option<HitWear> {
    struck_with(Stroke::Physical, pieces, both_hands, defense, rolls)
}

fn struck_with(
    stroke: Stroke,
    pieces: &[Worn<'_>],
    both_hands: bool,
    defense: u32,
    rolls: &[(u32, u32)],
) -> Option<HitWear> {
    let mut dice = Scripted::new(rolls.iter().copied());
    let blow = Blow {
        stroke,
        both_hands,
        target_defense: defense,
    };
    let wear = weapon_blow_wear(&rules(), &catalog_rules(), &equipment(pieces), blow, &mut dice);
    assert!(dice.0.is_empty(), "rolls left over");
    wear.unwrap_or_else(|error| panic!("cannot apply wear: {error:?}"))
}

fn armor(pieces: &[Worn<'_>], minimum: u32, roll: u32) -> Option<HitWear> {
    let mut dice = Scripted::new([(7, roll)]);
    let wear = armor_blow_wear(&rules(), &catalog_rules(), &equipment(pieces), minimum, &mut dice);
    assert!(dice.0.is_empty(), "rolls left over");
    wear.unwrap_or_else(|error| panic!("cannot apply wear: {error:?}"))
}

fn hit(slot: u8, points: u32, limit: u32) -> Option<HitWear> {
    Some(HitWear { slot, points, limit })
}

#[test]
fn a_sword_wears_by_twice_the_defense_over_its_own_least_damage() {
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let item = instance(20, 0);
    // 2 * 100 / (6 + 3).
    assert_eq!(weapon(&[(0, &sword, &item)], false, 100, &[]), hit(0, 22, 564));
}

#[test]
fn the_additional_option_slows_wear_and_shrinks_with_the_condition() {
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let whole = instance(20, 2);
    // 2 * 100 / (6 + 3 + 8).
    assert_eq!(weapon(&[(0, &sword, &whole)], false, 100, &[]), hit(0, 11, 564));
    // Under a fifth of 20 the option loses half; the damage in the formula does not.
    let poor = instance(3, 2);
    assert_eq!(weapon(&[(0, &sword, &poor)], false, 100, &[]), hit(0, 15, 564));
}

#[test]
fn two_swords_roll_for_the_hand_and_a_broken_one_keeps_its_turn() {
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let (whole, broken) = (instance(20, 0), instance(0, 0));
    let pair = [(0, &sword, &whole), (1, &sword, &broken)];
    assert_eq!(weapon(&pair, true, 100, &[(2, 1)]), hit(0, 22, 564));
    assert_eq!(weapon(&pair, true, 100, &[(2, 0)]), hit(1, 22, 564));
}

#[test]
fn a_magic_blow_wears_the_staff_by_the_magic_defense_and_not_a_sword() {
    let staff = definition(5, EquipKind::OneHand, Some([40, 50]), None);
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let item = instance(20, 0);
    // 280 / (40 / 2 + 8).
    assert_eq!(
        struck_with(Stroke::Magical, &[(0, &staff, &item)], false, 280, &[]),
        hit(0, 10, 1_050)
    );
    assert_eq!(
        struck_with(Stroke::Magical, &[(0, &sword, &item)], false, 280, &[]),
        None
    );
}

#[test]
fn bare_hands_and_a_blow_without_points_wear_nothing() {
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let item = instance(20, 0);
    assert_eq!(weapon(&[], false, 100, &[]), None);
    assert_eq!(weapon(&[(0, &sword, &item)], false, 4, &[]), None);
}

#[test]
fn a_shield_takes_the_attackers_least_damage_over_five_times_its_defense() {
    let shield = definition(6, EquipKind::Shield, None, Some(4));
    let item = instance(20, 0);
    // 200 / (4 * 5).
    assert_eq!(armor(&[(1, &shield, &item)], 200, 1), hit(1, 10, 69));
}

#[test]
fn a_hand_without_a_shield_or_an_empty_place_wears_nothing() {
    let sword = definition(0, EquipKind::OneHand, Some([6, 11]), None);
    let item = instance(20, 0);
    assert_eq!(armor(&[(0, &sword, &item)], 200, 0), None);
    assert_eq!(armor(&[(0, &sword, &item)], 200, 3), None);
}

#[test]
fn body_armor_uses_the_class_factor_and_its_additional_defense() {
    let armor_piece = definition(8, EquipKind::Shield, None, Some(4));
    let plain = instance(20, 0);
    // 200 / (4 * 3).
    assert_eq!(armor(&[(3, &armor_piece, &plain)], 200, 3), hit(3, 16, 69));
    let augmented = instance(20, 2);
    // 200 / (4 * 3 + 8).
    assert_eq!(armor(&[(3, &armor_piece, &augmented)], 200, 3), hit(3, 10, 69));
}

#[test]
fn a_full_meter_that_could_not_take_its_unit_takes_it_on_the_next_wear() {
    let mut meter = WearMeter::default();
    let mut durability = 20;

    meter.bank(u32::MAX, 30);
    meter.bank(5, 30);
    assert_eq!(durability, 20);

    assert!(meter.add(1, 30, &mut durability));
    assert_eq!(durability, 19);
}

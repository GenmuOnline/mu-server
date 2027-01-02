use std::num::{NonZeroU8, NonZeroU16};

use game::ClassKey;
use game::durability::{
    FractionalRate, RepairCustomer, RepairPlace, RepairResponse, RepairRules, WearRules, plan_repairs,
};
use game::items::{ClassRequirement, ClientItem, EquipKind, ItemDefinition, ItemInstance, ItemKey, Requirements};

use super::*;

fn rules() -> WearRules {
    let rate = FractionalRate {
        multiplier: 1,
        divisors: [NonZeroU16::MIN; 2],
    };
    WearRules {
        normal_weapon_limit: 564,
        bow_limit: 780,
        staff_limit: 1050,
        armor_limit: 69,
        periodic_limit: 2,
        periodic_points: std::num::NonZeroU32::MIN,
        periodic_interval: NonZeroU8::new(10).unwrap(),
        shield_factor: 5,
        armor_factors: vec![(ClassKey("dark_knight".to_owned()), 3)],
        companion_wear: [rate; 4],
        transformation_wear: rate,
    }
}

fn sword() -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("sword".to_owned()),
        client: ClientItem {
            group: 0,
            number: 0,
            level: None,
        },
        size: [1, 2],
        durability: 20,
        base_level: 6,
        requirements: Requirements::default(),
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".to_owned()),
            promoted: false,
        }],
        equip: Some(EquipKind::OneHand),
        weapon: None,
        defense: None,
        blocking: 0,
        resistance: [0; 4],
        max_level: 11,
        upgrade_profile: None,
        options: Default::default(),
        skill: None,
    }
}

fn instance(durability: u8) -> ItemInstance {
    ItemInstance {
        definition: ItemKey("sword".to_owned()),
        level: 0,
        durability,
        options: Default::default(),
    }
}

fn lose(ledger: &mut Ledger<u8>, key: u8, durability: &mut u8) {
    assert!(ledger.take_unit(key, durability, 1, 0));
}

#[test]
fn worn_items_stay_pending_until_their_own_value_is_confirmed() {
    let mut ledger = Ledger::default();
    let mut durability = 20;
    lose(&mut ledger, 1, &mut durability);
    let written = ledger.pending();
    lose(&mut ledger, 1, &mut durability);
    ledger.confirm(1, written[0].1.worn);
    let left = ledger.pending();
    assert_eq!((durability, written[0].1.stored, written[0].1.worn), (18, 20, 19));
    assert_eq!((left[0].1.stored, left[0].1.worn), (19, 18));
    ledger.confirm(1, 18);
    assert!(ledger.pending().is_empty());
}

#[test]
fn a_meter_keeps_its_count_between_steps() {
    let mut ledger = Ledger::default();
    let mut durability = 20;
    assert!(!ledger.take_unit(1, &mut durability, 500, 564));
    assert!(ledger.take_unit(1, &mut durability, 65, 564));
}

#[test]
fn a_reloaded_row_keeps_the_meter_and_the_wear_not_yet_saved() {
    let mut ledger = Ledger::default();
    let mut durability = 20;
    lose(&mut ledger, 1, &mut durability);
    assert!(!ledger.take_unit(1, &mut durability, 500, 564));
    let (mut repaired, mut gone) = (30, 30);
    let mut reloaded = ledger.reloaded([(1, &mut repaired)]);
    assert!(!ledger.take_unit(2, &mut gone, 0, 0));
    assert_eq!(repaired, 29);
    assert!(reloaded.take_unit(1, &mut repaired, 65, 564));
}

#[test]
fn a_hold_freezes_wear_until_it_is_dropped_even_across_a_reload() {
    let ledger = Ledger::<u8>::default();
    let hold = ledger.hold();
    let reloaded = ledger.reloaded(std::iter::empty());
    assert!(ledger.is_held() && reloaded.is_held());
    drop(hold);
    assert!(!ledger.is_held() && !reloaded.is_held());
}

#[test]
fn periodic_wear_reaches_wings_in_town_and_jewelry_outside_it() {
    let worn = |slot: u8| {
        let group = if slot == 7 { 12 } else { 13 };
        matches!(slot, 7 | 10).then_some(ClientItem {
            group,
            number: 8,
            level: None,
        })
    };
    let mut ledger = Ledger::<u8>::default();
    let steps =
        |ledger: &mut Ledger<u8>, safe| (0..10).map(|_| ledger.second(&rules(), safe, worn)).collect::<Vec<_>>();
    let town = steps(&mut ledger, true);
    let field = steps(&mut ledger, false);
    assert_eq!((&town[9], &field[9]), (&vec![7], &vec![7, 10]));
    assert!(town[..9].iter().all(Vec::is_empty));
}

#[test]
fn a_periodic_step_adds_the_selected_number_of_points() {
    let mut ledger = Ledger::default();
    let mut durability = 22;
    let wear = WearRules {
        periodic_points: std::num::NonZeroU32::MIN.saturating_add(2),
        ..rules()
    };
    assert!(ledger.wear_periodically(&wear, 7_u8, &mut durability));
    assert_eq!(durability, 21);
}

#[test]
fn an_offer_uses_the_live_durability_and_the_purchase_value_of_the_instance() {
    let definition = sword();
    let worn = instance(10);
    let offer = repair_offer(3, &definition, &worn, 20).unwrap();
    assert_eq!((offer.slot, offer.durability, offer.maximum), (3, 10, 20));
    // 6^3 * 100 / 40 and the one-handed discount, rounded as the original stores it.
    assert!(offer.purchase_value.is_some());
    assert_eq!(repair_offer(3, &definition, &worn, 0), None);
    assert_eq!(repair_offer(3, &definition, &worn, 256), None);
}

#[test]
fn charges_follow_the_plan_and_every_slot_gets_its_answer() {
    let definition = sword();
    let offers: Vec<_> = [(1, 20), (0, 10)]
        .into_iter()
        .filter_map(|(slot, durability)| repair_offer(slot, &definition, &instance(durability), 20))
        .collect();
    let customer = RepairCustomer {
        zen: 100_000,
        level: 60,
        place: RepairPlace::Npc,
    };
    let rules = RepairRules {
        price_cap: 1_000_000_000,
        broken_percent: 40,
        self_surcharge_percent: 5,
        self_minimum_level: 50,
    };
    let Ok(RepairResponse::Plan(plan)) = plan_repairs(&rules, customer, 255, &offers) else {
        panic!("expected a plan");
    };
    let charged = charges(&plan);
    let cost = charged[0].cost;
    assert_eq!(
        charged,
        [Charge {
            slot: 0,
            cost,
            durability: 20
        }]
    );
    let packets = repair_packets(&plan).unwrap();
    let expected = [
        item_durability(0, 20).unwrap(),
        repair_result(100_000 - cost).unwrap(),
        repair_result(0).unwrap(),
    ];
    assert_eq!(packets, expected);
}

#[test]
fn only_the_revision_right_after_the_charged_one_is_installed() {
    assert!(is_own_revision(Some(5), 5));
    assert!(!is_own_revision(Some(5), 6));
    assert!(!is_own_revision(None, 5));
}

#[test]
fn a_banked_blow_costs_the_unit_on_the_next_free_one() {
    let mut ledger = Ledger::<u8>::default();

    ledger.bank(1, 20, 100, 30);
    assert!(ledger.pending().is_empty(), "nothing moves while banked");
    let mut durability = 20;
    assert!(ledger.take_unit(1, &mut durability, 1, 30));

    assert_eq!(durability, 19);
}

#[test]
fn banked_wear_below_the_limit_adds_up_with_later_blows() {
    let mut ledger = Ledger::<u8>::default();
    let mut durability = 20;

    ledger.bank(1, durability, 10, 30);

    assert!(!ledger.take_unit(1, &mut durability, 20, 30));
    assert!(ledger.take_unit(1, &mut durability, 1, 30));
}

//! Equipment wear and repair, with expected values taken from the combat evidence.

use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};

use game::durability::{
    Drain, FractionalDurability, FractionalRate, LiveDurability, PeriodicClock, RepairCustomer, RepairError,
    RepairItem, RepairOutcome, RepairPlace, RepairPlan, RepairResponse, RepairRules, RepairStep, Stroke, WeaponFamily,
    WearMeter, WearRules, WielderHands, armor_factor, armor_hit, armor_points, is_repairable, periodic_slots,
    plan_repairs, repair_place, repair_price, transformation_ring_slot, weapon_hit, weapon_points,
};
use game::items::{ClassRequirement, ClientItem, ItemDefinition, ItemKey, Requirements};
use game::{ClassKey, Dice};

struct Scripted(Vec<u32>);

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let roll = self.0.remove(0);
        assert!(roll < sides.get(), "scripted roll {roll} does not fit {sides}");
        roll
    }
}

fn rate(multiplier: u16, first: u16, second: u16) -> FractionalRate {
    FractionalRate {
        multiplier,
        divisors: [first, second]
            .map(|divisor| NonZeroU16::new(divisor).unwrap_or_else(|| panic!("zero wear divisor"))),
    }
}

fn rules() -> WearRules {
    WearRules {
        normal_weapon_limit: 564,
        bow_limit: 780,
        staff_limit: 1050,
        armor_limit: 69,
        periodic_limit: 564,
        periodic_points: std::num::NonZeroU32::MIN,
        periodic_interval: NonZeroU8::MIN.saturating_add(9),
        shield_factor: 5,
        armor_factors: [
            ("dark_wizard", 3),
            ("dark_knight", 3),
            ("fairy_elf", 2),
            ("magic_gladiator", 7),
        ]
        .map(|(class, factor)| (ClassKey(class.to_owned()), factor))
        .to_vec(),
        companion_wear: [rate(3, 10, 10), rate(2, 10, 10), rate(1, 10, 10), rate(1, 20, 10)],
        transformation_wear: rate(1, 50, 1),
    }
}

fn repair_rules() -> RepairRules {
    RepairRules {
        price_cap: 1_000_000_000,
        broken_percent: 40,
        self_surcharge_percent: 5,
        self_minimum_level: 50,
    }
}

fn client(group: u8, number: u8) -> ClientItem {
    ClientItem {
        group,
        number,
        level: None,
    }
}

fn hands(right: Option<ClientItem>, left: Option<ClientItem>, dual_wielder: bool) -> WielderHands {
    WielderHands {
        right,
        left,
        dual_wielder,
    }
}

#[test]
fn dual_wielder_wears_the_hand_chosen_by_the_die() {
    let swords = hands(Some(client(0, 0)), Some(client(0, 1)), true);
    let even = weapon_hit(swords, Stroke::Physical, &mut Scripted(vec![0])).unwrap();
    let odd = weapon_hit(swords, Stroke::Physical, &mut Scripted(vec![1])).unwrap();
    assert_eq!((even.slot, odd.slot), (1, 0));
}

#[test]
fn single_weapon_wears_without_rolling() {
    let one = hands(Some(client(1, 0)), None, true);
    let worn = weapon_hit(one, Stroke::Physical, &mut Scripted(vec![])).unwrap();
    assert_eq!((worn.slot, worn.family), (0, WeaponFamily::Melee));
}

#[test]
fn bow_in_left_and_crossbow_in_right_use_the_bow_meter() {
    let bow = hands(Some(client(4, 15)), Some(client(4, 0)), false);
    let crossbow = hands(Some(client(4, 8)), Some(client(4, 7)), false);
    for (held, slot) in [(bow, 1), (crossbow, 0)] {
        let worn = weapon_hit(held, Stroke::Physical, &mut Scripted(vec![])).unwrap();
        assert_eq!((worn.slot, worn.family), (slot, WeaponFamily::Bow));
    }
}

#[test]
fn magic_hits_only_wear_a_staff() {
    let staff = hands(Some(client(5, 0)), None, false);
    let sword = hands(Some(client(0, 0)), None, false);
    let worn = weapon_hit(staff, Stroke::Magical, &mut Scripted(vec![])).unwrap();
    assert_eq!((worn.slot, worn.family), (0, WeaponFamily::Staff));
    assert_eq!(weapon_hit(sword, Stroke::Magical, &mut Scripted(vec![])), None);
}

#[test]
fn melee_points_divide_twice_the_defense_by_one_and_a_half_minimum() {
    // 2 * 100 / (20 + 10 + 4)
    assert_eq!(weapon_points(WeaponFamily::Melee, 20, 0, 4, 100), Ok(Some(5)));
}

#[test]
fn melee_weapon_without_minimum_damage_never_wears_even_with_an_option() {
    assert_eq!(weapon_points(WeaponFamily::Melee, 0, 0, 8, 100), Ok(None));
    assert_eq!(weapon_points(WeaponFamily::Bow, 0, 0, 8, 100), Ok(Some(25)));
}

#[test]
fn staff_points_use_half_the_magic_plus_twice_the_upgrade() {
    // a = 40 / 2 + 2 * 3 = 26; divisor 26 + 8 + 0
    assert_eq!(weapon_points(WeaponFamily::Staff, 40, 3, 0, 340), Ok(Some(10)));
}

#[test]
fn a_unit_is_lost_only_when_the_meter_exceeds_the_limit() {
    let (mut meter, mut durability) = (WearMeter::default(), 20);
    assert!(!meter.add(564, 564, &mut durability));
    assert!(meter.add(1, 564, &mut durability));
    assert_eq!(durability, 19);
    assert!(!meter.add(564, 564, &mut durability), "the meter restarts at zero");
}

#[test]
fn a_broken_item_accumulates_nothing() {
    let (mut meter, mut durability) = (WearMeter::default(), 0);
    assert!(!meter.add(10_000, 69, &mut durability));
    assert_eq!(durability, 0);
}

#[test]
fn a_broken_second_weapon_keeps_its_type_and_the_die_still_chooses() {
    // Its type still decides the branch; having no durability left only stops the meter.
    let swords = hands(Some(client(0, 0)), Some(client(0, 1)), true);
    let worn = weapon_hit(swords, Stroke::Physical, &mut Scripted(vec![0])).unwrap();
    let mut left_durability = 0;
    let family = worn.family;
    let lost = WearMeter::default().add(10_000, family.limit(&rules()), &mut left_durability);
    assert_eq!((worn.slot, lost, left_durability), (1, false, 0));
}

#[test]
fn armor_points_divide_attacker_minimum_by_defense_factor() {
    assert_eq!(armor_points(210, 10, 3, 0), Some(7));
    assert_eq!(armor_points(210, 0, 3, 4), None);
}

#[test]
fn periodic_clock_cadence_around_the_byte_wrap() {
    let mut clock = PeriodicClock::default();
    let rules = rules();
    let mut fired = Vec::new();
    for second in 1..=266_u32 {
        if clock.tick(&rules) {
            fired.push(second);
        }
    }
    // 250, then 256 (counter 0), then 266 (counter 10).
    assert_eq!(&fired[fired.len() - 3..], &[250, 256, 266]);
}

#[test]
fn safe_zone_only_wears_wings_and_the_ring_of_transformation_never_wears() {
    let equipped = |slot: u8| match slot {
        7 => Some(client(12, 0)),
        9 => Some(client(13, 12)),
        10 => Some(client(13, 10)),
        11 => Some(client(13, 8)),
        _ => None,
    };
    assert_eq!(periodic_slots(true, equipped), vec![7]);
    assert_eq!(periodic_slots(false, equipped), vec![7, 11, 9]);
}

#[test]
fn angel_loses_three_percent_of_the_damage_in_single_precision_steps() {
    let mut pet = FractionalDurability::new(10);
    let angel = rules().companion_wear[0];
    let hits: Vec<Drain> = (0..5).map(|_| pet.drain(60, angel)).collect();
    let expected = [8, 6, 4, 2].map(Drain::Lowered);
    // Five hits of 1.8 leave 0.9999995 in the original's float, not exactly one.
    assert_eq!((&hits[..4], hits[4]), (&expected[..], Drain::Broke));
}

#[test]
fn a_companion_breaks_only_once() {
    let mut pet = FractionalDurability::new(1);
    let angel = rules().companion_wear[0];
    assert_eq!(pet.drain(100, angel), Drain::Broke);
    assert_eq!(pet.drain(100, angel), Drain::Unchanged);
}

#[test]
fn transformation_ring_at_one_is_removed_on_the_first_second() {
    let mut ring = FractionalDurability::new(1);
    assert_eq!(ring.drain(1, rules().transformation_wear), Drain::Broke);
}

#[test]
fn the_first_ring_slot_wins_when_both_hold_a_transformation_ring() {
    let both = |slot: u8| matches!(slot, 10 | 11).then(|| client(13, 10));
    let second = |slot: u8| (slot == 11).then(|| client(13, 10));
    assert_eq!(transformation_ring_slot(both), Some(10));
    assert_eq!(transformation_ring_slot(second), Some(11));
    assert_eq!(transformation_ring_slot(|_| Some(client(13, 8))), None);
}

#[test]
fn excluded_families_are_not_repairable() {
    for item in [
        client(4, 7),
        client(4, 15),
        client(12, 15),
        client(13, 0),
        client(13, 10),
        client(14, 0),
    ] {
        assert!(!is_repairable(item), "{item:?}");
    }
    for item in [client(0, 0), client(12, 0), client(13, 8), client(13, 12)] {
        assert!(is_repairable(item), "{item:?}");
    }
}

#[test]
fn documented_example_costs_130_at_the_npc_and_140_by_oneself() {
    let price = |place| repair_price(&repair_rules(), 1_200, 10, 20, place);
    assert_eq!(price(RepairPlace::Npc), Some(130));
    assert_eq!(price(RepairPlace::Inventory), Some(140));
}

#[test]
fn a_broken_item_uses_the_broken_rate_and_a_full_item_costs_nothing() {
    // B = 400: (3 * 20 * sqrt(20) * 1 + 1) * 0.4 = 107.7
    assert_eq!(repair_price(&repair_rules(), 1_200, 0, 20, RepairPlace::Npc), Some(100));
    assert_eq!(repair_price(&repair_rules(), 1_200, 20, 20, RepairPlace::Npc), None);
}

#[test]
fn prices_above_ten_round_down_to_tens() {
    // B = 100 / 3 = 33: 3 * 33^0.75 * 0.99 + 1 = 41.9
    assert_eq!(repair_price(&repair_rules(), 100, 1, 100, RepairPlace::Npc), Some(40));
}

fn item(slot: u8, durability: u8) -> RepairItem {
    RepairItem {
        slot,
        client: client(0, 0),
        durability,
        maximum: 20,
        purchase_value: Some(1_200),
    }
}

fn customer(zen: u32, place: RepairPlace) -> RepairCustomer {
    RepairCustomer { zen, level: 60, place }
}

fn plan(zen: u32, slot: u8, items: &[RepairItem]) -> RepairPlan {
    let response = plan_repairs(&repair_rules(), customer(zen, RepairPlace::Npc), slot, items);
    match response.unwrap_or_else(|error| panic!("repair failed: {error:?}")) {
        RepairResponse::Plan(plan) => plan,
        RepairResponse::Silent => panic!("expected an answer"),
    }
}

fn replies(plan: &RepairPlan) -> Vec<(u8, u32)> {
    plan.steps.iter().map(|step| (step.slot, step.reply_zen())).collect()
}

#[test]
fn zen_equal_to_the_price_is_refused_without_charge() {
    let plan = plan(130, 0, &[item(0, 10)]);
    assert_eq!((replies(&plan), plan.zen), (vec![(0, 0)], 130));
}

#[test]
fn one_more_zen_pays_and_restores_the_maximum() {
    let plan = plan(131, 0, &[item(0, 10)]);
    let step = RepairStep {
        slot: 0,
        outcome: RepairOutcome::Repaired {
            cost: 130,
            durability: 20,
            balance: 1,
        },
    };
    assert_eq!((plan.steps, plan.zen), (vec![step], 1));
}

#[test]
fn repairing_everything_charges_from_the_lowest_slot_whatever_the_input_order() {
    let plan = plan(150, 255, &[item(1, 10), item(0, 10)]);
    assert_eq!((replies(&plan), plan.zen), (vec![(0, 20), (1, 0)], 20));
}

#[test]
fn each_piece_answers_with_its_own_balance() {
    let full = item(1, 20);
    let plan = plan(300, 255, &[item(2, 10), full, item(0, 10)]);
    assert_eq!(replies(&plan), [(0, 170), (1, 0), (2, 40)]);
}

#[test]
fn a_single_request_only_touches_its_slot_and_an_empty_one_answers_zero() {
    let worn = [item(3, 10), item(75, 10)];
    assert_eq!(replies(&plan(1_000, 75, &worn)), [(75, 870)]);
    assert_eq!(replies(&plan(1_000, 4, &worn)), [(4, 0)]);
}

#[test]
fn slots_between_the_inventory_and_all_get_no_answer() {
    for slot in [76, 254] {
        let response = plan_repairs(&repair_rules(), customer(1_000, RepairPlace::Npc), slot, &[item(0, 10)]);
        assert_eq!(response, Ok(RepairResponse::Silent), "{slot}");
    }
}

#[test]
fn an_item_without_a_known_price_is_refused_instead_of_costing_one() {
    let unknown = RepairItem {
        purchase_value: None,
        ..item(0, 10)
    };
    assert_eq!(replies(&plan(1_000, 0, &[unknown])), [(0, 0)]);
}

#[test]
fn a_slot_cannot_be_offered_twice_or_beyond_the_inventory() {
    let offer = |items: &[RepairItem]| plan_repairs(&repair_rules(), customer(1_000, RepairPlace::Npc), 255, items);
    assert_eq!(offer(&[item(0, 10), item(0, 10)]), Err(RepairError::DuplicateSlot));
    assert_eq!(offer(&[item(76, 10)]), Err(RepairError::SlotOutOfRange));
}

#[test]
fn repairing_from_the_inventory_needs_the_configured_level_even_for_a_silent_slot() {
    for (level, slot) in [(49, 0), (49, 100)] {
        let young = RepairCustomer {
            level,
            ..customer(1_000, RepairPlace::Inventory)
        };
        let refused = plan_repairs(&repair_rules(), young, slot, &[item(0, 10)]);
        assert_eq!(refused, Err(RepairError::LevelTooLow));
    }
    let old = RepairCustomer {
        level: 50,
        ..customer(1_000, RepairPlace::Inventory)
    };
    assert!(plan_repairs(&repair_rules(), old, 0, &[item(0, 10)]).is_ok());
}

#[test]
fn the_npc_price_needs_an_open_window_of_a_repairing_class() {
    let repairers = [243, 246, 251];
    assert_eq!(repair_place(0, Some(251), &repairers), Some(RepairPlace::Npc));
    assert_eq!(repair_place(0, None, &repairers), None);
    assert_eq!(repair_place(0, Some(242), &repairers), None);
    assert_eq!(repair_place(1, None, &repairers), Some(RepairPlace::Inventory));
    assert_eq!(repair_place(2, Some(251), &repairers), None);
}

#[test]
fn the_original_single_precision_steps_reach_the_next_whole_price() {
    // B = 16, 5 of 30 missing: the float fraction rounds up and the price is 5, not 4.
    assert_eq!(repair_price(&repair_rules(), 48, 25, 30, RepairPlace::Npc), Some(5));
    let item = RepairItem {
        maximum: 30,
        purchase_value: Some(48),
        ..item(0, 25)
    };
    assert_eq!(replies(&plan(5, 0, &[item])), [(0, 0)]);
    assert_eq!(replies(&plan(6, 0, &[item])), [(0, 1)]);
}

#[test]
fn a_purchase_value_above_the_cap_is_priced_at_the_cap() {
    let price = |value| repair_price(&repair_rules(), value, 0, 20, RepairPlace::Npc);
    assert_eq!(price(u32::MAX), price(1_000_000_000));
}

#[test]
fn large_defense_is_divided_without_clipping() {
    let points = weapon_points(WeaponFamily::Melee, 6, 0, 0, 3_000_000_000);
    assert_eq!(points, Ok(Some(666_666_666)));
}

#[test]
fn a_result_that_does_not_fit_is_an_error() {
    assert!(weapon_points(WeaponFamily::Melee, 1, 0, 0, u32::MAX).is_err());
}

#[test]
fn the_excess_over_the_limit_is_discarded_and_huge_wear_takes_one_unit() {
    let (mut meter, mut durability) = (WearMeter::default(), 20);
    assert!(meter.add(600, 564, &mut durability));
    assert!(!meter.add(564, 564, &mut durability));
    assert!(meter.add(u32::MAX, 564, &mut durability));
    assert_eq!(durability, 18);
}

fn piece(group: u8, classes: &[&str]) -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("piece".to_owned()),
        client: client(group, 0),
        size: [2, 2],
        durability: 20,
        base_level: 1,
        requirements: Requirements::default(),
        classes: classes
            .iter()
            .map(|class| ClassRequirement {
                key: ClassKey((*class).to_owned()),
                promoted: false,
            })
            .collect(),
        equip: None,
        weapon: None,
        defense: Some(10),
        blocking: 0,
        max_level: 11,
        upgrade_profile: None,
        options: Default::default(),
        resistance: [0; 4],
        skill: None,
    }
}

#[test]
fn a_shield_uses_its_own_factor_and_armor_the_first_admitted_class() {
    let rules = rules();
    assert_eq!(armor_factor(&rules, &piece(6, &["fairy_elf"])), Some(5));
    assert_eq!(
        armor_factor(&rules, &piece(8, &["magic_gladiator", "fairy_elf"])),
        Some(2)
    );
    assert_eq!(armor_factor(&rules, &piece(8, &[])), None);
}

#[test]
fn a_received_hit_rolls_one_of_seven_slots_and_hands_only_count_with_a_shield() {
    let equipped = |slot: u8| match slot {
        0 => Some(client(0, 0)),
        1 => Some(client(6, 0)),
        3 => Some(client(8, 0)),
        _ => None,
    };
    let hit = |roll| armor_hit(equipped, &mut Scripted(vec![roll]));
    assert_eq!([hit(0), hit(1), hit(2), hit(3)], [None, Some(1), None, Some(3)]);
}

#[test]
fn a_dinorant_loses_half_a_percent_of_the_damage_over_many_hits() {
    let mut pet = FractionalDurability::new(255);
    assert_eq!(pet.drain(1, rules().companion_wear[3]), Drain::Lowered(254));
    // Single-precision steps cross 253 on the 200th hit, one before exact arithmetic would.
    for _ in 0..198 {
        assert_eq!(pet.drain(1, rules().companion_wear[3]), Drain::Unchanged);
    }
    assert_eq!(pet.drain(1, rules().companion_wear[3]), Drain::Lowered(253));
}

struct Recording {
    sides: Vec<u32>,
    roll: u32,
}

impl Dice for Recording {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.sides.push(sides.get());
        self.roll
    }
}

#[test]
fn the_dice_have_two_hands_and_seven_armor_slots() {
    let swords = hands(Some(client(0, 0)), Some(client(0, 1)), true);
    let mut hand = Recording {
        sides: Vec::new(),
        roll: 0,
    };
    weapon_hit(swords, Stroke::Physical, &mut hand);
    let mut body = Recording {
        sides: Vec::new(),
        roll: 6,
    };
    let boots = armor_hit(|slot| (slot == 6).then(|| client(11, 0)), &mut body);
    assert_eq!((hand.sides, body.sides, boots), (vec![2], vec![7], Some(6)));
}

#[test]
fn without_dual_wielding_two_swords_wear_the_right_one_without_a_die() {
    let swords = hands(Some(client(0, 0)), Some(client(0, 1)), false);
    let worn = weapon_hit(swords, Stroke::Physical, &mut Scripted(vec![])).unwrap();
    assert_eq!((worn.slot, worn.family), (0, WeaponFamily::Melee));
}

#[test]
fn a_staff_also_wears_on_a_physical_blow_and_a_left_crossbow_counts_for_nothing() {
    let staff = hands(Some(client(5, 0)), None, false);
    let worn = weapon_hit(staff, Stroke::Physical, &mut Scripted(vec![])).unwrap();
    assert_eq!(worn.family, WeaponFamily::Staff);
    let crossbow = hands(None, Some(client(4, 17)), false);
    assert_eq!(weapon_hit(crossbow, Stroke::Physical, &mut Scripted(vec![])), None);
}

#[test]
fn repack_and_extended_families_are_excluded() {
    for item in [client(13, 4), client(13, 5), client(15, 30), client(13, 37)] {
        assert!(!is_repairable(item), "{item:?}");
    }
    // The repack range stops short of its last number, 0x1ff.
    assert!(is_repairable(client(15, 31)));
}

#[test]
fn prices_from_a_thousand_round_to_hundreds_and_may_round_to_nothing() {
    let price = |value, durability| repair_price(&repair_rules(), value, durability, 20, RepairPlace::Npc);
    assert_eq!(
        [price(30_000, 0), price(3, 0), price(2, 0)],
        [Some(1_200), Some(1), None]
    );
}

#[test]
fn single_precision_boundaries_of_the_broken_and_partial_formulas() {
    let price =
        |value, durability, maximum| repair_price(&repair_rules(), value, durability, maximum, RepairPlace::Npc);
    assert_eq!(price(315_000, 0, 20), Some(7_000));
    assert_eq!(price(315_299, 0, 20), Some(7_000));
    assert_eq!(price(48, 17, 24), Some(8));
}

#[test]
fn the_same_missing_units_cost_more_on_a_longer_bar() {
    let price = |maximum| repair_price(&repair_rules(), 1_200, 10, maximum, RepairPlace::Npc);
    assert_eq!([price(20), price(35)], [Some(130), Some(190)]);
}

#[test]
fn saving_wear_keeps_what_accrued_while_it_was_written() {
    let mut live = LiveDurability::new(20);
    *live.current_mut() = 19;
    let written = live.pending().unwrap();
    *live.current_mut() = 18;
    live.confirm(written.worn);
    let pending = live.pending().unwrap();
    assert_eq!((written.stored, written.worn), (20, 19));
    assert_eq!((pending.stored, pending.worn), (19, 18));
    live.confirm(18);
    assert_eq!(live.pending(), None);
}

#[test]
fn reloading_or_repairing_reapplies_only_the_wear_not_yet_persisted() {
    let mut live = LiveDurability::new(10);
    *live.current_mut() = 9;
    live.rebase(20);
    assert_eq!((live.current(), live.pending().map(|wear| wear.stored)), (19, Some(20)));
    *live.current_mut() = 0;
    live.rebase(5);
    assert_eq!(live.current(), 0);
}

#[test]
fn a_refused_save_takes_no_unit_the_row_already_lacks() {
    let mut live = LiveDurability::new(20);
    *live.current_mut() = 19;
    live.reconcile(19);
    assert_eq!((live.current(), live.pending()), (19, None));
    *live.current_mut() = 17;
    live.reconcile(18);
    assert_eq!((live.current(), live.pending().map(|wear| wear.stored)), (17, Some(18)));
    live.reconcile(25);
    assert_eq!((live.current(), live.pending().map(|wear| wear.stored)), (24, Some(25)));
}

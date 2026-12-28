use std::collections::BTreeMap;

use game::WeaponReach;
use game::inventory::equipment::EquipmentItem;
use game::items::{
    ClientItem, DurabilityRules, EquipKind, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements, Weapon,
};
use game::{ClassCombat, CombatAttributes, CombatRules, CountedHands, DamageRange, Substitutions};
use std::num::NonZeroU16;

fn nz(value: u16) -> NonZeroU16 {
    let Some(value) = NonZeroU16::new(value) else {
        panic!("divisors are not zero");
    };
    value
}

fn rules(damage_uses_agility: bool, damage: [u16; 2], defense_dodge: [u16; 2], speeds: [u16; 2]) -> CombatRules {
    CombatRules {
        damage_uses_agility,
        damage_divisors: damage.map(nz),
        defense_agility_divisor: nz(defense_dodge[0]),
        dodge_agility_divisor: nz(defense_dodge[1]),
        attack_speed_agility_divisor: nz(speeds[0]),
        magic_speed_agility_divisor: nz(speeds[1]),
        interval_uses_magic_speed: false,
        dual_wield_percent: None,
        set_first_slot: 2,
        set_numbers: Vec::new(),
    }
}

fn class(rules: CombatRules, initial: [u16; 2], growth: [f32; 6], bp_weights: [u32; 5]) -> ClassCombat {
    let [
        health,
        mana,
        health_per_level,
        mana_per_level,
        health_per_vitality,
        mana_per_energy,
    ] = growth;
    ClassCombat {
        rules,
        initial_vitality: initial[0],
        initial_energy: initial[1],
        health,
        mana,
        health_per_level,
        mana_per_level,
        health_per_vitality,
        mana_per_energy,
        bp_weights,
    }
}

fn knight() -> ClassCombat {
    let mut rules = rules(false, [7, 4], [3, 3], [15, 20]);
    rules.dual_wield_percent = Some(55);
    class(rules, [25, 10], [110.0, 20.0, 2.0, 0.5, 3.0, 1.0], [15, 20, 30, 100, 0])
}

fn wizard() -> ClassCombat {
    let mut rules = rules(false, [8, 4], [4, 3], [20, 10]);
    rules.interval_uses_magic_speed = true;
    class(rules, [15, 30], [60.0, 60.0, 1.0, 2.0, 2.0, 2.0], [20, 30, 30, 20, 0])
}

fn elf() -> ClassCombat {
    class(
        rules(true, [7, 4], [10, 4], [50, 50]),
        [20, 15],
        [80.0, 30.0, 1.0, 1.5, 2.0, 1.5],
        [30, 20, 30, 20, 0],
    )
}

fn gladiator() -> ClassCombat {
    let mut rules = rules(false, [7, 4], [4, 3], [15, 20]);
    rules.dual_wield_percent = Some(55);
    rules.set_first_slot = 3;
    rules.set_numbers = vec![15, 20];
    class(rules, [26, 26], [110.0, 60.0, 1.0, 1.0, 3.0, 2.0], [20, 25, 30, 15, 0])
}

fn stats(level: u16, strength: u16, agility: u16, vitality: u16, energy: u16) -> Requirements {
    Requirements {
        level,
        strength,
        agility,
        vitality,
        energy,
        command: 0,
    }
}

fn durability_rules() -> DurabilityRules {
    DurabilityRules {
        normal_bonus: [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44],
        excellent_bonus: 15,
    }
}

type Piece = (ItemDefinition, ItemInstance);

fn piece(group: u8, number: u8, durability: u8) -> Piece {
    let key = ItemKey(format!("item_{group}_{number}"));
    let definition = ItemDefinition {
        key: key.clone(),
        client: ClientItem {
            group,
            number,
            level: None,
        },
        size: [1, 1],
        durability,
        base_level: 6,
        requirements: Requirements::default(),
        classes: Vec::new(),
        equip: None,
        weapon: None,
        defense: None,
        blocking: 0,
        max_level: 15,
        upgrade_profile: None,
        options: [
            OptionKind::Luck,
            OptionKind::Additional,
            OptionKind::Excellent,
            OptionKind::WingSpecial,
        ]
        .into(),
        resistance: [0; 4],
        skill: None,
    };
    let instance = ItemInstance {
        definition: key,
        level: 0,
        durability,
        options: BTreeMap::new(),
    };
    (definition, instance)
}

fn weapon((group, number): (u8, u8), damage: [u16; 2], attack_speed: u16, durability: u8, kind: EquipKind) -> Piece {
    let mut piece = piece(group, number, durability);
    piece.0.weapon = Some(Weapon { damage, attack_speed });
    piece.0.equip = Some(kind);
    piece
}

fn kris() -> Piece {
    weapon((0, 0), [6, 11], 50, 20, EquipKind::OneHand)
}
fn small_axe() -> Piece {
    weapon((1, 0), [1, 6], 20, 18, EquipKind::OneHand)
}
fn short_bow() -> Piece {
    weapon((4, 0), [3, 5], 30, 20, EquipKind::Bow)
}
fn arrows(level: u8) -> Piece {
    let mut arrows = piece(4, 15, 255);
    arrows.0.equip = Some(EquipKind::Arrow);
    arrows.1.level = level;
    arrows
}

fn option(mut piece: Piece, kind: OptionKind, grade: u8) -> Piece {
    piece.1.options.insert(kind, grade);
    piece
}

fn worn<'a>(pieces: &[(usize, &'a Piece)]) -> [Option<EquipmentItem<'a>>; 12] {
    let mut equipment = [None; 12];
    for &(slot, piece) in pieces {
        equipment[slot] = Some(EquipmentItem {
            definition: &piece.0,
            instance: &piece.1,
        });
    }
    equipment
}

fn of(class: &ClassCombat, stats: Requirements, pieces: &[(usize, &Piece)]) -> CombatAttributes {
    match CombatAttributes::of(class, stats, &worn(pieces), &durability_rules()) {
        Ok(attributes) => attributes,
        Err(error) => panic!("{error}"),
    }
}

fn knight_stats() -> Requirements {
    stats(1, 28, 20, 25, 10)
}

#[test]
fn a_new_knight_without_a_weapon_matches_the_reference() {
    let got = of(&knight(), knight_stats(), &[]);
    assert_eq!((got.right_hand, got.left_hand), ([4, 7], [4, 7]));
    assert_eq!((got.attack_rating, got.defense, got.dodge), (42, 3, 6));
    assert_eq!((got.max_health, got.max_mana, got.max_ag), (110.0, 20.0, 25));
}

#[test]
fn the_values_keep_the_level_they_were_calculated_for() {
    assert_eq!(of(&knight(), stats(37, 28, 20, 25, 10), &[]).level, 37);
}

#[test]
fn a_new_wizard_has_physical_and_magic_damage() {
    let got = of(&wizard(), stats(1, 18, 18, 15, 30), &[]);
    assert_eq!((got.right_hand, got.magic_damage), ([2, 4], [3, 7]));
}

#[test]
fn an_elf_base_bow_damage_differs_from_the_damage_with_a_short_bow() {
    let bow = short_bow();
    let arrow = arrows(0);
    let elf_stats = stats(1, 22, 25, 20, 15);
    // A plain (4,x) bow with zero damage shows the Dexterity-only base.
    let empty_bow = weapon((4, 0), [0, 0], 0, 20, EquipKind::Bow);
    assert_eq!(of(&elf(), elf_stats, &[(1, &empty_bow), (0, &arrow)]).left_hand, [3, 6]);
    assert_eq!(of(&elf(), elf_stats, &[(1, &bow), (0, &arrow)]).left_hand, [6, 11]);
    assert_eq!(of(&elf(), elf_stats, &[]).right_hand, [6, 11]);
}

#[test]
fn level_one_and_two_arrows_add_three_and_five_percent_plus_one() {
    let bow = short_bow();
    let elf_stats = stats(1, 22, 200, 20, 15);
    let one = arrows(1);
    let two = arrows(2);
    // Without the arrow bonus the bow hand is 31-55.
    assert_eq!(of(&elf(), elf_stats, &[(1, &bow), (0, &one)]).left_hand, [32, 57]);
    assert_eq!(of(&elf(), elf_stats, &[(1, &bow), (0, &two)]).left_hand, [33, 58]);
}

#[test]
fn kris_and_small_axe_change_damage_and_speed() {
    let knight_26 = stats(1, 28, 26, 25, 10);
    let kris = kris();
    let axe = small_axe();
    let with_kris = of(&knight(), knight_26, &[(0, &kris)]);
    assert_eq!((with_kris.right_hand, with_kris.attack_speed), ([10, 18], 51));
    assert_eq!(with_kris.left_hand, [4, 7]);
    let with_axe = of(&knight(), knight_26, &[(0, &axe)]);
    assert_eq!((with_axe.right_hand, with_axe.attack_speed), ([5, 13], 21));
    let bare = of(&knight(), knight_26, &[]);
    assert_eq!((bare.right_hand, bare.attack_speed), ([4, 7], 1));
}

#[test]
fn two_weapons_keep_55_percent_per_hand_and_average_speed() {
    let kris = kris();
    let axe = small_axe();
    let got = of(&knight(), stats(1, 28, 26, 25, 10), &[(0, &kris), (1, &axe)]);
    assert_eq!((got.right_hand, got.left_hand), ([5, 9], [2, 7]));
    assert_eq!(got.attack_speed, 1 + (50 + 20) / 2);
}

fn excellent_kris() -> Piece {
    option(kris(), OptionKind::Excellent, 0x04)
}

#[test]
fn an_excellent_speed_kris_adds_seven_before_and_after_the_interval() {
    let kris = excellent_kris();
    let got = of(&knight(), stats(20, 56, 56, 25, 10), &[(0, &kris)]);
    assert_eq!(got.right_hand, [44, 55]);
    assert_eq!((got.attack_interval_speed, got.attack_speed), (60, 67));
}

#[test]
fn durability_ten_lowers_only_the_excellent_kris() {
    let mut excellent = excellent_kris();
    excellent.1.durability = 10;
    let mut plain = kris();
    plain.1.durability = 10;
    let at_56 = stats(20, 56, 56, 25, 10);
    assert_eq!(of(&knight(), at_56, &[(0, &excellent)]).right_hand, [34, 43]);
    assert_eq!(of(&knight(), at_56, &[(0, &plain)]).right_hand, [14, 25]);
}

#[test]
fn a_broken_weapon_loses_damage_and_speed() {
    let mut kris = kris();
    kris.1.durability = 0;
    let got = of(&knight(), knight_stats(), &[(0, &kris)]);
    assert_eq!((got.right_hand, got.attack_speed), ([4, 7], 1));
}

#[test]
fn excellent_weapon_bits_add_level_bonus_percent_and_rate() {
    let kris = option(kris(), OptionKind::Excellent, 0x38);
    let got = of(&knight(), stats(40, 28, 26, 25, 10), &[(0, &kris)]);
    // Weapon 6-11 becomes 36-41; hand 40-48; +2 (level/20) then +2% of each end.
    assert_eq!(got.right_hand, [42, 51]);
    assert_eq!(got.excellent_rate, 10);
}

#[test]
fn additional_and_luck_options_add_damage_and_critical_rate() {
    let kris = option(option(kris(), OptionKind::Additional, 2), OptionKind::Luck, 1);
    let got = of(&knight(), stats(1, 28, 26, 25, 10), &[(0, &kris)]);
    assert_eq!((got.right_hand, got.critical_rate), ([18, 26], 4));
}

fn armor(group: u8, number: u8, defense: u16) -> Piece {
    let mut armor = piece(group, number, 30);
    armor.0.defense = Some(defense);
    armor
}

fn set(level: u8) -> [Piece; 5] {
    [7, 8, 9, 10, 11].map(|group| {
        let mut piece = armor(group, 5, 10);
        piece.1.level = level;
        piece
    })
}

fn wear_set(set: &[Piece; 5]) -> Vec<(usize, &Piece)> {
    set.iter()
        .enumerate()
        .map(|(index, piece)| (index + 2, piece))
        .collect()
}

#[test]
fn a_complete_set_raises_dodge_and_defense_is_halved() {
    let plain = set(0);
    let got = of(&knight(), knight_stats(), &wear_set(&plain));
    // 20/3 = 6 dodge, +0; defense (6 + 50) * 10 / 20.
    assert_eq!((got.dodge, got.defense), (6, 28));
    let mixed = [
        armor(7, 5, 10),
        armor(8, 5, 10),
        armor(9, 6, 10),
        armor(10, 5, 10),
        armor(11, 5, 10),
    ];
    let knight_60 = stats(1, 28, 60, 25, 10);
    assert_eq!(of(&knight(), knight_60, &wear_set(&mixed)).dodge, 20);
    assert_eq!(of(&knight(), knight_60, &wear_set(&plain)).dodge, 22);
}

#[test]
fn five_plus_ten_pieces_add_a_twentieth_and_plus_eleven_a_tenth() {
    // Each +10 piece has 10 + 30 + 1 = 41 defense; each +11 piece 10 + 33 + 3 = 46.
    let ten = set(10);
    let eleven = set(11);
    let knight_60 = stats(1, 28, 60, 25, 10);
    let base = 20 + 5 * 41;
    assert_eq!(
        of(&knight(), knight_60, &wear_set(&ten)).defense,
        (base + base / 20) / 2
    );
    let base = 20 + 5 * 46;
    assert_eq!(
        of(&knight(), knight_60, &wear_set(&eleven)).defense,
        (base + base / 10) / 2
    );
}

#[test]
fn a_magic_gladiator_set_skips_the_helm_and_needs_number_15_or_20() {
    let pieces = [8, 9, 10, 11].map(|group| armor(group, 15, 10));
    let worn: Vec<_> = pieces.iter().enumerate().map(|(i, p)| (i + 3, p)).collect();
    assert_eq!(of(&gladiator(), stats(1, 26, 60, 26, 26), &worn).dodge, 22);
    let wrong = [8, 9, 10, 11].map(|group| armor(group, 5, 10));
    let worn: Vec<_> = wrong.iter().enumerate().map(|(i, p)| (i + 3, p)).collect();
    assert_eq!(of(&gladiator(), stats(1, 26, 60, 26, 26), &worn).dodge, 20);
}

#[test]
fn shield_adds_blocking_defense_and_additional_blocking() {
    let mut shield = piece(6, 0, 22);
    shield.0.equip = Some(EquipKind::Shield);
    shield.0.defense = Some(1);
    shield.0.blocking = 3;
    let shield = option(shield, OptionKind::Additional, 1);
    let got = of(&knight(), knight_stats(), &[(1, &shield)]);
    assert_eq!((got.dodge, got.defense), (6 + 3 + 5, 3));
}

#[test]
fn excellent_armor_adds_health_mana_blocking_reduction_and_reflect() {
    let armor = option(armor(8, 5, 10), OptionKind::Excellent, 0x3e);
    let got = of(&knight(), stats(1, 28, 60, 25, 10), &[(3, &armor)]);
    assert_eq!((got.max_health, got.max_mana), (114.0, 20.0));
    assert_eq!((got.damage_reduction, got.damage_reflect), (4, 5));
    assert_eq!(got.dodge, 22);
}

#[test]
fn maxima_grow_with_level_stats_and_wings() {
    let got = of(&knight(), stats(11, 28, 20, 35, 20), &[]);
    assert_eq!((got.max_health, got.max_mana, got.max_ag), (160.0, 35.0, 38));
    let mut wings = piece(12, 5, 200);
    wings.1.level = 2;
    wings.0.equip = Some(EquipKind::Wings);
    let wings = option(wings, OptionKind::WingSpecial, 0x03);
    let got = of(&knight(), knight_stats(), &[(7, &wings)]);
    assert_eq!((got.max_health, got.max_mana), (170.0, 80.0));
}

#[test]
fn guardian_angel_dinorant_and_transformation_ring_add_resources() {
    let angel = piece(13, 0, 255);
    assert_eq!(of(&knight(), knight_stats(), &[(8, &angel)]).max_health, 160.0);
    let dinorant = option(piece(13, 3, 255), OptionKind::Additional, 6);
    let got = of(&knight(), knight_stats(), &[(8, &dinorant)]);
    assert_eq!((got.max_ag, got.attack_speed), (75, 1 + 5));
    let mut ring = piece(13, 10, 200);
    ring.1.level = 5;
    assert_eq!(of(&knight(), knight_stats(), &[(10, &ring)]).max_health, 132.0);
}

#[test]
fn resistances_take_the_highest_column_times_level_of_the_jewellery() {
    let mut first = piece(13, 8, 50);
    first.0.resistance = [1, 0, 0, 0];
    first.1.level = 3;
    let mut second = first.clone();
    second.1.level = 1;
    let mut fire = piece(13, 13, 50);
    fire.0.resistance = [0, 0, 0, 1];
    fire.1.level = 2;
    let got = of(&knight(), knight_stats(), &[(10, &first), (11, &second), (9, &fire)]);
    assert_eq!(got.resistances, [3, 0, 0, 2]);
    first.1.durability = 0;
    assert_eq!(of(&knight(), knight_stats(), &[(10, &first)]).resistances, [0; 4]);
}

#[test]
fn a_wizard_interval_uses_twice_the_magic_speed_and_magic_additional_is_on_the_staff() {
    let staff = option(
        weapon((5, 0), [3, 4], 20, 14, EquipKind::OneHand),
        OptionKind::Additional,
        3,
    );
    let got = of(&wizard(), stats(1, 18, 40, 15, 30), &[(0, &staff)]);
    assert_eq!(got.magic_damage, [15, 19]);
    assert_eq!(
        (got.attack_speed, got.magic_speed, got.attack_interval_speed),
        (22, 24, 48)
    );
}

#[test]
fn an_instance_of_another_definition_is_rejected() {
    let kris = kris();
    let axe = small_axe();
    let mismatched = (kris.0, axe.1);
    let result = CombatAttributes::of(
        &knight(),
        knight_stats(),
        &worn(&[(0, &mismatched)]),
        &durability_rules(),
    );
    assert!(result.is_err());
}

#[test]
fn large_bp_weights_do_not_overflow_the_ag_sum() {
    let mut knight = knight();
    // 28 * 100_000_000 + 20 * 74_748_365 is 4_294_967_300, just over u32.
    knight.bp_weights = [100_000_000, 74_748_365, 0, 0, 0];
    assert_eq!(of(&knight, knight_stats(), &[]).max_ag, 65_535);
    knight.bp_weights = [u32::MAX; 5];
    let dinorant = option(piece(13, 3, 255), OptionKind::Additional, 2);
    let huge = stats(1, u16::MAX, u16::MAX, u16::MAX, u16::MAX);
    assert_eq!(of(&knight, huge, &[(8, &dinorant)]).max_ag, 65_535);
}

#[test]
fn the_thirty_percent_threshold_is_the_original_float_product() {
    // A +13 Small Axe has 50 durability and 50 * 0.3f is slightly above 15.
    let mut axe = small_axe();
    axe.1.level = 13;
    let strong = stats(1, 70, 20, 25, 10);
    axe.1.durability = 16;
    assert_eq!(of(&knight(), strong, &[(0, &axe)]).right_hand, [48, 59]);
    axe.1.durability = 15;
    assert_eq!(of(&knight(), strong, &[(0, &axe)]).right_hand, [43, 54]);
}

#[test]
fn a_set_cannot_start_outside_the_helm_or_armor_slot() {
    let mut wings = armor(12, 5, 30);
    wings.0.equip = Some(EquipKind::Wings);
    let knight_60 = stats(1, 28, 60, 25, 10);
    let plain = of(&knight(), knight_60, &[(7, &wings)]);
    for first in [0, 1, 4, 7, 255] {
        let mut broken = knight();
        broken.rules.set_first_slot = first;
        let got = of(&broken, knight_60, &[(7, &wings)]);
        assert_eq!((got.defense, got.dodge), (plain.defense, plain.dodge), "slot {first}");
    }
}

#[test]
fn only_the_first_sixteen_shields_apply_their_excellent_options() {
    let shield = |number, durability| {
        let mut shield = piece(6, number, 22);
        shield.0.equip = Some(EquipKind::Shield);
        shield.1.durability = durability;
        option(shield, OptionKind::Excellent, 0x28)
    };
    let effect = |shield: &Piece| {
        let got = of(&knight(), knight_stats(), &[(1, shield)]);
        (got.max_health, got.damage_reduction)
    };
    assert_eq!(effect(&shield(15, 22)), (114.0, 4));
    assert_eq!(effect(&shield(16, 22)), (110.0, 0));
    assert_eq!(effect(&shield(15, 0)), (110.0, 0));
}

#[test]
fn the_counted_hand_follows_the_item_type_even_when_it_is_broken() {
    let mut broken = kris();
    broken.1.durability = 0;
    let knight_26 = stats(1, 28, 26, 25, 10);
    let bare = of(&knight(), knight_26, &[]);
    let with_broken = of(&knight(), knight_26, &[(0, &broken)]);
    assert_eq!((bare.right_hand, with_broken.right_hand), ([4, 7], [4, 7]));
    assert_eq!(bare.counted_hands, CountedHands::Left);
    assert_eq!(with_broken.counted_hands, CountedHands::Right);
}

#[test]
fn bows_crossbows_staffs_and_pairs_count_their_hands() {
    let counted = |class: &ClassCombat, pieces: &[(usize, &Piece)]| of(class, knight_stats(), pieces).counted_hands;
    let bow = short_bow();
    let crossbow = weapon((4, 8), [1, 2], 30, 20, EquipKind::OneHand);
    let arrow = arrows(0);
    let staff = weapon((5, 0), [3, 4], 20, 14, EquipKind::OneHand);
    let kris = kris();
    let axe = small_axe();
    let shield = piece(6, 0, 22);
    assert_eq!(counted(&elf(), &[(0, &arrow), (1, &bow)]), CountedHands::Left);
    assert_eq!(counted(&elf(), &[(0, &crossbow)]), CountedHands::Right);
    assert_eq!(counted(&elf(), &[(0, &arrow)]), CountedHands::Left);
    assert_eq!(counted(&wizard(), &[(0, &staff)]), CountedHands::Right);
    assert_eq!(counted(&knight(), &[(1, &shield)]), CountedHands::Left);
    assert_eq!(counted(&knight(), &[(0, &kris), (1, &axe)]), CountedHands::Both);
    assert_eq!(counted(&gladiator(), &[(0, &kris), (1, &axe)]), CountedHands::Both);
    // Classes without the two-weapon rule keep the right hand.
    assert_eq!(counted(&elf(), &[(0, &kris), (1, &axe)]), CountedHands::Right);
}

/// The original adds `stat * double` terms in order and truncates the sum.
#[test]
fn max_ag_is_the_truncated_double_sum_of_the_original() {
    let max_ag = |class: ClassCombat, stats| of(&class, stats, &[]).max_ag;
    assert_eq!(max_ag(wizard(), stats(1, 18, 223, 15, 30)), 80);
    assert_eq!(max_ag(elf(), stats(1, 22, 25, 218, 15)), 79);
    // This one depends on the 53-bit precision: a 64-bit x87 sum gives 44.
    assert_eq!(max_ag(gladiator(), stats(1, 129, 26, 26, 26)), 43);
}

#[test]
fn wear_tiers_of_a_durability_of_thirty_five() {
    let knight_stats = knight_stats();
    for (current, hand) in [(6, [9, 17]), (7, [11, 21]), (17, [12, 23]), (18, [14, 27])] {
        let mut sword = weapon((0, 0), [10, 20], 20, 35, EquipKind::OneHand);
        sword.1.durability = current;
        assert_eq!(
            of(&knight(), knight_stats, &[(0, &sword)]).right_hand,
            hand,
            "{current}"
        );
    }
}

#[test]
fn an_exact_thirty_percent_of_fifty_or_two_hundred_and_ten_loses_thirty_percent() {
    let mut sword = weapon((0, 0), [10, 20], 20, 50, EquipKind::OneHand);
    sword.1.durability = 15;
    assert_eq!(of(&knight(), knight_stats(), &[(0, &sword)]).right_hand, [11, 21]);
    let mut wings = armor(12, 5, 30);
    wings.0.equip = Some(EquipKind::Wings);
    wings.0.durability = 210;
    wings.1.durability = 63;
    // Agility 20 gives 6, plus 30 - 9 from the wings, then halved.
    assert_eq!(of(&knight(), knight_stats(), &[(7, &wings)]).defense, 13);
}

/// The original multiplies by the float 0.03: 100 gains 3, not 4.
#[test]
fn level_one_arrows_on_an_end_of_one_hundred_add_three() {
    let bow = weapon((4, 0), [0, 50], 30, 20, EquipKind::Bow);
    let arrow = arrows(1);
    let got = of(&elf(), stats(1, 22, 200, 20, 15), &[(1, &bow), (0, &arrow)]);
    assert_eq!(got.left_hand, [29, 103]);
}

#[test]
fn level_one_and_two_bolts_raise_the_crossbow_hand() {
    let crossbow = weapon((4, 8), [1, 2], 30, 20, EquipKind::OneHand);
    let elf_stats = stats(1, 22, 200, 20, 15);
    for (level, hand) in [(0, [29, 52]), (1, [30, 54]), (2, [31, 55])] {
        let mut bolts = piece(4, 7, 255);
        bolts.1.level = level;
        let got = of(&elf(), elf_stats, &[(0, &crossbow), (1, &bolts)]);
        assert_eq!(got.right_hand, hand, "level {level}");
    }
}

#[test]
fn a_broken_piece_still_completes_its_set() {
    let mut pieces = set(0);
    pieces[2].1.durability = 0;
    let got = of(&knight(), stats(1, 28, 60, 25, 10), &wear_set(&pieces));
    assert_eq!(got.dodge, 22);
}

#[test]
fn only_eight_excellent_pieces_count_and_the_shield_comes_last() {
    let reducing = option(armor(8, 5, 10), OptionKind::Excellent, 0x08);
    let mut shield = piece(6, 0, 22);
    shield.0.equip = Some(EquipKind::Shield);
    let shield = option(shield, OptionKind::Excellent, 0x04);
    let mut worn = vec![(1, &shield)];
    worn.extend([2, 3, 4, 5, 6, 8, 10].map(|slot| (slot, &reducing)));
    let got = of(&knight(), knight_stats(), &worn);
    assert_eq!((got.damage_reduction, got.damage_reflect), (28, 5));
    worn.push((11, &reducing));
    let got = of(&knight(), knight_stats(), &worn);
    assert_eq!((got.damage_reduction, got.damage_reflect), (32, 0));
}

#[test]
fn the_ag_maximum_stops_at_the_largest_value_a_packet_carries() {
    let mut knight = knight();
    knight.bp_weights = [100, 0, 0, 0, 0];
    let maximum = |strength| of(&knight, stats(1, strength, 20, 25, 10), &[]).max_ag;
    assert_eq!((maximum(65_534), maximum(65_535)), (65_534, 65_535));
    let dinorant = option(piece(13, 3, 255), OptionKind::Additional, 2);
    let with_dinorant = of(&knight, stats(1, 65_500, 20, 25, 10), &[(8, &dinorant)]);
    assert_eq!(with_dinorant.max_ag, 65_535);
}

#[test]
fn health_and_mana_maxima_stop_at_the_largest_value_a_packet_carries() {
    let mut knight = knight();
    knight.health_per_level = 1_000.0;
    knight.mana_per_level = 1_000.0;
    let got = of(&knight, stats(400, 28, 20, 25, 10), &[]);
    assert_eq!((got.max_health, got.max_mana), (65_535.0, 65_535.0));
}

#[test]
fn an_extreme_weapon_share_does_not_wrap_the_damage_range() {
    let mut knight = knight();
    knight.rules.dual_wield_percent = Some(u16::MAX);
    let axe = weapon((1, 0), [6, u16::MAX], 20, 18, EquipKind::OneHand);
    let got = of(&knight, knight_stats(), &[(0, &axe), (1, &axe)]);
    assert_eq!(got.right_hand, [6_553, 42_952_949]);
    assert_eq!(got.left_hand, got.right_hand);
}

#[test]
fn bows_and_crossbows_use_the_long_reach() {
    let reach = |pieces: &[(usize, &Piece)]| of(&elf(), knight_stats(), pieces).reach;
    let plain = |number| weapon(number, [1, 2], 20, 20, EquipKind::OneHand);
    let arrow = arrows(0);
    for number in [0, 6, 17, 20, 21] {
        assert_eq!(
            reach(&[(0, &arrow), (1, &plain((4, number)))]),
            WeaponReach::Bow,
            "bow 4,{number}"
        );
    }
    for number in [8, 14, 16, 18] {
        assert_eq!(
            reach(&[(0, &plain((4, number)))]),
            WeaponReach::Crossbow,
            "crossbow 4,{number}"
        );
    }
}

#[test]
fn the_reach_of_a_weapon_follows_its_item_type() {
    let reach = |pieces: &[(usize, &Piece)]| of(&elf(), knight_stats(), pieces).reach;
    let plain = |number| weapon(number, [1, 2], 20, 20, EquipKind::OneHand);
    let arrow = arrows(0);
    let mut broken = plain((4, 8));
    broken.1.durability = 0;
    assert_eq!(reach(&[(0, &broken)]), WeaponReach::Crossbow);
    assert_eq!(reach(&[(0, &plain((3, 0)))]), WeaponReach::Spear);
    assert_eq!(reach(&[(0, &plain((0, 0)))]), WeaponReach::Hand);
    assert_eq!(reach(&[(0, &arrow)]), WeaponReach::Hand, "arrows alone");
    assert_eq!(
        reach(&[(1, &plain((3, 0)))]),
        WeaponReach::Hand,
        "a spear counts in the right hand"
    );
    assert_eq!(reach(&[]), WeaponReach::Hand);
}

fn substitutions(pieces: &[(usize, &Piece)]) -> Substitutions {
    of(&knight(), knight_stats(), pieces).substitutions
}

fn transformation_ring(level: u8, durability: u8) -> Piece {
    let mut ring = piece(13, 10, 200);
    ring.1.level = level;
    ring.1.durability = durability;
    ring
}

#[test]
fn a_crystal_sword_in_either_hand_substitutes_even_when_broken() {
    let sword = piece(2, 5, 39);
    let mut broken = sword.clone();
    broken.1.durability = 0;
    for slot in [0, 1] {
        assert!(substitutions(&[(slot, &sword)]).crystal_sword, "slot {slot}");
        assert!(substitutions(&[(slot, &broken)]).crystal_sword, "broken in slot {slot}");
    }
    let other = piece(2, 4, 39);
    assert_eq!(substitutions(&[(0, &other)]), Substitutions::default());
}

#[test]
fn only_a_ring_of_level_three_is_the_eighth_transformation() {
    for level in [0, 2, 3, 4, 5] {
        let ring = transformation_ring(level, 200);
        for slot in [10, 11] {
            let got = substitutions(&[(slot, &ring)]).transformation_eight;
            assert_eq!(got, level == 3, "level {level} in slot {slot}");
        }
    }
}

#[test]
fn the_first_transformation_ring_with_condition_decides() {
    let eighth = transformation_ring(3, 200);
    for (first, expected) in [
        (transformation_ring(0, 200), false),
        (transformation_ring(5, 1), false),
        (transformation_ring(5, 0), true),
    ] {
        let got = substitutions(&[(10, &first), (11, &eighth)]).transformation_eight;
        assert_eq!(got, expected, "{:?}", first.1);
    }
}

fn staff(durability: u8) -> Piece {
    let mut staff = weapon((5, 0), [11, 14], 30, 20, EquipKind::OneHand);
    staff.1.level = 3;
    staff.1.durability = durability;
    staff
}

/// The ends a Fire Ball, of damage 8, rolls between for a wizard of energy 40.
fn fire_ball_with(pieces: &[(usize, &Piece)]) -> DamageRange {
    of(&wizard(), stats(1, 18, 18, 15, 40), pieces)
        .wizardry()
        .skill_damage(8)
}

#[test]
fn energy_ball_adds_its_damage_and_half_more_at_the_top() {
    let wizard = of(&wizard(), stats(1, 18, 18, 15, 30), &[]).wizardry();
    assert_eq!(wizard.skill_damage(3), DamageRange { min: 6, max: 11 });
}

#[test]
fn an_empty_right_hand_leaves_the_skill_damage_as_it_is() {
    assert_eq!(fire_ball_with(&[]), DamageRange { min: 12, max: 22 });
}

#[test]
fn a_staff_raises_each_end_by_its_magic_and_level() {
    // Magic 20 at +3 raises by 20 / 2 + 2 x 3 = 16 percent.
    let staff = staff(23);
    assert_eq!(fire_ball_with(&[(0, &staff)]), DamageRange { min: 13, max: 25 });
}

#[test]
fn a_worn_staff_raises_less() {
    // Under half of its 23 durability it loses a fifth of the 16, truncated.
    let staff = staff(8);
    assert_eq!(fire_ball_with(&[(0, &staff)]), DamageRange { min: 13, max: 24 });
}

fn excellent(group: u8, number: u8, durability: u8, mask: u8) -> Piece {
    let mut piece = armor(group, number, 10);
    piece.1.durability = durability;
    option(piece, OptionKind::Excellent, mask)
}

fn zen_bonus(pieces: &[(usize, &Piece)]) -> u32 {
    of(&knight(), knight_stats(), pieces).zen_bonus_percent
}

#[test]
fn only_the_first_excellent_bit_of_armor_raises_zen() {
    assert_eq!(zen_bonus(&[(3, &excellent(8, 5, 30, 0x01))]), 40);
    assert_eq!(zen_bonus(&[(3, &excellent(8, 5, 30, 0x3e))]), 0);
    assert_eq!(zen_bonus(&[(3, &excellent(8, 5, 30, 0x3f))]), 40);
}

#[test]
fn a_broken_piece_and_a_weapon_raise_no_zen() {
    assert_eq!(zen_bonus(&[(3, &excellent(8, 5, 0, 0x01))]), 0);
    assert_eq!(zen_bonus(&[(0, &option(kris(), OptionKind::Excellent, 0x01))]), 0);
}

#[test]
fn only_the_first_sixteen_shields_raise_zen() {
    assert_eq!(zen_bonus(&[(1, &excellent(6, 15, 30, 0x01))]), 40);
    assert_eq!(zen_bonus(&[(1, &excellent(6, 16, 30, 0x01))]), 0);
}

#[test]
fn eight_pieces_at_most_raise_zen() {
    let piece = excellent(8, 5, 30, 0x01);
    let shield = excellent(6, 0, 30, 0x01);
    let slots = [1, 2, 3, 4, 5, 6, 8, 10, 11];
    let worn: Vec<_> = slots
        .map(|slot| (slot, if slot == 1 { &shield } else { &piece }))
        .to_vec();

    assert_eq!(zen_bonus(&worn), 320);
}

#[test]
fn standing_recovery_sums_durable_jewellery_and_life_recovery_wings() {
    let ring = option(piece(13, 8, 20), OptionKind::Additional, 2);
    let mut broken_ring = option(piece(13, 9, 20), OptionKind::Additional, 3);
    broken_ring.1.durability = 0;
    let pendant = option(piece(13, 12, 20), OptionKind::Additional, 1);
    let wings = option(piece(12, 5, 20), OptionKind::Additional, 3);
    let damage_wings = option(wings.clone(), OptionKind::WingSpecial, 0x20);
    let recovery_from = |wings| {
        let worn = [(7, wings), (9, &pendant), (10, &ring), (11, &broken_ring)];
        of(&knight(), knight_stats(), &worn)
            .equipment_recovery
            .standing_life_percent
    };
    assert_eq!(recovery_from(&wings), 6);
    assert_eq!(recovery_from(&damage_wings), 3);
}

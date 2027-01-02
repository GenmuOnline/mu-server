use std::collections::BTreeMap;

use super::attributes::{durability_with_bonus, scaled_requirement};
use super::{
    ClientItem, DurabilityRules, EquipKind, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements, Weapon,
};

const REPACK: DurabilityRules = DurabilityRules {
    normal_bonus: [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44],
    excellent_bonus: 15,
};

fn kris() -> ItemDefinition {
    ItemDefinition {
        key: ItemKey("kris".to_owned()),
        client: ClientItem {
            group: 0,
            number: 0,
            level: None,
        },
        size: [1, 2],
        durability: 20,
        base_level: 6,
        requirements: Requirements {
            strength: 39,
            agility: 39,
            ..Requirements::default()
        },
        classes: Vec::new(),
        equip: Some(EquipKind::OneHand),
        weapon: Some(Weapon {
            damage: [6, 11],
            attack_speed: 50,
        }),
        defense: None,
        blocking: 0,
        max_level: 13,
        upgrade_profile: None,
        options: [OptionKind::Luck, OptionKind::Excellent, OptionKind::Additional].into(),
        resistance: [0; 4],
        skill: None,
    }
}

fn item(definition: &ItemDefinition, level: u8, options: &[(OptionKind, u8)]) -> ItemInstance {
    ItemInstance {
        definition: definition.key.clone(),
        level,
        durability: 1,
        options: options.iter().copied().collect(),
    }
}

#[test]
fn strength_and_agility_truncate_before_multiplying() {
    let kris = kris();
    let requirements = kris.requirements(&item(&kris, 3, &[])).unwrap();
    assert_eq!((requirements.strength, requirements.agility), (35, 35));
    assert_eq!(scaled_requirement(40, 15), 38);
}

#[test]
fn the_repack_increases_kris_durability_at_twelve_and_thirteen() {
    let kris = kris();
    assert_eq!(
        kris.attributes(&item(&kris, 12, &[]), &REPACK).unwrap().max_durability,
        46
    );
    assert_eq!(
        kris.attributes(&item(&kris, 13, &[]), &REPACK).unwrap().max_durability,
        52
    );
}

#[test]
fn excellent_and_additional_change_attributes_while_luck_preserves_them() {
    let kris = kris();
    let attributes = kris
        .attributes(
            &item(&kris, 3, &[(OptionKind::Excellent, 1), (OptionKind::Additional, 5)]),
            &REPACK,
        )
        .unwrap();
    assert_eq!(attributes.damage, Some([45, 50]));
    assert_eq!(
        (attributes.requirements.strength, attributes.requirements.agility),
        (85, 65)
    );
    assert_eq!(attributes.max_durability, 38);
    let normal = kris.attributes(&item(&kris, 3, &[]), &REPACK).unwrap();
    let lucky = kris
        .attributes(&item(&kris, 3, &[(OptionKind::Luck, 1)]), &REPACK)
        .unwrap();
    assert_eq!(lucky, normal);
}

#[test]
fn second_wings_use_their_own_level_and_defense_growth() {
    let mut wings = kris();
    wings.key = ItemKey("wings_of_dragon".to_owned());
    wings.equip = Some(EquipKind::Wings);
    wings.weapon = None;
    wings.durability = 210;
    wings.defense = Some(30);
    wings.base_level = 150;
    wings.requirements = Requirements {
        level: 215,
        ..Requirements::default()
    };
    wings.options = [OptionKind::Additional, OptionKind::WingSpecial].into();
    let attributes = wings
        .attributes(
            &item(
                &wings,
                11,
                &[(OptionKind::Additional, 3), (OptionKind::WingSpecial, 0x21)],
            ),
            &REPACK,
        )
        .unwrap();
    assert_eq!(attributes.defense, Some(55));
    assert_eq!(attributes.requirements.level, 270);
    assert_eq!(attributes.requirements.strength, 12);
    assert_eq!(attributes.max_durability, 231);
}

#[test]
fn rejects_a_level_outside_the_durability_table() {
    let mut kris = kris();
    kris.max_level = 16;
    let result = kris.attributes(&item(&kris, 16, &[]), &REPACK);
    assert!(matches!(result, Err(error) if error.problem == super::ItemProblem::InvalidLevel));
}

#[test]
fn corrects_the_reconstructed_zero_durability_at_the_four_highest_levels() {
    let reference = parse_durability_matrix();
    let mut differences = [[0; 16]; 3];
    for index in 0..1024 {
        let (class, class_index) = match index {
            432 | 433 | 469 => ("fixed", 2),
            387..=390 => ("wings", 1),
            _ => ("standard", 0),
        };
        let base = if class == "fixed" {
            0
        } else {
            u8::try_from(20 + index % 7).unwrap()
        };
        let row = &reference[&(class, base)];
        for level in 0..16u8 {
            for excellent in [false, true] {
                let expected_index = usize::from(level) * 2 + usize::from(excellent);
                let expected = row[expected_index];
                let calculated = calculated_durability(class, base, level, excellent);
                assert_eq!(
                    calculated, expected,
                    "item {index}, level {level}, excellent {excellent}"
                );
                differences[class_index][usize::from(level)] += usize::from(expected != row[expected_index + 32]);
            }
        }
    }
    assert_eq!(
        differences[0],
        [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2034, 2034, 2034, 2034]
    );
    assert_eq!(differences[1], [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 8, 8, 8, 8]);
    assert_eq!(differences[2], [0; 16]);
}

fn calculated_durability(class: &str, base: u8, level: u8, excellent: bool) -> u16 {
    if class == "fixed" {
        return 128;
    }
    let bonus = if excellent && class != "wings" {
        REPACK.excellent_bonus
    } else {
        0
    };
    durability_with_bonus(&REPACK, base, level, bonus).unwrap()
}

fn parse_durability_matrix() -> BTreeMap<(&'static str, u8), Vec<u16>> {
    include_str!("../../../../tests/fixtures/gameserver/durability-repack.csv")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let mut columns = line.split(',');
            let class = columns.next().unwrap();
            let base = columns.next().unwrap().parse().unwrap();
            let values = columns.map(|value| value.parse().unwrap()).collect();
            ((class, base), values)
        })
        .collect()
}

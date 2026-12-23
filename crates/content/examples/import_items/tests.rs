use super::convert;
use super::import_items::definition::{Definition, Published};

const PUBLISHED: &str = "
[durability]
normal_bonus = [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44]
excellent_bonus = 15

[[item]]
key = \"kris\"
client = { group = 0, number = 0 }
size = [1, 2]
durability = 20
base_level = 6
requirements = { strength = 39, agility = 39 }
equip = \"one_hand\"
classes = [{ key = \"dark_wizard\" }]
weapon = { damage = [6, 11], attack_speed = 50 }
max_level = 13
options = [\"luck\"]

[[item]]
key = \"healing_potion_11\"
client = { group = 14, number = 2, level = 11 }
size = [1, 1]
durability = 255
base_level = 20
";

const KRIS_ROW: &str = "0 1 2 1 1 1 \"Kris\" 6 6 11 50 20 0 40 40 1 0 0 0";
const POTION_ROW: &str = "2 1 1 0 0 1 \"Healing Potion\" 20 25";

struct Imported {
    catalog: Published,
    differences: Vec<String>,
}

impl Imported {
    fn find(&self, key: &str) -> Option<&Definition> {
        self.catalog.items.iter().find(|item| item.key == key)
    }

    fn item(&self, key: &str) -> &Definition {
        self.find(key).unwrap_or_else(|| panic!("missing {key}"))
    }
}

/// Sections are (group, rows); the published pairs are added when a test leaves them out.
fn source(sections: &[(u8, &[&str])]) -> String {
    let mut all = sections.to_vec();
    for (group, row) in [(0, &[KRIS_ROW][..]), (14, &[POTION_ROW][..])] {
        if !all.iter().any(|(present, _)| *present == group) {
            all.push((group, row));
        }
    }
    all.iter()
        .map(|(group, rows)| format!("// header\n{group}\n{}\nend\n", rows.join("\n")))
        .collect()
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn import(sections: &[(u8, &[&str])]) -> Imported {
    let conversion = convert(&source(sections), PUBLISHED, "feed").unwrap_or_else(|error| panic!("{error}"));
    Imported {
        catalog: toml::from_str(&conversion.items).expect("catalog"),
        differences: conversion.differences,
    }
}

fn refused(sections: &[(u8, &[&str])]) -> String {
    convert(&source(sections), PUBLISHED, "feed")
        .expect_err("refused source")
        .to_string()
}

#[test]
fn a_dropping_row_becomes_a_droppable_item_with_the_source_numbers() {
    let imported = import(&[(8, &["3 2 2 1 1 1 \"Legendary Armor\" 56 22 0 42 40 7 2 0 0 0"])]);

    let armor = imported.item("legendary_armor");
    assert_eq!((armor.client.group, armor.client.number), (8, 3));
    assert_eq!((armor.size, armor.base_level, armor.durability), ([2, 2], 56, 42));
    assert_eq!((armor.defense, armor.max_level), (Some(22), 13));
    assert_eq!((armor.requirements.strength, armor.requirements.agility), (40, 7));
    assert!(armor.drops);
    assert!(armor.equip.is_none() && armor.options.is_empty());
    assert!(armor.classes.iter().any(|class| class.promoted));
}

#[test]
fn rows_the_draw_never_reaches_are_left_out_unless_the_server_names_them() {
    let imported = import(&[(
        13,
        &[
            "0 1 1 1 0 0 \"Guardian Angel\" 23 255 0 0 0 0 1 1 1 1",
            "3 1 1 1 0 0 \"Horn of Dinorant\" 110 255 0 0 0 0 1 1 1 1",
            "32 1 1 1 1 1 \"Beyond the draw\" 1 255 0 0 0 0 1 1 1 1",
        ],
    )]);

    assert!(!imported.item("guardian_angel").drops);
    assert!(imported.find("horn_of_dinorant").is_none());
    assert_eq!(imported.catalog.items.len(), 3);
}

#[test]
fn a_published_item_keeps_identity_and_our_data_and_takes_the_source_numbers() {
    let imported = import(&[(0, &["0 1 2 1 1 1 \"Short Knife\" 6 6 11 50 20 0 40 40 1 0 0 0"])]);

    let kris = imported.item("kris");
    assert_eq!((kris.requirements.strength, kris.requirements.agility), (40, 40));
    assert_eq!(kris.options, ["luck"]);
    assert_eq!(kris.equip.as_deref(), Some("one_hand"));
    assert!(kris.drops);
    assert!(
        imported
            .differences
            .contains(&"kris requirements.strength: published 39, source 40".to_owned()),
        "{:?}",
        imported.differences
    );
}

#[test]
fn a_published_variant_keeps_its_numbers_and_never_drops() {
    let imported = import(&[]);

    let variant = imported.item("healing_potion_11");
    assert_eq!((variant.base_level, variant.durability), (20, 255));
    assert!(!variant.drops);
    assert!(
        !imported
            .differences
            .iter()
            .any(|line| line.starts_with("healing_potion_11"))
    );
}

#[test]
fn a_staff_adds_its_magic_durability() {
    let imported = import(&[(5, &["0 1 3 1 1 1 \"Skull Staff\" 6 3 4 20 0 6 40 0 1 0 0 1"])]);

    let staff = imported.item("skull_staff");
    assert_eq!(staff.durability, 6);
    assert!(staff.equip.is_none());
}

#[test]
fn only_what_the_server_can_equip_gets_an_equipment_type() {
    let imported = import(&[
        (
            0,
            &[KRIS_ROW, "15 2 3 1 1 1 \"Great Sword\" 52 60 85 20 60 0 140 0 0 1 0 1"],
        ),
        (
            4,
            &[
                "0 2 3 1 1 1 \"Short Bow\" 2 3 5 30 20 0 20 80 0 0 1 0",
                "8 2 2 1 1 1 \"Crossbow\" 4 5 8 40 22 0 20 90 0 0 1 0",
            ],
        ),
        (6, &["4 2 2 1 1 1 \"Buckler\" 6 2 24 80 0 1 1 1 3"]),
    ]);

    let skill = |key: &str| imported.item(key).options.contains(&"skill".to_owned());
    assert_eq!(imported.item("great_sword").equip, None);
    assert_eq!(imported.item("crossbow").equip, None);
    assert_eq!(imported.item("short_bow").equip.as_deref(), Some("bow"));
    assert!(skill("short_bow"));
    assert_eq!(imported.item("buckler").equip.as_deref(), Some("shield"));
    assert!(skill("buckler"));
}

#[test]
fn a_bad_row_is_refused_with_its_line() {
    let missing_column = "1 1 3 1 1 1 \"Short Sword\" 3 3 7 20 22 0 60 0 1 1 1";
    let twice = [KRIS_ROW, KRIS_ROW];
    let nameless = "30 1 3 1 1 1 \"Unknown\" 3 3 7 20 22 0 60 0 1 1 1 1";

    for (rows, expected) in [
        (
            &[KRIS_ROW, missing_column][..],
            "line 4: expected 12 columns after the name, found 11",
        ),
        (&twice[..], "line 4: group 0 number 0 appears twice"),
        (&[KRIS_ROW, nameless][..], "line 4: no key for group 0 number 30"),
    ] {
        let error = refused(&[(0, rows)]);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_published_item_missing_from_the_source_is_refused() {
    let error = refused(&[(14, &["0 1 1 0 0 1 \"Apple\" 5 1"])]);

    assert!(error.contains("healing_potion_11"), "{error}");
}

#[test]
fn a_weapon_too_durable_for_the_client_byte_stops_at_the_last_upgrade_that_fits() {
    let imported = import(&[(
        0,
        &[
            KRIS_ROW,
            "23 2 4 1 1 1 \"Explosion Blade\" 140 134 155 45 110 134 144 70 0 0 0 1",
        ],
    )]);

    let blade = imported.item("explosion_blade");
    assert_eq!((blade.durability, blade.max_level), (244, 7));
}

#[test]
fn a_ring_or_pendant_from_the_draw_accepts_five_upgrades() {
    let imported = import(&[(
        13,
        &[
            "9 1 1 1 1 1 \"Ring of Poison\" 17 50 0 1 0 0 1 1 1 1",
            "12 1 1 1 1 1 \"Pendant of Lighting\" 21 50 0 0 1 0 1 1 1 1",
        ],
    )]);

    assert_eq!(imported.item("ring_of_poison").max_level, 5);
    assert_eq!(imported.item("pendant_of_lightning").max_level, 5);
}

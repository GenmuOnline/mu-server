use std::path::Path;

use game::ClassKey;

use super::convert;
use super::import_items::defaults::wear_rule;
use super::import_items::definition::{Definition, Published};
use super::import_items::source::Row;
use super::{Catalog, Conversion, Failure, is_sha256, parse_keys};

const PUBLISHED: &str = "
[durability]
normal_bonus = [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44]
excellent_bonus = 15

[[item]]
key = \"kris\"
client = { group = 0, number = 0 }
size = [1, 2]
durability = 30
base_level = 7
requirements = { strength = 33, agility = 34 }
equip = \"one_hand\"
classes = [{ key = \"dark_wizard\" }, { key = \"dark_lord\" }]
weapon = { damage = [5, 9], attack_speed = 40 }
max_level = 13
options = [\"luck\"]

[[item]]
key = \"healing_potion_11\"
client = { group = 14, number = 2, level = 11 }
size = [1, 1]
durability = 255
base_level = 21
";

// Every row below is made up: only group and number decide which rule applies.
const KRIS_ROW: &str = "0 1 2 1 1 1 \"Row\" 8 6 10 41 31 0 35 36 1 0 0 0";
const POTION_ROW: &str = "2 1 1 0 0 1 \"Row\" 90 24";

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

    fn classes(&self, key: &str) -> Vec<&str> {
        self.item(key).classes.iter().map(|class| class.key.as_str()).collect()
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

fn try_convert(sections: &[(u8, &[&str])], published: &str) -> Result<Conversion, Failure> {
    let classes = [
        "dark_wizard",
        "dark_knight",
        "fairy_elf",
        "magic_gladiator",
        "dark_lord",
    ]
    .map(|key| ClassKey(key.to_owned()));
    let catalog = Catalog {
        path: Path::new("published"),
        text: published,
        classes: &classes,
    };
    convert(&source(sections), &catalog, "feed")
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn import(sections: &[(u8, &[&str])]) -> Imported {
    let conversion = try_convert(sections, PUBLISHED).unwrap_or_else(|error| panic!("{error}"));
    Imported {
        catalog: toml::from_str(&conversion.items).expect("catalog"),
        differences: conversion.differences,
    }
}

fn refused(sections: &[(u8, &[&str])]) -> String {
    try_convert(sections, PUBLISHED)
        .expect_err("refused source")
        .to_string()
}

#[test]
fn a_dropping_row_becomes_a_droppable_item_with_the_source_numbers() {
    let imported = import(&[(8, &["3 2 2 1 1 1 \"Row\" 51 23 0 43 44 9 2 0 0 0"])]);

    let armor = imported.item("legendary_armor");
    assert_eq!((armor.client.group, armor.client.number), (8, 3));
    assert_eq!((armor.size, armor.base_level, armor.durability), ([2, 2], 51, 43));
    assert_eq!((armor.defense, armor.max_level), (Some(23), 13));
    assert_eq!((armor.requirements.strength, armor.requirements.agility), (44, 9));
    assert!(armor.drops);
    assert!(armor.equip.is_none() && armor.options.is_empty());
    assert!(armor.classes.iter().any(|class| class.promoted));
}

#[test]
fn rows_the_draw_never_reaches_are_left_out_unless_the_server_names_them() {
    let imported = import(&[(
        13,
        &[
            "0 1 1 1 0 0 \"Row\" 22 200 0 0 0 0 1 1 1 1",
            "3 1 1 1 0 0 \"Row\" 99 200 0 0 0 0 1 1 1 1",
            "32 1 1 1 1 1 \"Row\" 2 200 0 0 0 0 1 1 1 1",
        ],
    )]);

    assert!(!imported.item("guardian_angel").drops);
    assert!(imported.find("horn_of_dinorant").is_none());
    assert_eq!(imported.catalog.items.len(), 4);
}

#[test]
fn every_package_defines_the_bolt_its_crossbows_shoot() {
    let imported = import(&[(4, &["7 1 1 0 0 0 \"Row\" 0 0 0 0 200 0 0 0 0 0 1 0"])]);

    let bolt = imported.item("bolt");
    assert!(!bolt.drops);
    assert_eq!(bolt.max_level, 0);
}

#[test]
fn a_published_item_stays_whole_and_the_source_numbers_go_to_the_differences() {
    let imported = import(&[(0, &["0 2 2 1 1 1 \"Row\" 8 6 10 41 31 0 35 36 1 0 0 0"])]);

    let kris = imported.item("kris");
    assert_eq!(
        (kris.size, kris.base_level, kris.durability, kris.requirements.strength),
        ([1, 2], 7, 30, 33)
    );
    assert_eq!(imported.classes("kris"), ["dark_wizard", "dark_lord"]);
    assert!(kris.drops);
    for line in [
        "kris size: published [1, 2], source [2, 2]",
        "kris base_level: published 7, source 8",
        "kris durability: published 30, source 31",
        "kris requirements.strength: published 33, source 35",
        "kris classes: published dark_lord/dark_wizard, source dark_wizard",
    ] {
        assert!(
            imported.differences.contains(&line.to_owned()),
            "{:?}",
            imported.differences
        );
    }
}

#[test]
fn a_published_fixed_variant_is_kept_beside_the_plain_one_that_drops() {
    let imported = import(&[]);

    let variant = imported.item("healing_potion_11");
    assert_eq!((variant.base_level, variant.durability), (21, 255));
    assert!(!variant.drops);
    let plain = imported.item("healing_potion");
    assert_eq!((plain.client.level, plain.base_level), (None, 24));
    assert!(plain.drops);
    assert!(
        !imported
            .differences
            .iter()
            .any(|line| line.starts_with("healing_potion"))
    );
}

#[test]
fn the_dark_lord_uses_every_wing_and_helper_and_the_marked_items() {
    let imported = import(&[
        (12, &["15 1 1 1 1 1 \"Row\" 9 0 1 0 0 0 0 0 1 0 0 0"]),
        (13, &["9 1 1 1 1 1 \"Row\" 19 40 0 1 0 0 1 0 0 0"]),
        (
            8,
            &[
                "3 2 2 1 1 1 \"Row\" 51 23 0 43 44 9 0 0 0 0",
                "4 2 2 1 1 1 \"Row\" 51 23 0 43 44 9 0 0 0 2",
            ],
        ),
    ]);

    assert_eq!(imported.classes("jewel_of_chaos"), ["dark_wizard", "dark_lord"]);
    assert_eq!(imported.classes("ring_of_poison"), ["dark_wizard", "dark_lord"]);
    assert!(imported.classes("legendary_armor").is_empty());
    assert_eq!(imported.classes("bone_armor"), ["dark_lord"]);
}

#[test]
fn the_wear_table_decides_who_wears_an_item_and_from_which_level() {
    let imported = import(&[(
        13,
        &[
            "4 1 1 1 0 1 \"Row\" 7 255 0 0 0 0 0 0 0 1",
            "5 1 1 1 0 1 \"Row\" 33 255 0 0 0 0 0 0 0 3",
            "21 1 1 1 1 1 \"Row\" 12 40 0 0 0 0 1 1 1 1",
            "22 1 1 1 1 1 \"Row\" 13 40 0 0 0 0 1 1 1 1",
            "23 1 1 1 1 1 \"Row\" 14 40 0 0 0 0 1 1 1 1",
            "24 1 1 1 1 1 \"Row\" 15 40 0 0 0 0 1 1 1 1",
        ],
    )]);

    for (key, level) in [
        ("dark_horse", 218),
        ("dark_raven", 0),
        ("ring_of_fire", 94),
        ("ring_of_earth", 102),
        ("ring_of_wind", 108),
        ("ring_of_magic", 111),
    ] {
        assert_eq!(imported.item(key).requirements.level, level, "{key}");
    }
    assert_eq!(imported.classes("dark_horse"), ["dark_lord"]);
    assert_eq!(imported.classes("dark_raven"), ["dark_lord"]);
    assert_eq!(imported.classes("ring_of_fire").len(), 5);
    assert_eq!(imported.item("ring_of_fire").base_level, 12);
}

#[test]
fn a_staff_adds_its_magic_durability() {
    let imported = import(&[(5, &["0 1 3 1 1 1 \"Row\" 9 3 4 20 2 7 40 0 1 0 0 1"])]);

    let staff = imported.item("skull_staff");
    assert_eq!(staff.durability, 9);
    assert!(staff.equip.is_none());
}

#[test]
fn only_what_the_server_can_equip_gets_an_equipment_type() {
    let imported = import(&[
        (0, &[KRIS_ROW, "15 2 3 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 1 0 1"]),
        (
            4,
            &[
                "0 2 3 1 1 1 \"Row\" 9 3 5 30 20 0 20 80 0 0 1 0",
                "8 2 2 1 1 1 \"Row\" 9 5 8 40 22 0 20 90 0 0 1 0",
            ],
        ),
        (6, &["4 2 2 1 1 1 \"Row\" 9 2 24 80 0 1 1 1 3"]),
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
fn the_weapon_skill_follows_the_item_types_the_server_lists() {
    let imported = import(&[(
        0,
        &[
            KRIS_ROW,
            "19 1 3 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 1 0 0",
            "20 1 3 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 1 0 0",
            "21 1 3 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 0 0 1",
            "31 1 3 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 0 0 1",
        ],
    )]);

    for key in [
        "divine_sword_of_archangel",
        "knight_blade",
        "dark_reign_blade",
        "rune_blade",
    ] {
        assert!(imported.item(key).options.contains(&"skill".to_owned()), "{key}");
    }
}

#[test]
fn a_bad_row_is_refused_with_its_line() {
    let missing_column = "1 1 3 1 1 1 \"Row\" 3 3 7 20 22 0 60 0 1 1 1";
    let twice = [KRIS_ROW, KRIS_ROW];
    let nameless = "30 1 3 1 1 1 \"Row\" 3 3 7 20 22 0 60 0 1 1 1 1";
    let drop_flag = "1 1 3 1 1 2 \"Row\" 3 3 7 20 22 0 60 0 1 1 1 1";
    let overflow = "1 1 3 1 1 1 \"Row\" 3 3 7 20 65535 1 60 0 1 1 1 1";
    let too_durable = "1 1 3 1 1 1 \"Row\" 3 3 7 20 200 56 60 0 1 1 1 1";
    let too_durable_when_excellent = "1 1 3 1 1 1 \"Row\" 3 3 7 20 241 0 60 0 1 1 1 1";
    let no_width = "1 0 3 1 1 1 \"Row\" 3 3 7 20 22 0 60 0 1 1 1 1";
    let backwards = "1 1 3 1 1 1 \"Row\" 3 8 7 20 22 0 60 0 1 1 1 1";

    for (rows, expected) in [
        (
            &[KRIS_ROW, missing_column][..],
            "line 4: expected 12 columns after the name, found 11",
        ),
        (&twice[..], "line 4: group 0 number 0 appears twice"),
        (&[KRIS_ROW, nameless][..], "line 4: no key for group 0 number 30"),
        (&[KRIS_ROW, drop_flag][..], "line 4: drop `2` is not 0 or 1"),
        (&[KRIS_ROW, overflow][..], "line 4: durability 65535 + 1"),
        (
            &[KRIS_ROW, too_durable][..],
            "line 4: group 0 number 1: invalid value: integer `256`, expected u8",
        ),
        (&[KRIS_ROW, too_durable_when_excellent][..], "line 4: group 0 number 1:"),
        (&[KRIS_ROW, no_width][..], "line 4: group 0 number 1: item size [0, 3]"),
        (&[KRIS_ROW, backwards][..], "line 4: group 0 number 1: damage [8, 7]"),
    ] {
        let error = refused(&[(0, rows)]);
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn a_published_item_missing_from_the_source_is_refused() {
    let error = refused(&[(14, &["0 1 1 0 0 1 \"Row\" 5 1"])]);

    assert!(error.contains("healing_potion_11"), "{error}");
}

#[test]
fn a_weapon_too_durable_for_the_client_byte_stops_at_the_last_upgrade_that_fits() {
    let imported = import(&[(0, &[KRIS_ROW, "23 2 4 1 1 1 \"Row\" 9 6 10 45 120 124 90 0 0 0 0 1"])]);

    let blade = imported.item("explosion_blade");
    assert_eq!((blade.durability, blade.max_level), (244, 7));
}

#[test]
fn a_helper_from_the_draw_with_a_level_accepts_five_upgrades() {
    let imported = import(&[(
        13,
        &[
            "9 1 1 1 1 1 \"Row\" 11 40 0 1 0 0 1 1 1 1",
            "12 1 1 1 1 1 \"Row\" 12 40 0 0 1 0 1 1 1 1",
            "15 1 1 1 0 1 \"Row\" 13 0 0 0 0 0 1 1 1 1",
            "16 1 2 1 0 1 \"Row\" 0 100 0 0 0 0 1 1 1 1",
        ],
    )]);

    assert_eq!(imported.item("ring_of_poison").max_level, 5);
    assert_eq!(imported.item("pendant_of_lightning").max_level, 5);
    assert_eq!(imported.item("fruit").max_level, 5);
    assert_eq!(imported.item("scroll_of_archangel").max_level, 0);
}

#[test]
fn the_key_table_refuses_a_repeated_pair_or_key() {
    for (table, expected) in [
        ("0 1 knife\n0 1 dagger\n", "line 2: keys.txt: group 0 number 1"),
        ("0 1 knife\n0 2 knife\n", "line 2: keys.txt: key knife"),
    ] {
        let error = parse_keys(table).expect_err("repeated entry").to_string();
        assert!(error.contains(expected), "{error}");
    }
}

#[test]
fn the_source_digest_is_sixty_four_hexadecimal_digits() {
    assert!(is_sha256(&"0a".repeat(32)));
    assert!(!is_sha256("feed"));
    assert!(!is_sha256(&"0g".repeat(32)));
}

#[test]
fn an_item_the_server_draws_from_its_own_list_has_no_upgrades() {
    let imported = import(&[(13, &["14 1 2 1 0 1 \"Row\" 13 0 0 0 0 0 1 1 1 1"])]);

    assert_eq!(imported.item("blue_feather").max_level, 0);
}

#[test]
fn the_header_counts_the_marked_rows_without_promising_that_they_drop() {
    let conversion = try_convert(&[], PUBLISHED).unwrap_or_else(|error| panic!("{error}"));
    let header = conversion.items.lines().next().unwrap_or_default();

    assert!(header.contains("2 marked Drop"), "{header}");
}

#[test]
fn a_catalog_the_world_would_not_load_is_refused_with_its_origin_and_line() {
    let options = "options = [\"luck\"]";
    let wizard = "{ key = \"dark_wizard\" }";
    let cases = [
        (
            options,
            "options = [\"luck\", \"luck\"]",
            "published:17: unsupported or duplicate",
        ),
        (
            options,
            "options = [\"wing_special\"]",
            "published:17: unsupported or duplicate",
        ),
        (options, "options = [\"wings\"]", "published:17: unknown item option"),
        (
            wizard,
            "{ key = \"dark_wizard\" }, { key = \"dark_wizard\" }",
            "published:14: duplicate class",
        ),
        (wizard, "{ key = \"summoner\" }", "published:14: unknown class"),
        (
            "level = 11",
            "level = 16",
            "published:21: item identity or upgrade level exceeds",
        ),
        ("size = [1, 2]", "size = [1, 2", "published:"),
    ];
    let mut wrong = Vec::new();
    for (from, to, expected) in cases {
        let published = PUBLISHED.replacen(from, to, 1);
        assert_ne!(published, PUBLISHED, "{from}");
        match try_convert(&[], &published) {
            Ok(_) => wrong.push(format!("accepted {to}")),
            Err(error) if !error.to_string().starts_with(expected) => wrong.push(error.to_string()),
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_damage_range_without_its_maximum_is_refused_instead_of_dropped() {
    let no_maximum = "1 1 3 1 1 1 \"Row\" 3 8 0 20 22 0 60 0 1 1 1 1";

    let error = refused(&[(0, &[KRIS_ROW, no_maximum])]);

    assert!(error.contains("line 4: group 0 number 1: damage [8, 0]"), "{error}");
}

#[test]
fn a_published_fixed_variant_cannot_carry_the_drop_mark() {
    let fixed = "base_level = 21\n";
    let published = PUBLISHED.replacen(fixed, "base_level = 21\ndrops = true\n", 1);
    assert_ne!(published, PUBLISHED);

    let error = try_convert(&[(14, &["2 1 1 0 0 0 \"Row\" 90 24"])], &published)
        .expect_err("marked fixed variant")
        .to_string();

    assert!(
        error.starts_with("published: published item healing_potion_11 is a fixed variant"),
        "{error}"
    );
}

#[test]
fn the_wear_table_also_covers_the_rows_that_are_carried_or_left_out() {
    for (number, only, level) in [(20, None, 94), (30, Some("dark_lord"), 180)] {
        let row = Row {
            group: 13,
            number,
            ..Row::default()
        };

        let rule = wear_rule(&row).expect("listed item");

        assert_eq!((rule.only, rule.level), (only, level), "13 {number}");
    }
}

// Columns after the durabilities: strength, agility, then wizard, knight, elf and gladiator or lord.
#[test]
fn a_spear_skill_needs_its_class_column_and_a_two_handed_weapon_has_no_options_yet() {
    let spear = "10 1 4 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 1 0 0";
    let wide = [
        "10 2 4 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 1 0 0",
        "21 2 4 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 0 0 1",
        "31 2 4 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 0 0 0 1",
    ];
    let without_knight = "10 1 4 1 1 1 \"Row\" 9 6 10 20 60 0 90 0 1 0 0 0";
    let skill = |imported: &Imported, key: &str| imported.item(key).options.contains(&"skill".to_owned());

    assert!(skill(&import(&[(3, &[spear])]), "dragon_spear"));
    assert!(!skill(&import(&[(3, &[without_knight])]), "dragon_spear"));
    let imported = import(&[(3, &wide[..1]), (0, &[KRIS_ROW, wide[1], wide[2]])]);
    for key in ["dragon_spear", "dark_reign_blade", "rune_blade"] {
        assert!(imported.item(key).options.is_empty(), "{key}");
    }
}

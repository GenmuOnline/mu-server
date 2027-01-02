use std::path::{Path, PathBuf};

use game::items::EquipKind;

fn season() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn load_season(settings: Option<&Path>) -> content::Generation {
    match content::load_for_world(&season(), "repack-1.02i", settings, None).map(|server| server.generation) {
        Ok(generation) => generation,
        Err(error) => panic!("{error}"),
    }
}

#[test]
fn loads_reference_definitions_and_starter_gear() {
    let season = load_season(None);
    for (key, group, number, size, durability, equip) in [
        ("kris", 0, 0, [1, 2], 20, Some(EquipKind::OneHand)),
        ("wings_of_dragon", 12, 5, [3, 3], 210, Some(EquipKind::Wings)),
        ("box_of_luck", 14, 11, [1, 1], 1, None),
        ("dark_raven", 13, 5, [1, 1], 255, Some(EquipKind::Raven)),
        ("small_axe", 1, 0, [1, 3], 18, Some(EquipKind::OneHand)),
        ("arrow", 4, 15, [1, 1], 255, Some(EquipKind::Arrow)),
        ("short_bow", 4, 0, [2, 3], 20, Some(EquipKind::Bow)),
        ("short_sword", 0, 1, [1, 3], 22, Some(EquipKind::OneHand)),
        ("small_shield", 6, 0, [2, 2], 22, Some(EquipKind::Shield)),
    ] {
        let item = season.items().get(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(
            (
                item.client.group,
                item.client.number,
                item.size,
                item.durability,
                item.equip
            ),
            (group, number, size, durability, equip),
            "{key}"
        );
    }
}

#[test]
fn box_level_selects_a_distinct_definition() {
    let season = load_season(None);
    assert_eq!(
        season
            .items()
            .from_client(14, 11, 0)
            .expect("valid catalog entry")
            .key
            .0,
        "box_of_luck"
    );
    assert_eq!(
        season
            .items()
            .from_client(14, 11, 8)
            .expect("valid catalog entry")
            .key
            .0,
        "box_of_kundun_1"
    );
}

mod support;

use std::fs;

use game::items::{ItemInstance, ItemKey, ItemProblem, OptionKind};
use support::TestDirectory;

const KRIS: &str = "
[[item]]
key = 'kris'
client = { group = 0, number = 0 }
size = [1, 2]
base_level = 6
durability = 20
equip = 'one_hand'
classes = [{ key = 'dark_knight' }]
weapon = { damage = [6, 11], attack_speed = 50 }
max_level = 13
options = ['luck']
";

fn catalog_file(folder: &TestDirectory, source: &str) -> std::io::Result<PathBuf> {
    let path = folder.path().join("items.toml");
    let rules =
        "[durability]\nnormal_bonus = [0, 1, 2, 3, 4, 6, 8, 10, 12, 14, 17, 21, 26, 32, 38, 44]\nexcellent_bonus = 15";
    let text = if source.contains("[durability]") || source.contains("[items.") {
        source.to_owned()
    } else {
        format!("{source}\n{rules}")
    };
    fs::write(&path, text)?;
    Ok(path)
}

#[test]
fn invalid_catalog_records_identify_the_file_and_line() {
    let folder = TestDirectory::new().unwrap();
    for (data, line, reason) in [
        (KRIS.replace("'kris'", "'_knife'"), 3, "invalid item key"),
        (KRIS.replace("'kris'", "'1knife'"), 3, "invalid item key"),
        (format!("{KRIS}{KRIS}"), 15, "duplicate item"),
        (
            format!("{KRIS}{}", KRIS.replace("'kris'", "'knife'")),
            16,
            "ambiguous client",
        ),
        (KRIS.replace("[1, 2]", "[0, 2]"), 5, "size"),
        (KRIS.replace("'dark_knight'", "'missing'"), 9, "unknown class"),
        (KRIS.replace("'luck'", "'sockets'"), 12, "sockets"),
        (KRIS.replace("group = 0", "group = 16"), 4, "client"),
        (KRIS.replace("'luck'", "'wing_special'"), 12, "option"),
    ] {
        let file = catalog_file(&folder, &data).unwrap();
        let error = load_season(None)
            .reload_items(&file)
            .expect_err("invalid catalog")
            .to_string();
        assert!(
            error.contains(&format!("items.toml:{line}:")) && error.contains(reason),
            "{error}"
        );
    }
}

#[test]
fn validates_options_on_an_instance_against_its_definition() {
    let generation = load_season(None);
    let mut item = ItemInstance {
        definition: ItemKey("kris".into()),
        level: 3,
        durability: 20,
        options: [(OptionKind::Luck, 1)].into(),
    };
    assert!(generation.items().validate_instance(&item).is_ok());
    item.options.insert(OptionKind::WingSpecial, 1);
    assert!(generation.items().validate_instance(&item).is_err());
}

#[test]
fn invalid_reload_preserves_the_active_catalog() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let file = catalog_file(&folder, &seed.replacen("[1, 2]", "[1, 3]", 1)).unwrap();
    let mut generation = load_season(None);
    let error = generation.reload_items(&file).unwrap_err().to_string();
    assert!(
        error.contains("items.toml:3:") && error.contains("size changed") && error.contains("migration"),
        "{error}"
    );
    assert_eq!(
        generation.items().get("kris").expect("valid catalog entry").size,
        [1, 2]
    );
}

#[test]
fn a_catalog_reload_recomputes_only_default_starter_durability() {
    let folder = TestDirectory::new().unwrap();
    let settings = folder.path().join("world.toml");
    fs::write(
        &settings,
        "[[class]]\nkey = 'dark_knight'\nstarter_items = [{ slot = 0, item = 'small_axe' }, { slot = 12, item = 'small_axe', durability = 7 }]\n",
    )
    .unwrap();
    let mut generation = load_season(Some(&settings));
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let file = catalog_file(&folder, &seed.replacen("durability = 18", "durability = 19", 1)).unwrap();

    generation.reload_items(&file).unwrap();

    let knight = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_knight")
        .unwrap();
    assert_eq!(knight.starter_items[&0].durability, 19);
    assert_eq!(knight.starter_items[&12].durability, 7);
}

#[test]
fn a_catalog_reload_cannot_make_the_server_starter_kit_unwearable() {
    let folder = TestDirectory::new().unwrap();
    let settings = folder.path().join("world.toml");
    fs::write(
        &settings,
        "[[class]]\nkey = 'dark_knight'\nstarter_items = [{ slot = 0, item = 'short_sword' }]\n",
    )
    .unwrap();
    let mut generation = load_season(Some(&settings));
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let file = catalog_file(
        &folder,
        &seed.replacen("strength_factor = 56", "strength_factor = 500", 1),
    )
    .unwrap();

    let error = generation.reload_items(&file).unwrap_err().to_string();

    assert!(
        error.contains("world.toml:3:") && error.contains("does not meet the requirements"),
        "{error}"
    );
    assert_eq!(
        generation
            .items()
            .get("short_sword")
            .expect("valid catalog entry")
            .requirements
            .strength,
        56
    );
}

#[test]
fn a_server_override_does_not_hide_an_invalid_generation_kit_during_reload() {
    let folder = TestDirectory::new().unwrap();
    let settings = folder.path().join("world.toml");
    fs::write(&settings, "[[class]]\nkey = 'dark_knight'\nstarter_items = []\n").unwrap();
    let mut generation = load_season(Some(&settings));
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let file = catalog_file(
        &folder,
        &seed.replacen("strength_factor = 33", "strength_factor = 500", 1),
    )
    .unwrap();

    let error = generation.reload_items(&file).unwrap_err().to_string();

    assert!(
        error.contains("classes.toml:") && error.contains("does not meet the requirements"),
        "{error}"
    );
    assert_eq!(
        generation
            .items()
            .get("small_axe")
            .expect("valid catalog entry")
            .requirements
            .strength,
        33
    );
}

#[test]
fn shared_vault_requires_both_worlds_to_understand_its_items() {
    let folder = TestDirectory::new().unwrap();
    let first = folder.path().join("first.toml");
    let second = folder.path().join("second.toml");
    fs::write(&first, "step_milliseconds = 100").unwrap();
    fs::write(&second, "step_milliseconds = 200").unwrap();
    let mut first = load_season(Some(&first));
    let mut second = load_season(Some(&second));

    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let kris = seed.split("\n\n").next().unwrap();
    let tagged = kris
        .replace("items.kris", "items.new_knife")
        .replace("number = 0", "number = 16");
    let file = catalog_file(&folder, &format!("{seed}\n{tagged}")).unwrap();
    first.reload_items(&file).unwrap();
    let existing = ItemInstance {
        definition: ItemKey("kris".into()),
        level: 0,
        durability: 20,
        options: Default::default(),
    };
    let new = ItemInstance {
        definition: ItemKey("new_knife".into()),
        ..existing.clone()
    };
    assert!(
        second
            .items()
            .validate_shared_container(first.items(), [&existing])
            .is_ok()
    );
    assert!(
        second
            .items()
            .validate_shared_container(first.items(), [&existing, &new])
            .is_err()
    );
    assert!(second.items().check_compatible_with(first.items()).is_err());

    second.reload_items(&file).unwrap();
    assert!(second.items().check_compatible_with(first.items()).is_ok());
    assert!(
        second
            .items()
            .validate_shared_container(first.items(), [&existing, &new])
            .is_ok()
    );
}

#[test]
fn rejects_durability_that_would_overflow_the_client() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    change_upgrade_curve(&folder, |rules| {
        rules.replacen("normal_bonus = [0,", "normal_bonus = [1,", 1)
    })
    .unwrap();
    let file = catalog_file(&folder, &seed).unwrap();
    let mut generation = load_season(None);

    let error = generation.reload_items(&file).unwrap_err().to_string();

    assert!(
        error.starts_with(&format!("{}:126:", file.display()))
            && error.contains("apple")
            && error.contains("quantity = 255")
            && error.contains("upgrades.toml:1:")
            && error.contains("normal_bonus[0] = 1"),
        "{error}"
    );
    assert_eq!(generation.items().durability_rules().normal_bonus[0], 0);
}

#[test]
fn a_consumable_condition_change_keeps_the_active_catalog_and_profiles() {
    let active = TestDirectory::new().unwrap();
    let rejected = TestDirectory::new().unwrap();
    let next = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let mut generation = load_season(None);
    change_upgrade_curve(&active, |rules| rules.replacen("17, 21, 26, 32", "17, 21, 27, 32", 1)).unwrap();
    let live = seed.replacen("durability = 18", "durability = 19", 1);
    generation.reload_items(&catalog_file(&active, &live).unwrap()).unwrap();
    change_upgrade_curve(&rejected, |rules| rules.replacen("17, 21, 26, 32", "17, 21, 28, 32", 1)).unwrap();
    let candidate = live.replacen("quantity = 255\nbase_level = 5", "durability = 255\nbase_level = 5", 1);
    let file = catalog_file(&rejected, &candidate).unwrap();
    let error = generation.reload_items(&file).unwrap_err().to_string();
    assert!(
        error.starts_with(&format!("{}:126:", file.display()))
            && error.contains("apple")
            && error.contains("durability"),
        "{error}"
    );
    assert_eq!(generation.items().get("small_axe").unwrap().durability, 19);
    assert_eq!(generation.items().durability_rules().normal_bonus[12], 27);

    generation.reload_items(&catalog_file(&next, &live).unwrap()).unwrap();
    assert_eq!(generation.items().durability_rules().normal_bonus[12], 27);
}

#[test]
fn durability_overflow_locates_the_changed_item_and_the_curve() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let candidate = seed.replacen("durability = 18", "durability = 250", 1);
    let file = catalog_file(&folder, &candidate).unwrap();
    let error = load_season(None).reload_items(&file).unwrap_err().to_string();
    assert!(
        error.starts_with(&format!("{}:44:", file.display()))
            && error.contains("small_axe")
            && error.contains("durability = 250"),
        "{error}"
    );
    assert!(
        error.contains("normal_bonus[0] = 0")
            && error.contains("upgrades.toml:1:")
            && error.contains("excellent_durability_bonus = 15"),
        "{error}"
    );
}

#[test]
fn excellent_overflow_locates_both_inherited_profile_contributions() {
    let active = TestDirectory::new().unwrap();
    let candidate = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let mut generation = load_season(None);
    let (before_shield, shield) = seed.split_once("[items.small_shield]").unwrap();
    let shield = format!(
        "{before_shield}[items.small_shield]{}",
        shield.replacen("durability = 22", "durability = 208", 1)
    );
    assert_ne!(shield, seed);
    generation
        .reload_items(&catalog_file(&active, &shield).unwrap())
        .unwrap();
    change_upgrade_curve(&active, |rules| rules.replacen("26, 32, 38", "26, 33, 38", 1)).unwrap();
    let direct_file = catalog_file(&active, &shield).unwrap();
    let direct_error = generation.reload_items(&direct_file).unwrap_err().to_string();
    assert!(
        direct_error.contains("normal_bonus[13] = 33") && direct_error.contains("excellent_durability_bonus = 15"),
        "{direct_error}"
    );
    assert_eq!(generation.items().durability_rules().normal_bonus[13], 32);

    let active_items = catalog_file(&active, &seed).unwrap();
    // Load the new curve with the original shield, then exercise it without a sidecar.
    let mut generation = load_season(None);
    generation.reload_items(&active_items).unwrap();
    let inherited = active.path().join("upgrades.toml");
    drop(active);

    let file = catalog_file(&candidate, &shield).unwrap();
    let error = generation.reload_items(&file).unwrap_err().to_string();
    assert!(
        error.starts_with(&format!("{}:89:", file.display()))
            && error.contains("small_shield")
            && error.contains("durability = 208"),
        "{error}"
    );
    assert!(
        error.contains(&format!("{}:1: normal_bonus[13] = 33", inherited.display())),
        "{error}"
    );
    assert!(
        error.contains(&format!("{}:6: excellent_durability_bonus = 15", inherited.display())),
        "{error}"
    );
    assert!(error.contains("maximum durability 256"), "{error}");
    assert_eq!(generation.items().get("small_shield").unwrap().durability, 22);
}

#[test]
fn generation_kris_uses_the_repack_coefficients() {
    let generation = load_season(None);
    let kris = generation.items().get("kris").expect("valid catalog entry");
    assert_eq!((kris.requirements.strength, kris.requirements.agility), (39, 39));

    let attributes = kris
        .attributes(&plain_kris(3, 20), generation.items().durability_rules())
        .unwrap();
    assert_eq!(
        (attributes.requirements.strength, attributes.requirements.agility),
        (35, 35)
    );
}

#[test]
fn generation_kris_uses_the_repack_durability_curve() {
    let generation = load_season(None);
    let kris = generation.items().get("kris").expect("valid catalog entry");
    for (level, maximum) in [(12, 46), (13, 52)] {
        let attributes = kris
            .attributes(&plain_kris(level, 20), generation.items().durability_rules())
            .unwrap();
        assert_eq!(attributes.max_durability, maximum);
    }
}

#[test]
fn reload_applies_new_kris_requirements_and_a_higher_durability_bonus() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let next = seed.replacen(
        "strength_factor = 39, agility_factor = 39",
        "strength_factor = 40, agility_factor = 40",
        1,
    );
    change_upgrade_curve(&folder, |rules| rules.replacen("17, 21, 26, 32", "17, 21, 27, 32", 1)).unwrap();
    let file = catalog_file(&folder, &next).unwrap();
    let mut generation = load_season(None);
    generation.reload_items(&file).unwrap();

    let kris = generation.items().get("kris").expect("valid catalog entry");
    let upgraded = kris
        .attributes(&plain_kris(3, 20), generation.items().durability_rules())
        .unwrap();
    assert_eq!(
        (upgraded.requirements.strength, upgraded.requirements.agility),
        (38, 38)
    );
    let repaired = plain_kris(12, 47);
    assert!(generation.items().validate_instance(&repaired).is_ok());
    let attributes = kris
        .attributes(&repaired, generation.items().durability_rules())
        .expect("valid catalog entry");
    assert_eq!(attributes.max_durability, 47);
}

#[test]
fn a_normal_kris_cannot_have_more_than_its_calculated_maximum_durability() {
    let generation = load_season(None);
    let error = generation
        .items()
        .validate_instance(&plain_kris(0, 255))
        .expect_err("invalid catalog entry");
    assert_eq!(
        error.problem,
        ItemProblem::InvalidDurability {
            current: 255,
            maximum: 20
        }
    );
}

#[test]
fn reload_cannot_lower_the_maximum_durability_at_a_published_upgrade() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let next = seed.replacen(
        "strength_factor = 39, agility_factor = 39",
        "strength_factor = 40, agility_factor = 40",
        1,
    );
    change_upgrade_curve(&folder, |rules| {
        rules
            .replacen("0, 1, 2, 3, 4", "0, 1, 2, 2, 4", 1)
            .replacen("17, 21, 26, 32", "17, 21, 26, 33", 1)
    })
    .unwrap();
    let file = catalog_file(&folder, &next).unwrap();
    let mut generation = load_season(None);
    let previous_rules = generation.items().durability_rules().clone();

    let error = generation.reload_items(&file).unwrap_err().to_string();

    assert!(error.contains("durability") && error.contains("migration"), "{error}");
    assert_eq!(generation.items().durability_rules(), &previous_rules);
    let repaired = plain_kris(3, 23);
    let kris = generation
        .items()
        .validate_instance(&repaired)
        .expect("valid catalog entry");
    let attributes = kris
        .attributes(&repaired, generation.items().durability_rules())
        .expect("valid catalog entry");
    assert_eq!(attributes.requirements.strength, 35);
}

#[test]
fn arrow_quantity_can_exceed_the_base_durability() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let next = seed.replace("quantity = 255", "quantity = 1");
    let file = catalog_file(&folder, &next).unwrap();
    let mut generation = load_season(None);
    generation.reload_items(&file).unwrap();

    let arrows = ItemInstance {
        definition: ItemKey("arrow".into()),
        level: 0,
        durability: 200,
        options: Default::default(),
    };
    assert_eq!(
        generation
            .items()
            .validate_instance(&arrows)
            .expect("valid catalog entry")
            .durability,
        1
    );
}

fn change_upgrade_curve(folder: &TestDirectory, change: impl FnOnce(&str) -> String) -> std::io::Result<()> {
    let rules = fs::read_to_string(season().join("content/upgrades.toml"))?;
    fs::write(folder.path().join("upgrades.toml"), change(&rules))
}

fn plain_kris(level: u8, durability: u8) -> ItemInstance {
    ItemInstance {
        definition: ItemKey("kris".into()),
        level,
        durability,
        options: Default::default(),
    }
}

#[test]
fn published_invalid_fields_name_the_key_and_leave_the_active_catalog_in_place() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let mut generation = load_season(None);
    for (before, after, key, field) in [
        ("durability = 30", "quantity = 30", "wizard_ring", "quantity"),
        (
            "quantity = 255\nequip = \"right_hand\"",
            "durability = 255\nequip = \"right_hand\"",
            "arrow",
            "durability",
        ),
        ("size = [1, 2]", "size = [0, 2]", "kris", "size"),
        ("damage = [6, 11]", "damage = [11, 6]", "kris", "weapon.damage"),
        ("group = 0, number = 0", "group = 16, number = 0", "kris", "client"),
        (
            "[items.apple]\nclient = { group = 14, number = 0 }\nsize = [1, 1]\nquantity = 255",
            "[items.apple]\nclient = { group = 14, number = 0 }\nsize = [1, 1]\nquantity = 256",
            "apple",
            "quantity",
        ),
    ] {
        assert!(seed.contains(before), "{before}");
        let candidate = seed
            .replacen(before, after, 1)
            .replacen("durability = 18", "durability = 19", 1);
        let file = catalog_file(&folder, &candidate).unwrap();
        let error = generation.reload_items(&file).unwrap_err().to_string();
        assert!(
            error.contains("items.toml:") && error.contains(key) && error.contains(field),
            "{error}"
        );
        assert_eq!(generation.items().get("small_axe").unwrap().durability, 18);
    }
}

#[test]
fn published_wing_alternatives_share_one_runtime_option() {
    let folder = TestDirectory::new().unwrap();
    let wings = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let mut generation = load_season(None);
    assert!(wings.contains("\"additional_life_recovery\", \"additional_damage\", \"second_wings\""));
    let file = catalog_file(&folder, &wings).unwrap();
    generation.reload_items(&file).unwrap();
    assert_eq!(
        generation.items().get("wings_of_dragon").unwrap().options,
        [OptionKind::Luck, OptionKind::Additional, OptionKind::WingSpecial].into()
    );
    for invalid in [
        wings.replace(
            "\"additional_life_recovery\", \"additional_damage\"",
            "\"additional_damage\", \"additional_damage\"",
        ),
        wings.replace(
            "\"additional_life_recovery\", \"additional_damage\", \"second_wings\"",
            "\"additional_blocking\", \"second_wings\"",
        ),
    ] {
        let file = catalog_file(&folder, &invalid).unwrap();
        let error = generation.reload_items(&file).unwrap_err().to_string();
        assert!(
            error.contains("items.toml:") && error.contains("wings_of_dragon") && error.contains("options"),
            "{error}"
        );
    }
}

#[test]
fn a_second_item_reload_without_a_sidecar_keeps_the_active_upgrade_profile() {
    let first = TestDirectory::new().unwrap();
    let second = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let mut generation = load_season(None);
    change_upgrade_curve(&first, |rules| {
        rules.replacen("required_levels_per_upgrade = 5", "required_levels_per_upgrade = 6", 1)
    })
    .unwrap();
    generation.reload_items(&catalog_file(&first, &seed).unwrap()).unwrap();
    let profile = generation
        .items()
        .get("wings_of_dragon")
        .unwrap()
        .upgrade_profile
        .unwrap();
    assert_eq!(profile.required_levels_per_upgrade, 6);
    drop(first);

    let file = catalog_file(&second, &seed.replacen("durability = 18", "durability = 19", 1)).unwrap();
    generation.reload_items(&file).unwrap();
    assert_eq!(generation.items().get("small_axe").unwrap().durability, 19);
    assert_eq!(
        generation.items().get("wings_of_dragon").unwrap().upgrade_profile,
        Some(profile)
    );
}

#[test]
fn published_items_match_the_baseline() {
    let generation = load_season(None);
    let mut baseline = generation.clone();
    let folder = TestDirectory::new().unwrap();
    let file = catalog_file(&folder, include_str!("fixtures/items-before-upgrade-profiles.toml")).unwrap();
    baseline.reload_items(&file).unwrap();
    let published = generation.items();
    let previous = baseline.items();
    assert_eq!(published.definitions().count(), 28);
    assert_eq!(published.definitions().count(), previous.definitions().count());
    assert_eq!(published.durability_rules(), previous.durability_rules());
    for expected in previous.definitions() {
        let actual = published.get(&expected.key.0).unwrap();
        let mut original_fields = actual.clone();
        original_fields.upgrade_profile = None;
        assert_eq!(&original_fields, expected, "{}", expected.key.0);
        for level in 0..=expected.max_level {
            compare_upgrade_options(published, previous, expected, level);
        }
    }
}

fn compare_upgrade_options(
    published: &game::items::ItemCatalog,
    previous: &game::items::ItemCatalog,
    expected: &game::items::ItemDefinition,
    level: u8,
) {
    let additional = if expected.options.contains(&OptionKind::Additional) {
        7
    } else {
        0
    };
    let excellent_allowed = expected.options.contains(&OptionKind::Excellent);
    for grade in 0..=additional {
        for excellent in [false, true]
            .into_iter()
            .filter(|enabled| !enabled || excellent_allowed)
        {
            let mut item = ItemInstance {
                definition: expected.key.clone(),
                ..plain_kris(level, 1)
            };
            if grade != 0 {
                item.options.insert(OptionKind::Additional, grade);
            }
            if excellent {
                item.options.insert(OptionKind::Excellent, 63);
            }
            let attribute = |catalog: &game::items::ItemCatalog| {
                catalog
                    .validate_instance(&item)?
                    .attributes(&item, catalog.durability_rules())
            };
            let actual = attribute(published);
            let baseline = attribute(previous);
            assert!(baseline.is_ok(), "{item:?}: {baseline:?}");
            assert_eq!(actual, baseline, "{item:?}");
        }
    }
}

#[test]
fn legacy_grants_skill_requires_the_explicit_skill_option() {
    let folder = TestDirectory::new().unwrap();
    let seed = include_str!("fixtures/items-before-upgrade-profiles.toml");
    let candidate = seed.replace("\"skill\", \"luck\"", "\"luck\"");
    assert_ne!(candidate, seed);
    let file = catalog_file(&folder, &candidate).unwrap();
    let error = load_season(None).reload_items(&file).unwrap_err().to_string();
    assert!(
        error.contains("short_bow") && error.contains("needs both the skill option and a skill"),
        "{error}"
    );
}

#[test]
fn wing_upgrade_profiles_keep_distinct_requirements_and_defense() {
    let folder = TestDirectory::new().unwrap();
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let file = folder.path().join("items.toml");
    fs::write(
        &file,
        format!(
            "{seed}
[items.test_first_wings]
client = {{ group = 12, number = 0 }}
size = [3, 3]
classes = 'all'
base_level = 100
requires = {{ level = 100 }}
equip = 'wings'
armor = {{ defense = 20 }}
durability = 100
upgrade = {{ profile = 'first_wings', max = 13 }}

[items.test_cape]
client = {{ group = 13, number = 30 }}
size = [3, 3]
classes = 'all'
base_level = 100
requires = {{ level = 100 }}
equip = 'wings'
armor = {{ defense = 20 }}
durability = 100
upgrade = {{ profile = 'cape', max = 13 }}
"
        ),
    )
    .unwrap();
    let mut generation = load_season(None);
    generation.reload_items(&file).unwrap();
    let catalog = generation.items();
    for (key, required_level, defense) in [
        ("test_first_wings", 112, 29),
        ("wings_of_dragon", 230, 36),
        ("test_cape", 112, 29),
    ] {
        let instance = ItemInstance {
            definition: ItemKey(key.into()),
            ..plain_kris(3, 20)
        };
        let item = catalog.validate_instance(&instance).unwrap();
        let attributes = item.attributes(&instance, catalog.durability_rules()).unwrap();
        assert_eq!(attributes.requirements.level, required_level, "{key}");
        assert_eq!(attributes.defense, Some(defense), "{key}");
    }
}

#[test]
fn published_second_wing_options_require_second_wing_identity() -> std::io::Result<()> {
    for (group, number, profile, field) in [
        (12, 0, "", "options"),
        (13, 30, "", "options"),
        (12, 2, "first_wings", "options"),
        (13, 30, "cape", "options"),
        (12, 0, "second_wings", "upgrade"),
        (13, 30, "second_wings", "upgrade"),
    ] {
        reject_published_wings((group, number), profile, "options = ['second_wings']", field)?;
    }
    Ok(())
}

#[test]
fn published_wing_upgrade_profiles_require_matching_client_identity() -> std::io::Result<()> {
    for (group, number, profile) in [
        (12, 0, "second_wings"),
        (12, 2, "cape"),
        (12, 3, "first_wings"),
        (12, 6, "cape"),
        (13, 30, "first_wings"),
        (13, 30, "second_wings"),
    ] {
        reject_published_wings((group, number), profile, "", "upgrade")?;
    }
    Ok(())
}

fn reject_published_wings((group, number): (u8, u8), profile: &str, options: &str, field: &str) -> std::io::Result<()> {
    let folder = TestDirectory::new()?;
    let seed = fs::read_to_string(season().join("content/items.toml"))?;
    let upgrade = if profile.is_empty() {
        String::new()
    } else {
        format!("upgrade = {{ profile = '{profile}', max = 13 }}")
    };
    let candidate = format!(
        "{seed}
[items.test_invalid_wings]
client = {{ group = {group}, number = {number} }}
size = [3, 3]
classes = 'all'
base_level = 100
equip = 'wings'
armor = {{ defense = 20 }}
durability = 100
{upgrade}
{options}
"
    );
    let file = catalog_file(&folder, &candidate)?;
    let line = candidate
        .lines()
        .enumerate()
        .filter(|(_, line)| line.starts_with(field))
        .last()
        .ok_or_else(|| std::io::Error::other(format!("missing {field} in fixture")))?
        .0
        + 1;
    let Err(error) = load_season(None).reload_items(&file) else {
        panic!("accepted ({group}, {number}) with profile {profile:?} and {options:?}");
    };
    let error = error.to_string();
    assert!(
        error.contains(&format!("items.toml:{line}: item \"test_invalid_wings\": {field}:")),
        "{error}"
    );
    Ok(())
}

#[test]
fn published_catalog_errors_name_the_item_and_field() {
    let folder = TestDirectory::new().unwrap();
    let mut generation = load_season(None);
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let kris = seed.split("\n\n").next().unwrap();
    for (text, field) in [
        (seed.replacen("base_level = 6", "unexpected = 6", 1), "unexpected"),
        (format!("{seed}\n{kris}"), "duplicate"),
        (
            seed.replacen("durability = 20", "shield = { blocking = 3 }\ndurability = 20", 1),
            "shield",
        ),
    ] {
        let file = catalog_file(&folder, &text).unwrap();
        let error = generation.reload_items(&file).unwrap_err().to_string();
        assert!(
            error.contains("items.toml:") && error.contains("kris") && error.contains(field),
            "{error}"
        );
    }
}

const PUBLISHED_CROSSBOW_AND_BOLT: &str = "
[items.test_crossbow]
client = { group = 4, number = 8 }
size = [2, 2]
classes = ['fairy_elf']
base_level = 3
equip = 'right_hand'
weapon = { family = 'crossbow', two_handed = true, damage = [1, 2], attack_speed = 20 }
durability = 20
upgrade = { profile = 'standard', max = 13 }
options = ['luck', 'additional_damage', 'excellent_weapon']

[items.test_bolt]
client = { group = 4, number = 7 }
size = [1, 1]
classes = ['fairy_elf']
equip = 'left_hand'
ammunition = 'bolt'
quantity = 255
";

const LEGACY_CROSSBOW_AND_BOLT: &str = "
[[item]]
key = 'test_crossbow'
client = { group = 4, number = 8 }
size = [2, 2]
classes = [{ key = 'fairy_elf' }]
base_level = 3
equip = 'crossbow'
weapon = { damage = [1, 2], attack_speed = 20 }
durability = 20
max_level = 13
options = ['luck', 'additional', 'excellent']

[[item]]
key = 'test_bolt'
client = { group = 4, number = 7 }
size = [1, 1]
classes = [{ key = 'fairy_elf' }]
base_level = 0
equip = 'bolt'
durability = 255
";

#[test]
fn crossbow_and_bolt_keep_their_equipment_kinds_in_both_formats() {
    let folder = TestDirectory::new().unwrap();
    let mut generation = load_season(None);
    let seed = fs::read_to_string(season().join("content/items.toml")).unwrap();
    let published = format!("{seed}{PUBLISHED_CROSSBOW_AND_BOLT}");
    let seed = include_str!("fixtures/items-before-upgrade-profiles.toml");
    let legacy = format!("{seed}{LEGACY_CROSSBOW_AND_BOLT}");
    let file = catalog_file(&folder, &legacy).unwrap();
    generation.reload_items(&file).unwrap();
    let before = generation.items().clone();
    let profile = fs::read_to_string(season().join("content/upgrades.toml")).unwrap();
    fs::write(folder.path().join("upgrades.toml"), profile).unwrap();
    let file = catalog_file(&folder, &published).unwrap();
    generation.reload_items(&file).unwrap();
    for (key, equip) in [("test_crossbow", EquipKind::Crossbow), ("test_bolt", EquipKind::Bolt)] {
        let mut definition = generation.items().get(key).unwrap().clone();
        assert_eq!(definition.equip, Some(equip));
        definition.upgrade_profile = None;
        assert_eq!(&definition, before.get(key).unwrap());
    }
}

use std::fmt::Display;
use std::path::Path;

use content::{Generation, load_for_world};
use game::inventory::equipment::EquipmentItem;
use game::items::{ItemInstance, ItemKey, Requirements};
use game::{ClassKey, CombatAttributes};
use support::TestDirectory;

mod support;

/// Unwraps in helpers, which the test lint exception does not cover.
fn ok<T, E: Display>(result: Result<T, E>) -> T {
    match result {
        Ok(value) => value,
        Err(error) => panic!("{error}"),
    }
}

fn found<T>(value: Option<T>, what: &str) -> T {
    let Some(value) = value else {
        panic!("{what} is missing");
    };
    value
}

fn season_1() -> Generation {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    ok(load_for_world(&root, "repack-1.02i", None, None).map(|server| server.generation))
}

fn attributes(generation: &Generation, class: &str, agility: u16, held: &[(usize, &str)]) -> CombatAttributes {
    let data = found(
        generation
            .classes
            .iter()
            .find(|data| data.key == ClassKey(class.to_owned())),
        class,
    );
    let stats = Requirements {
        level: 1,
        strength: data.strength,
        agility,
        vitality: data.vitality,
        energy: data.energy,
        command: data.command,
    };
    let instances: Vec<_> = held
        .iter()
        .map(|&(slot, key)| {
            let definition = found(generation.items().get(key), key);
            let instance = ItemInstance {
                definition: ItemKey(key.to_owned()),
                level: 0,
                durability: definition.durability,
                options: Default::default(),
            };
            (slot, definition, instance)
        })
        .collect();
    let mut equipment = [None; 12];
    for (slot, definition, instance) in &instances {
        equipment[*slot] = Some(EquipmentItem { definition, instance });
    }
    let class = found(data.class_combat(), "combat coefficients");
    ok(CombatAttributes::of(
        &class,
        stats,
        &equipment,
        generation.items().durability_rules(),
    ))
}

#[test]
fn every_season_1_class_declares_combat_coefficients() {
    let generation = season_1();
    assert_eq!(generation.classes.len(), 5);
    assert!(generation.classes.iter().all(|class| class.class_combat().is_some()));
}

#[test]
fn season_1_data_gives_the_reference_values_for_new_characters() {
    let generation = season_1();
    let knight = attributes(&generation, "dark_knight", 20, &[]);
    assert_eq!((knight.right_hand, knight.attack_rating), ([4, 7], 42));
    assert_eq!((knight.max_health, knight.max_mana, knight.max_ag), (110.0, 20.0, 25));
    let wizard = attributes(&generation, "dark_wizard", 18, &[]);
    assert_eq!((wizard.right_hand, wizard.magic_damage), ([2, 4], [3, 7]));
    let elf = attributes(&generation, "fairy_elf", 25, &[(0, "arrow"), (1, "short_bow")]);
    assert_eq!(elf.left_hand, [6, 11]);
    let gladiator = attributes(&generation, "magic_gladiator", 26, &[]);
    assert_eq!(
        (gladiator.right_hand, gladiator.defense, gladiator.dodge),
        ([3, 6], 3, 8)
    );
    let lord = attributes(&generation, "dark_lord", 20, &[]);
    assert_eq!((lord.right_hand, lord.defense, lord.dodge), ([3, 6], 2, 6));
}

#[test]
fn season_1_kris_and_small_axe_match_the_evidence() {
    let generation = season_1();
    let kris = attributes(&generation, "dark_knight", 26, &[(0, "kris")]);
    assert_eq!((kris.right_hand, kris.attack_speed), ([10, 18], 51));
    let axe = attributes(&generation, "dark_knight", 26, &[(0, "small_axe")]);
    assert_eq!((axe.right_hand, axe.attack_speed), ([5, 13], 21));
}

fn copy_tree(from: &Path, to: &Path) {
    ok(std::fs::create_dir_all(to));
    for entry in ok(std::fs::read_dir(from)) {
        let entry = ok(entry);
        let target = to.join(entry.file_name());
        if ok(entry.file_type()).is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            ok(std::fs::copy(entry.path(), target));
        }
    }
}

fn rejection_after_profile_edit(edit: impl FnOnce(String) -> String, override_text: &str) -> String {
    let folder = ok(TestDirectory::new());
    let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    copy_tree(&season, folder.path());
    let profile = folder.path().join("profiles/repack-1.02i.toml");
    ok(std::fs::write(&profile, edit(ok(std::fs::read_to_string(&profile)))));
    let world = folder.path().join("world.toml");
    ok(std::fs::write(&world, override_text));
    match load_for_world(folder.path(), "repack-1.02i", Some(&world), None) {
        Ok(_) => panic!("the invalid profile loaded"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn missing_combat_settings_name_the_generation_and_table() {
    for key in ["lucky_hit_percent", "lucky_damage_percent", "excellent_extra_percent"] {
        let folder = ok(TestDirectory::new());
        let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
        copy_tree(&season, folder.path());
        let manifest = folder.path().join("generation.toml");
        let text = ok(std::fs::read_to_string(&manifest));
        let table_line = found(
            text.lines().position(|line| line.starts_with("[combat]")),
            "combat table",
        ) + 1;
        let line = found(text.lines().find(|line| line.starts_with(key)), key);
        ok(std::fs::write(&manifest, text.replacen(line, "", 1)));
        let Err(error) = load_for_world(folder.path(), "repack-1.02i", None, None) else {
            panic!("loaded a generation without combat.{key}");
        };
        let expected = format!("generation.toml:{table_line}: missing rule combat.{key}");
        assert!(error.to_string().contains(&expected), "{error}");
    }
}

#[test]
fn an_undeclared_combat_table_names_the_generation() {
    let folder = ok(TestDirectory::new());
    let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    copy_tree(&season, folder.path());
    let manifest = folder.path().join("generation.toml");
    let text = ok(std::fs::read_to_string(&manifest));
    let (before, combat) = found(text.split_once("\n[combat]"), "combat table");
    let (_, after) = found(combat.split_once("\n["), "a table after combat");
    ok(std::fs::write(&manifest, format!("{before}\n[{after}")));

    let Err(error) = load_for_world(folder.path(), "repack-1.02i", None, None) else {
        panic!("loaded a generation without a combat table");
    };
    assert!(
        error
            .to_string()
            .contains("generation.toml:1: missing rule combat.lucky_hit_percent"),
        "{error}"
    );
}

#[test]
fn a_declared_drop_table_requires_an_excellent_mask() {
    let error = rejection_after_profile_edit(
        |profile| {
            let line = found(
                profile.lines().find(|line| line.starts_with("excellent_mask_below")),
                "excellent mask",
            );
            profile.replacen(line, "", 1)
        },
        "",
    );
    assert!(
        error.contains("repack-1.02i.toml:18:") && error.contains("loot.monsters.excellent_mask_below"),
        "{error}"
    );
}

#[test]
fn an_override_cannot_hide_an_invalid_excellent_mask_in_the_profile() {
    let error = rejection_after_profile_edit(
        |profile| profile.replace("[100, 32, 32, 0, 0, 0]", "[99, 32, 32, 0, 0, 0]"),
        "[loot.monsters]\nexcellent_mask_below = [100, 40, 30, 0, 0, 0]\n",
    );
    assert!(
        error.contains("repack-1.02i.toml:21:") && error.contains("loot.monsters.excellent_mask_below"),
        "{error}"
    );
}

/// Loads season 1 with one line of the Dark Knight's combat table replaced.
fn load_with(old: &str, new: &str) -> Result<(), String> {
    let folder = ok(TestDirectory::new());
    let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    copy_tree(&season, folder.path());
    let path = folder.path().join("content/classes.toml");
    let text = ok(std::fs::read_to_string(&path));
    let knight = found(text.find("key = \"dark_knight\""), "the Dark Knight");
    let (before, after) = text.split_at(knight);
    assert!(after.contains(old), "{old}");
    ok(std::fs::write(
        &path,
        format!("{before}{}", after.replacen(old, new, 1)),
    ));
    load_for_world(folder.path(), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .map(|_| ())
        .map_err(|error| error.to_string())
}

#[test]
fn a_set_can_only_start_at_the_helm_or_armor_slot() {
    let with_slot = |slot: u8| load_with("dual_wield_percent = 55", &format!("set_first_slot = {slot}"));
    for slot in [2, 3] {
        assert_eq!(with_slot(slot), Ok(()));
    }
    for slot in [0, 1, 4, 7, 255] {
        let error = with_slot(slot).expect_err("rejected");
        assert!(
            error.contains("classes.toml:") && error.contains("set_first_slot"),
            "{error}"
        );
    }
}

#[test]
fn inverted_damage_divisors_are_rejected() {
    let with_divisors = |value: &str| load_with("damage_divisors = [7, 4]", &format!("damage_divisors = {value}"));
    assert_eq!(with_divisors("[4, 4]"), Ok(()));
    let error = with_divisors("[4, 7]").expect_err("rejected");
    assert!(
        error.contains("classes.toml:") && error.contains("damage_divisors"),
        "{error}"
    );
}

#[test]
fn the_two_weapon_share_is_a_percentage_from_1_to_100() {
    let with_share = |share: u16| load_with("dual_wield_percent = 55", &format!("dual_wield_percent = {share}"));
    for share in [1, 100] {
        assert_eq!(with_share(share), Ok(()));
    }
    for share in [0, 101, u16::MAX] {
        let error = with_share(share).expect_err("rejected");
        assert!(
            error.contains("classes.toml:") && error.contains("dual_wield_percent"),
            "{error}"
        );
    }
}

#[test]
fn a_new_dark_lord_keeps_the_resources_of_this_generation() {
    let generation = season_1();
    let lord = attributes(&generation, "dark_lord", 20, &[]);
    assert_eq!((lord.max_health, lord.max_mana, lord.max_ag), (110.0, 60.0, 16));
}

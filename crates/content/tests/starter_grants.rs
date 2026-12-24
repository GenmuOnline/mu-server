#[path = "support/item_edit.rs"]
mod item_edit;
mod support;

use item_edit::edit_item;

use std::fs;
use std::num::NonZeroU8;
use std::path::Path;

use content::{ClassData, Generation, StarterAddition, load_for_world};
use game::ClassKey;
use game::inventory::equipment::{EquipmentItem, Wearer, validate_equipment};
use game::items::{ItemInstance, ItemKey, OptionKind, Requirements};
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const EXAMPLE: &str = include_str!("../../../config/content.example.toml");

fn world(settings: &str) -> Result<Generation, Box<dyn std::error::Error>> {
    let root = TestDirectory::new()?;
    let path = root.path().join("rewards.toml");
    fs::write(&path, settings)?;
    Ok(load_for_world(Path::new(SEASON), "repack-1.02i", Some(&path), None)?)
}

fn class<'a>(world: &'a Generation, name: &str) -> Option<&'a ClassData> {
    world.classes.iter().find(|c| c.key.0 == name)
}

#[test]
fn the_example_grants_no_extra_items_until_enabled() {
    let normal = load_for_world(Path::new(SEASON), "repack-1.02i", None, None).expect("season 1");
    let example = world(EXAMPLE).unwrap();
    let enabled = world(&EXAMPLE.replacen("enabled = false", "enabled = true", 1)).unwrap();
    for base in &normal.classes {
        let key = &base.key.0;
        assert_eq!(class(&example, key).unwrap().starter_items, base.starter_items);
        let items = &class(&enabled, key).unwrap().starter_items;
        if matches!(key.as_str(), "dark_lord" | "fairy_elf") {
            assert_eq!(items.len(), base.starter_items.len() + 2);
            assert_eq!(items[&12].definition.0, "ring_of_warrior_40");
            assert_eq!(items[&13].definition.0, "ring_of_warrior_80");
        } else {
            assert_eq!(*items, base.starter_items);
        }
    }
}

#[test]
fn the_fixed_ring_level_selects_the_name_but_both_fingers_require_level_94() {
    let world = load_for_world(Path::new(SEASON), "repack-1.02i", None, None).expect("season 1");
    for (level, name, durability) in [
        (0, "wizard_ring", 30),
        (1, "ring_of_warrior_40", 31),
        (2, "ring_of_warrior_80", 32),
    ] {
        let definition = world.items().from_client(13, 20, level).expect("valid catalog entry");
        assert_eq!(definition.key.0, name);
        assert_eq!(definition.durability, durability);
        let instance = ItemInstance {
            definition: ItemKey(name.into()),
            durability,
            level: 0,
            options: Default::default(),
        };
        let mut gear = [None; 12];
        gear[10] = Some(EquipmentItem {
            definition,
            instance: &instance,
        });
        gear[11] = gear[10];
        let mut wearer = Wearer {
            class: &class(&world, "dark_lord").unwrap().key,
            promoted: false,
            stats: Requirements {
                level: 93,
                ..Default::default()
            },
        };
        assert!(validate_equipment(&gear, &wearer).is_err());
        wearer.stats.level = 94;
        validate_equipment(&gear, &wearer).unwrap();
        gear[9] = gear[10].take();
        assert!(validate_equipment(&gear, &wearer).is_err());
    }
}

#[test]
fn all_classes_receive_copies_around_later_fixed_items_and_class_overrides() {
    let world = world(
        r#"
[[starter_grant]]
enabled = true
items = [{ item = "kris", count = 2, level = 3, durability = 9, options = { luck = 1 } }]
[[starter_grant]]
enabled = true
classes = ["dark_knight"]
items = [{ item = "box_of_luck", slot = 22 }]
[[class]]
key = "dark_knight"
starter_items = [{ slot = 12, item = "small_shield" }]
"#,
    )
    .unwrap();
    for data in &world.classes {
        let slots = if data.key.0 == "dark_knight" {
            [15, 16]
        } else {
            [12, 13]
        };
        for slot in slots {
            let item = &data.starter_items[&slot];
            assert_eq!(item.definition.0, "kris");
            assert_eq!(
                [item.level, item.durability, item.options[&OptionKind::Luck]],
                [3, 9, 1]
            );
        }
    }
    let knight = &class(&world, "dark_knight").unwrap().starter_items;
    assert_eq!(knight.len(), 4);
    assert_eq!(knight[&12].definition.0, "small_shield");
    assert_eq!(knight[&22].definition.0, "box_of_luck");
}

#[test]
fn invalid_grants_never_publish_a_partial_kit() {
    for (filter, item, message) in [
        ("classes = []", "item = 'kris'", "classes"),
        ("classes = ['unknown']", "item = 'kris'", "unknown"),
        ("classes = ['fairy_elf','fairy_elf']", "item = 'kris'", "duplicate"),
        ("", "item = 'missing'", "unknown definition"),
        ("", "item = 'ring_of_warrior_40', level = 1", "invalid upgrade level"),
        ("", "item = 'ring_of_warrior_80', slot = 10", "requirements"),
        ("", "item = 'box_of_luck', count = 65", "space"),
        ("", "item = 'kris', count = 33", "space"),
        ("", "item = 'kris', slot = 12, count = 2", "count"),
        ("", "item = 'kris', count = 0", "zero"),
        (
            "",
            "item = 'box_of_luck', slot = 12 }, { item = 'kris', slot = 12",
            "starter slot",
        ),
    ] {
        let contents = format!("[[starter_grant]]\nenabled = true\n{filter}\nitems = [{{ {item} }}]\n");
        let error = world(&contents).unwrap_err().to_string();
        assert!(error.contains("rewards.toml:") && error.contains(message), "{error}");
    }
}

#[test]
fn a_catalog_reload_checks_the_grants_before_replacing_any_kits() {
    let mut world = world(
        r#"
[[starter_grant]]
enabled = true
items = [{ item = "kris", slot = 0 }]
classes = ["magic_gladiator"]
[[class]]
key = "magic_gladiator"
starter_items = []
"#,
    )
    .unwrap();
    let root = TestDirectory::new().unwrap();
    let path = root.path().join("items.toml");
    let catalog = season_items();
    fs::write(&path, edit_item(&catalog, "kris", "strength = 39", "strength = 999")).unwrap();
    assert!(world.reload_items(&path).is_err());
    assert_eq!(
        class(&world, "magic_gladiator").unwrap().starter_items[&0].definition.0,
        "kris"
    );
    assert_eq!(
        world
            .items()
            .get("kris")
            .expect("valid catalog entry")
            .requirements
            .strength,
        39
    );
}

fn addition(class: &str, item: &str, slot: Option<u8>) -> StarterAddition {
    StarterAddition {
        class: ClassKey(class.into()),
        item: ItemKey(item.into()),
        slot,
        count: NonZeroU8::MIN,
        level: 0,
        durability: None,
        options: Default::default(),
        file: "welcome.luau".into(),
        line: 7,
    }
}

#[test]
fn memory_and_toml_build_the_same_kit() {
    let base = world("").unwrap();
    let expected = world(
        "[[starter_grant]]\nenabled = true\nitems = [{ item = 'kris', count = 2, level = 3, durability = 9, options = { luck = 1 } }]",
    ).unwrap();
    let additions = base
        .classes
        .iter()
        .map(|data| StarterAddition {
            count: NonZeroU8::new(2).unwrap(),
            level: 3,
            durability: Some(9),
            options: [(OptionKind::Luck, 1)].into(),
            ..addition(&data.key.0, "kris", None)
        })
        .collect::<Vec<_>>();
    let prepared = base.starter_classes(&additions).unwrap();
    assert_eq!(prepared.len(), expected.classes.len());
    for data in &prepared {
        assert_eq!(data.starter_items, class(&expected, &data.key.0).unwrap().starter_items);
        for slot in [12, 13] {
            let item = &data.starter_items[&slot];
            assert_eq!(item.definition.0, "kris");
            assert_eq!(
                (item.level, item.durability, item.options[&OptionKind::Luck]),
                (3, 9, 1)
            );
            assert_eq!(data.starter_origin(slot), Some((Path::new("welcome.luau"), 7)));
        }
    }
}

#[test]
fn later_fixed_items_keep_their_places() {
    let mut base = world(
        "[[class]]\nkey = 'dark_lord'\nstarter_items = []\n[[starter_grant]]\nenabled = true\nitems = [{item = 'box_of_luck'}]",
    ).unwrap();
    let fixed = addition("dark_lord", "ring_of_warrior_40", Some(12));
    let candidate = base.starter_classes(std::slice::from_ref(&fixed)).unwrap();
    assert_eq!(
        class(&base, "dark_lord").unwrap().starter_items[&12].definition.0,
        "box_of_luck"
    );
    base.classes = candidate;
    base.classes = base.starter_classes(&[fixed]).unwrap();
    let lord = class(&base, "dark_lord").unwrap();
    assert_eq!(lord.starter_items.len(), 2);
    assert_eq!(lord.starter_items[&12].definition.0, "ring_of_warrior_40");
    assert_eq!(lord.starter_items[&12].durability, 31);
    assert_eq!(lord.starter_items[&13].definition.0, "box_of_luck");
    let (source, line) = lord.starter_origin(13).unwrap();
    assert!(source.ends_with("rewards.toml"));
    assert_eq!(line, 6);
}

#[test]
fn removing_additions_restores_the_configured_kit_and_its_origins() {
    let mut base = world("[[class]]\nkey = 'dark_lord'\nstarter_items = [{item = 'box_of_luck'}]").unwrap();
    let ring = addition("dark_lord", "ring_of_warrior_40", None);
    base.classes = base.starter_classes(std::slice::from_ref(&ring)).unwrap();
    base.classes = base.starter_classes(&[ring]).unwrap();
    assert_eq!(class(&base, "dark_lord").unwrap().starter_items.len(), 2);
    base.classes = base.starter_classes(&[]).unwrap();
    let restored = class(&base, "dark_lord").unwrap();
    assert_eq!(restored.starter_items.len(), 1);
    assert_eq!(restored.starter_items[&12].definition.0, "box_of_luck");
    assert!(restored.starter_origin(13).is_none());
}

#[test]
fn fixed_slots_report_both_sources_even_for_partial_overlap() {
    let base = world(
        "[[starter_grant]]\nenabled = true\nitems = [\n {item = 'kris', slot = 12},\n {item = 'box_of_luck', slot = 13}\n]",
    ).unwrap();
    for slot in [12, 20] {
        let entry = addition("dark_lord", "ring_of_warrior_40", Some(slot));
        let error = base.starter_classes(&[entry]).unwrap_err().to_string();
        assert!(
            error.contains("welcome.luau:7:") && error.contains("rewards.toml:4"),
            "{error}"
        );
        assert!(error.contains("dark_lord"), "{error}");
    }
}

#[test]
fn failed_additions_preserve_every_class() {
    let mut base = world("").unwrap();
    let configured = base.classes.clone();
    let first = addition("dark_wizard", "ring_of_warrior_80", None);
    let current = addition("dark_lord", "box_of_luck", None);
    base.classes = base.starter_classes(&[current]).unwrap();
    let before = base.classes.clone();
    let ring = addition("dark_lord", "ring_of_warrior_40", Some(12));
    for (invalid, reason) in [
        (addition("ghost", "kris", None), "ghost"),
        (addition("dark_lord", "unknown", None), "unknown definition"),
        (
            StarterAddition {
                level: 1,
                ..ring.clone()
            },
            "invalid upgrade level",
        ),
        (
            StarterAddition {
                slot: Some(10),
                ..ring.clone()
            },
            "requirements",
        ),
        (
            StarterAddition {
                count: NonZeroU8::new(2).unwrap(),
                ..ring.clone()
            },
            "count",
        ),
        (
            StarterAddition {
                count: NonZeroU8::new(65).unwrap(),
                ..addition("dark_lord", "box_of_luck", None)
            },
            "space",
        ),
    ] {
        let invalid = StarterAddition { line: 41, ..invalid };
        let error = base.starter_classes(&[first.clone(), invalid]).unwrap_err().to_string();
        assert!(error.contains("welcome.luau:41:") && error.contains(reason), "{error}");
        assert_kits_match(&base.classes, &before);
        assert_kits_match(&base.starter_classes(&[]).unwrap(), &configured);
    }
}

#[test]
fn catalog_reloads_recheck_additions_and_keep_explicit_durability() {
    let mut base = world("[[class]]\nkey = 'magic_gladiator'\nstarter_items = []").unwrap();
    let weapon = addition("magic_gladiator", "kris", Some(0));
    let spare = StarterAddition {
        durability: Some(9),
        ..addition("magic_gladiator", "kris", None)
    };
    base.classes = base.starter_classes(&[weapon, spare]).unwrap();
    let dir = TestDirectory::new().unwrap();
    let path = dir.path().join("items.toml");
    let catalog = season_items();
    let changed = edit_item(&catalog, "kris", "durability = 20", "durability = 23");
    fs::write(&path, &changed).unwrap();
    base.reload_items(&path).unwrap();
    let active = class(&base, "magic_gladiator").unwrap().starter_items.clone();
    assert_eq!(active[&0].durability, 23);
    assert_eq!(active[&12].durability, 9);
    fs::write(&path, edit_item(&changed, "kris", "strength = 39", "strength = 999")).unwrap();
    let error = base.reload_items(&path).unwrap_err().to_string();
    assert!(
        error.contains("welcome.luau:7:") && error.contains("requirements"),
        "{error}"
    );
    assert_eq!(
        base.items()
            .get("kris")
            .expect("valid catalog entry")
            .requirements
            .strength,
        39
    );
    assert_eq!(class(&base, "magic_gladiator").unwrap().starter_items, active);
}

#[test]
fn a_conflicting_weapon_names_both_the_module_and_the_configured_bow() {
    let mut base = world("[[class]]\nkey = 'fairy_elf'\nstarter_items = [{item = 'short_bow', slot = 1}]").unwrap();
    let elf = base.classes.iter_mut().find(|c| c.key.0 == "fairy_elf").unwrap();
    elf.strength = 40;
    elf.agility = 40;
    let error = base
        .starter_classes(&[addition("fairy_elf", "kris", Some(0))])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("rewards.toml:3") && error.contains("welcome.luau:7"),
        "{error}"
    );
    assert!(error.contains("bow"), "{error}");
}

#[track_caller]
fn assert_kits_match(classes: &[ClassData], expected: &[ClassData]) {
    assert_eq!(classes.len(), expected.len());
    for (active, original) in classes.iter().zip(expected) {
        assert_eq!(active.key, original.key);
        assert_eq!(active.starter_items, original.starter_items);
        for slot in 0..=75 {
            assert_eq!(active.starter_origin(slot), original.starter_origin(slot));
        }
    }
}

#[test]
fn a_full_kit_identifies_the_module_that_reserved_the_missing_space() {
    let base = world("[[starter_grant]]\nenabled = true\nitems = [{item = 'box_of_luck', count = 64}]").unwrap();
    let ring = addition("dark_lord", "ring_of_warrior_40", Some(12));
    let error = base.starter_classes(&[ring]).unwrap_err().to_string();
    assert!(error.contains("rewards.toml:3") && error.contains("space"), "{error}");
    assert!(error.contains("12") && error.contains("welcome.luau:7"), "{error}");
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn season_items() -> String {
    let season = load_for_world(Path::new(SEASON), "repack-1.02i", None, None).expect("season 1");
    fs::read_to_string(season.items_file()).expect("season items")
}

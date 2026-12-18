mod support;

use std::fs;
use std::path::Path;

use content::{ClassData, Generation, load_for_server};
use game::inventory::equipment::{EquipmentItem, Wearer, validate_equipment};
use game::items::{ItemInstance, ItemKey, OptionKind, Requirements};
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const EXAMPLE: &str = include_str!("../../../config/content.example.toml");

fn world(settings: &str) -> Result<Generation, Box<dyn std::error::Error>> {
    let root = TestDirectory::new()?;
    let path = root.path().join("rewards.toml");
    fs::write(&path, settings)?;
    Ok(load_for_server(Path::new(SEASON), &path)?)
}

fn class<'a>(world: &'a Generation, name: &str) -> Option<&'a ClassData> {
    world.classes.iter().find(|c| c.key.0 == name)
}

#[test]
fn the_example_grants_no_extra_items_until_enabled() {
    let normal = content::load(Path::new(SEASON)).unwrap();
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
    let world = content::load(Path::new(SEASON)).unwrap();
    for (level, name, durability) in [
        (0, "wizard_ring", 30),
        (1, "ring_of_warrior_40", 31),
        (2, "ring_of_warrior_80", 32),
    ] {
        let definition = world.items.from_client(13, 20, level).unwrap();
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
    let catalog = fs::read_to_string(Path::new(SEASON).join("content/items.toml")).unwrap();
    fs::write(&path, catalog.replacen("strength = 39", "strength = 999", 1)).unwrap();
    assert!(world.reload_items(&path).is_err());
    assert_eq!(
        class(&world, "magic_gladiator").unwrap().starter_items[&0].definition.0,
        "kris"
    );
    assert_eq!(world.items.get("kris").unwrap().requirements.strength, 39);
}

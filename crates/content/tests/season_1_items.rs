//! The two item packages of season 1, loaded the way a generation that selects them would.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use content::{Generation, load_for_world};
use game::ClassKey;
use game::items::{ClassRequirement, ItemCatalog, ItemDefinition, ItemInstance, ItemKey};
use support::TestDirectory;

const EXTRACTED: &str = "repack-extracted";
const VM: &str = "repack-vm";

fn season() -> Generation {
    load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../generations/season-1")
            .as_path(),
    )
}

fn load(folder: &Path) -> Generation {
    load_for_world(folder, "repack-1.02i", None, None).unwrap_or_else(|error| panic!("{error}"))
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn with_catalog(catalog: &str) -> Generation {
    let folder = TestDirectory::new().expect("folder");
    let season = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    copy(&season, folder.path());
    let manifest = folder.path().join("generation.toml");
    let text = fs::read_to_string(&manifest).expect("manifest");
    let selected = text.replacen('\n', &format!("\ncatalog = \"{catalog}\"\n"), 1);
    fs::write(manifest, selected).expect("manifest");
    load(folder.path())
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("folder");
    for entry in fs::read_dir(from).expect("season") {
        let entry = entry.expect("entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy");
        }
    }
}

fn droppable_by_group(catalog: &ItemCatalog) -> [usize; 16] {
    let mut counts = [0; 16];
    for item in catalog.definitions().filter(|item| item.drops) {
        counts[usize::from(item.client.group)] += 1;
    }
    counts
}

#[test]
fn each_catalog_counts_its_droppable_items_by_group() {
    for (catalog, expected) in [
        (VM, [25, 9, 15, 11, 22, 13, 17, 28, 32, 32, 32, 32, 17, 10, 16, 19]),
        (
            EXTRACTED,
            [25, 9, 14, 11, 20, 12, 17, 29, 32, 32, 32, 32, 17, 23, 25, 19],
        ),
    ] {
        let generation = with_catalog(catalog);
        assert_eq!(droppable_by_group(generation.items()), expected, "{catalog}");
    }
}

#[test]
fn the_kris_requirements_follow_the_selected_catalog() {
    for (catalog, expected) in [(VM, [26, 35, 53, 71]), (EXTRACTED, [26, 38, 56, 74])] {
        let generation = with_catalog(catalog);
        let kris = generation.items().get("kris").expect("kris");
        let strength = [0, 3, 8, 13].map(|level| {
            let instance = ItemInstance {
                definition: ItemKey("kris".to_owned()),
                level,
                durability: 1,
                options: Default::default(),
            };
            kris.requirements(&instance).expect("kris").strength
        });
        assert_eq!(strength, expected, "{catalog}");
    }
}

#[test]
fn published_items_keep_their_identity_in_every_catalog() {
    let published = season();
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for old in published.items().definitions() {
            let new = generation.items().get(&old.key.0).expect("published key");
            assert_eq!(
                (new.client, new.size, new.equip, new.max_level, &new.options),
                (old.client, old.size, old.equip, old.max_level, &old.options),
                "{catalog} {}",
                old.key.0
            );
        }
    }
}

// The numbers each package changes on published items, as reviewed from the importer's report.
fn reviewed(catalog: &str, item: &mut ItemDefinition) {
    let extracted = catalog == EXTRACTED;
    match item.key.0.as_str() {
        "apple" => item.base_level = 1,
        "healing_potion" | "mana_potion" => item.base_level = 25,
        "large_healing_potion" | "large_mana_potion" => item.base_level = 40,
        "wings_of_dragon" => item.classes.retain(|class| class.key.0 != "dark_lord"),
        _ => {}
    }
    if extracted {
        reviewed_extracted(item);
    } else if item.key.0 == "dark_raven" {
        item.requirements.level = 50;
        item.classes.push(ClassRequirement {
            key: ClassKey("magic_gladiator".to_owned()),
            promoted: false,
        });
    }
}

fn reviewed_extracted(item: &mut ItemDefinition) {
    let requirements = &mut item.requirements;
    match item.key.0.as_str() {
        "kris" => (requirements.strength, requirements.agility) = (40, 40),
        "short_bow" => (requirements.strength, requirements.agility) = (20, 80),
        "small_axe" => requirements.strength = 50,
        "short_sword" => requirements.strength = 60,
        "small_shield" => requirements.strength = 70,
        "wings_of_dragon" => (item.durability, item.defense) = (200, Some(45)),
        "box_of_luck" => item.base_level = 80,
        "dark_raven" => {
            item.base_level = 0;
            item.classes.clear();
        }
        "wizard_ring" => {
            (item.base_level, item.durability) = (50, 50);
            item.classes.retain(|class| class.key.0 != "dark_lord");
        }
        _ => {}
    }
}

// The order classes are written in carries no rule, and no published item says whether it drops.
fn comparable(mut item: ItemDefinition) -> ItemDefinition {
    item.classes.sort_by(|first, second| first.key.0.cmp(&second.key.0));
    item.drops = false;
    item
}

#[test]
fn the_reviewed_differences_are_the_only_ones() {
    let published = season();
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for old in published.items().definitions() {
            let mut expected = old.clone();
            reviewed(catalog, &mut expected);
            let new = generation.items().get(&old.key.0).expect("published key").clone();
            assert_eq!(comparable(new), comparable(expected), "{catalog} {}", old.key.0);
        }
    }
}

/// Keys whose saved copies could be refused after moving from one catalog to the other.
fn incompatible(from: &ItemCatalog, to: &ItemCatalog) -> Vec<String> {
    from.definitions()
        .filter(|old| to.get(&old.key.0).is_none_or(|new| refuses(old, new)))
        .map(|old| old.key.0.clone())
        .collect()
}

fn refuses(old: &ItemDefinition, new: &ItemDefinition) -> bool {
    let classes = |item: &ItemDefinition| -> BTreeSet<_> {
        item.classes
            .iter()
            .map(|class| (class.key.0.clone(), class.promoted))
            .collect()
    };
    let worn = old.equip.is_some();
    (new.client, new.size, new.equip) != (old.client, old.size, old.equip)
        || new.max_level < old.max_level
        || !new.options.is_superset(&old.options)
        || (worn && (new.durability < old.durability || !classes(new).is_superset(&classes(old))))
}

// Moving saved items between catalogs is a coordinated migration for every key listed here.
const VM_TO_EXTRACTED: &str = "bolt bone_blade bronze_shield chaos_dragon_axe chaos_lightning_staff dark_raven \
    dragon_shield explosion_blade grand_viper_staff knight_blade ring_of_ice ring_of_poison sylph_wind_bow \
    transformation_ring wings_of_dragon wizard_ring";

const EXTRACTED_TO_VM: &str = "antidote armor_of_guardman battle_scepter blade blood_bone bone_blade \
    divine_sword_of_archangel double_axe falchion flail fruit gladius great_lord_scepter great_scepter \
    jewel_of_guardian katana lord_scepter lost_map mace master_scepter morning_star pendant_of_ability \
    pendant_of_ice pendant_of_water pendant_of_wind ring_of_earth ring_of_fire ring_of_magic ring_of_wind \
    scroll_of_archangel serpent_sword siege_potion solei_scepter sword_of_assassin sylphid_ray_helm \
    symbol_of_kundun tomahawk wizard_ring xin_hua";

#[test]
fn switching_catalogs_names_every_incompatible_definition() {
    let (vm, extracted) = (with_catalog(VM), with_catalog(EXTRACTED));

    for (from, to, expected) in [(&vm, &extracted, VM_TO_EXTRACTED), (&extracted, &vm, EXTRACTED_TO_VM)] {
        let listed: Vec<_> = expected.split_whitespace().collect();
        assert_eq!(incompatible(from.items(), to.items()), listed);
    }
}

#[test]
fn a_dropped_ring_or_pendant_can_come_upgraded_in_every_catalog() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for (key, level) in [("ring_of_ice", 3), ("pendant_of_fire", 5)] {
            let dropped = ItemInstance {
                definition: ItemKey(key.to_owned()),
                level,
                durability: 1,
                options: Default::default(),
            };
            let found = generation.items().validate_instance(&dropped);
            assert!(found.is_ok(), "{catalog} {key}: {found:?}");
        }
    }
}

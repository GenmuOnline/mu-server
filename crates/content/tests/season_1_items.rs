//! The two item packages of season 1, loaded the way a generation that selects them would.

#[path = "support/season_copy.rs"]
mod season_copy;
mod support;

use std::path::Path;

use content::{Generation, load_for_world};
use game::items::{EquipKind, ItemCatalog, ItemDefinition, ItemInstance, ItemKey, OptionKind};
use season_copy::season_copy;

const EXTRACTED: &str = "repack-extracted";
const VM: &str = "repack-vm";

// What characters hold today, whether or not the generation comes to select a package.
fn published() -> Generation {
    selecting(None)
}

fn with_catalog(catalog: &str) -> Generation {
    selecting(Some(catalog))
}

fn load(folder: &Path) -> Generation {
    load_for_world(folder, "repack-1.02i", None, None).unwrap_or_else(|error| panic!("{error}"))
}

fn selecting(catalog: Option<&str>) -> Generation {
    load(season_copy(catalog).path())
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

// No published item says whether it drops, so that flag alone comes from the source.
fn without_drop_flag(mut item: ItemDefinition) -> ItemDefinition {
    item.drops = false;
    item
}

#[test]
fn every_published_definition_is_carried_whole() {
    let published = published();
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for old in published.items().definitions() {
            let new = generation.items().get(&old.key.0).expect("published key").clone();
            assert_eq!(without_drop_flag(new), old.clone(), "{catalog} {}", old.key.0);
        }
    }
}

const VM_PUBLISHED_DROPS: &str = "apple arrow dark_raven healing_potion kris large_healing_potion \
    large_mana_potion mana_potion short_bow short_sword small_axe small_healing_potion small_mana_potion \
    small_shield";

const EXTRACTED_PUBLISHED_DROPS: &str = "apple box_of_luck dark_raven healing_potion kris large_healing_potion \
    large_mana_potion mana_potion short_bow short_sword small_axe small_healing_potion small_mana_potion \
    small_shield wizard_ring";

#[test]
fn the_published_items_that_drop_follow_each_source() {
    let published = published();
    for (catalog, expected) in [(VM, VM_PUBLISHED_DROPS), (EXTRACTED, EXTRACTED_PUBLISHED_DROPS)] {
        let generation = with_catalog(catalog);
        let dropping: Vec<_> = published
            .items()
            .definitions()
            .filter(|old| generation.items().get(&old.key.0).is_some_and(|new| new.drops))
            .map(|old| old.key.0.as_str())
            .collect();
        let expected: Vec<_> = expected.split_whitespace().collect();
        assert_eq!(dropping, expected, "{catalog}");
    }
}

/// Every upgrade and excellent state of a definition, at the fullest condition it allows.
#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn fullest_copies(item: &ItemDefinition, catalog: &ItemCatalog) -> Vec<ItemInstance> {
    let excellent = item.options.contains(&OptionKind::Excellent);
    (0..=item.max_level)
        .flat_map(|level| {
            let states = [Some(false), excellent.then_some(true)];
            states.into_iter().flatten().map(move |excellent| (level, excellent))
        })
        .map(|(level, excellent)| {
            let mut copy = ItemInstance {
                definition: item.key.clone(),
                level,
                durability: 0,
                options: Default::default(),
            };
            if excellent {
                copy.options.insert(OptionKind::Excellent, 1);
            }
            let worn = !matches!(item.equip, None | Some(EquipKind::Arrow | EquipKind::Raven));
            copy.durability = if worn && item.durability > 0 {
                let attributes = item
                    .attributes(&copy, catalog.durability_rules())
                    .expect("published copy");
                u8::try_from(attributes.max_durability).expect("client byte")
            } else {
                u8::MAX
            };
            copy
        })
        .collect()
}

#[test]
fn everything_a_character_can_hold_today_stays_valid_in_every_catalog() {
    let published = published();
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for old in published.items().definitions() {
            let new = generation.items().get(&old.key.0).expect("published key");
            assert_eq!((new.client, new.size, new.equip), (old.client, old.size, old.equip));
            assert!(covers_classes(new, old), "{catalog} {}", old.key.0);
            for copy in fullest_copies(old, published.items()) {
                let found = generation.items().validate_instance(&copy);
                assert!(found.is_ok(), "{catalog} {}: {found:?}", old.key.0);
            }
        }
        assert!(
            incompatible(published.items(), generation.items()).is_empty(),
            "{catalog}"
        );
    }
}

// Whoever could wear the old definition must still be able to wear the new one.
fn covers_classes(new: &ItemDefinition, old: &ItemDefinition) -> bool {
    old.classes.iter().all(|old| {
        new.classes
            .iter()
            .any(|new| new.key == old.key && (old.promoted || !new.promoted))
    })
}

/// Keys whose saved copies could be refused after moving from one catalog to the other.
fn incompatible(from: &ItemCatalog, to: &ItemCatalog) -> Vec<String> {
    from.definitions()
        .filter(|old| to.get(&old.key.0).is_none_or(|new| refuses(old, new)))
        .map(|old| old.key.0.clone())
        .collect()
}

fn refuses(old: &ItemDefinition, new: &ItemDefinition) -> bool {
    let worn = old.equip.is_some();
    (new.client, new.size, new.equip) != (old.client, old.size, old.equip)
        || new.max_level < old.max_level
        || !new.options.is_superset(&old.options)
        || (worn && (new.durability < old.durability || !covers_classes(new, old)))
}

// Moving saved items between catalogs is a coordinated migration for every key listed here.
const VM_TO_EXTRACTED: &str = "bronze_shield chaos_dragon_axe chaos_lightning_staff dragon_shield explosion_blade \
    grand_viper_staff knight_blade sylph_wind_bow transformation_ring";

const EXTRACTED_TO_VM: &str = "antidote armor_of_guardman battle_scepter blade blood_bone bone_blade \
    divine_sword_of_archangel double_axe falchion flail fruit gladius great_lord_scepter great_scepter \
    jewel_of_guardian katana lord_scepter lost_map mace master_scepter morning_star pendant_of_ability \
    pendant_of_ice pendant_of_water pendant_of_wind ring_of_earth ring_of_fire ring_of_magic ring_of_wind \
    scroll_of_archangel serpent_sword siege_potion solei_scepter sword_of_assassin sylphid_ray_helm \
    symbol_of_kundun tomahawk xin_hua";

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

fn upgraded(key: &str, level: u8) -> ItemInstance {
    ItemInstance {
        definition: ItemKey(key.to_owned()),
        level,
        durability: 0,
        options: Default::default(),
    }
}

#[test]
fn a_dropped_fruit_can_come_upgraded_up_to_five() {
    let generation = with_catalog(EXTRACTED);

    for level in [1, 5] {
        assert!(generation.items().validate_instance(&upgraded("fruit", level)).is_ok());
    }
    assert!(generation.items().validate_instance(&upgraded("fruit", 6)).is_err());
}

#[test]
fn the_server_wear_table_sets_the_level_of_the_extracted_rings() {
    let generation = with_catalog(EXTRACTED);

    for (key, level) in [
        ("ring_of_fire", 94),
        ("ring_of_earth", 102),
        ("ring_of_wind", 108),
        ("ring_of_magic", 111),
    ] {
        let ring = generation.items().get(key).expect("ring");
        assert_eq!((ring.requirements.level, ring.classes.len()), (level, 5), "{key}");
    }
}

#[test]
fn every_catalog_has_bolts_and_the_weapon_skill_of_the_archangel_blades() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        assert!(generation.items().get("bolt").is_some(), "{catalog}");
        for key in ["knight_blade", "divine_sword_of_archangel"] {
            let blade = generation.items().get(key).expect("blade");
            assert!(blade.options.contains(&OptionKind::Skill), "{catalog} {key}");
        }
    }
}

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn highest_upgrade(generation: &Generation, key: &str) -> u8 {
    generation.items().get(key).expect("item").max_level
}

#[test]
fn the_extracted_weapons_stop_at_the_last_upgrade_that_fits() {
    let generation = with_catalog(EXTRACTED);

    for (key, highest) in [("explosion_blade", 7), ("grand_viper_staff", 11)] {
        assert_eq!(highest_upgrade(&generation, key), highest, "{key}");
        let above = generation.items().validate_instance(&upgraded(key, highest + 1));
        assert!(above.is_err(), "{key}");
    }
}

#[test]
fn the_wizard_ring_has_no_upgrades() {
    for catalog in [VM, EXTRACTED] {
        assert_eq!(highest_upgrade(&with_catalog(catalog), "wizard_ring"), 0, "{catalog}");
    }
}

#[test]
fn the_companions_have_no_upgrades() {
    let generation = with_catalog(EXTRACTED);

    for key in ["guardian_angel", "imp", "horn_of_uniria", "dark_horse", "dark_raven"] {
        assert_eq!(highest_upgrade(&generation, key), 0, "{key}");
    }
}

#[test]
fn an_upgraded_server_ring_asks_more_levels() {
    let generation = with_catalog(EXTRACTED);
    let ring = generation.items().get("ring_of_fire").expect("ring");

    for (level, required) in [(0, 94), (1, 98), (5, 114)] {
        let found = ring.requirements(&upgraded("ring_of_fire", level)).expect("ring");
        assert_eq!(found.level, required, "+{level}");
    }
}

#[test]
fn a_dropped_feather_is_never_upgraded() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);

        assert!(
            generation
                .items()
                .validate_instance(&upgraded("blue_feather", 0))
                .is_ok()
        );
        assert!(
            generation
                .items()
                .validate_instance(&upgraded("blue_feather", 1))
                .is_err()
        );
    }
}

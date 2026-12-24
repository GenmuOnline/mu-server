//! The two item packages of season 1, loaded the way a generation that selects them would.

#[path = "support/season_copy.rs"]
mod season_copy;
mod support;

use std::path::Path;

use content::{Generation, load_for_world};
use game::inventory::equipment::{EquipmentError, EquipmentItem, Wearer, validate_equipment};
use game::items::{EquipKind, ItemCatalog, ItemDefinition, ItemInstance, ItemKey, OptionKind, Requirements};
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
fn every_catalog_has_the_bolts_its_crossbows_shoot() {
    for catalog in [VM, EXTRACTED] {
        assert!(with_catalog(catalog).items().get("bolt").is_some(), "{catalog}");
    }
}

#[test]
fn every_catalog_gives_the_archangel_blades_their_weapon_skill() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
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
        let last = generation.items().validate_instance(&upgraded(key, highest));
        assert!(last.is_ok(), "{key}: {last:?}");
        let above = generation.items().validate_instance(&upgraded(key, highest + 1));
        assert!(above.is_err(), "{key}");
    }
}

// Group 13 number 20 tells three rings apart by level, so none of them can be upgraded into another.
#[test]
fn the_wizard_ring_has_no_upgrades() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        let mut variants: Vec<_> = generation
            .items()
            .definitions()
            .filter(|item| (item.client.group, item.client.number) == (13, 20))
            .map(|item| (item.client.level, item.key.0.as_str()))
            .collect();
        variants.sort_unstable();
        let expected = [
            (Some(0), "wizard_ring"),
            (Some(1), "ring_of_warrior_40"),
            (Some(2), "ring_of_warrior_80"),
        ];
        assert_eq!(variants, expected, "{catalog}");
        assert_eq!(highest_upgrade(&generation, "wizard_ring"), 0, "{catalog}");
        let upgraded = generation.items().validate_instance(&upgraded("wizard_ring", 1));
        assert!(upgraded.is_err(), "{catalog}");
    }
}

#[test]
fn the_companions_have_no_upgrades() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for key in ["guardian_angel", "imp", "horn_of_uniria", "dark_horse", "dark_raven"] {
            assert_eq!(highest_upgrade(&generation, key), 0, "{catalog} {key}");
            let above = generation.items().validate_instance(&upgraded(key, 1));
            assert!(above.is_err(), "{catalog} {key}");
        }
    }
}

#[test]
fn an_upgraded_server_ring_asks_more_levels() {
    let generation = with_catalog(EXTRACTED);

    for (key, plain, fifth) in [
        ("ring_of_fire", 94, 114),
        ("ring_of_earth", 102, 122),
        ("ring_of_wind", 108, 128),
        ("ring_of_magic", 111, 131),
    ] {
        let ring = generation.items().get(key).expect("ring");
        for (level, required) in [(0, plain), (1, plain + 4), (5, fifth)] {
            let found = ring.requirements(&upgraded(key, level)).expect("ring");
            assert_eq!(found.level, required, "{key} +{level}");
        }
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

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn slots_that_accept(item: &ItemDefinition) -> Vec<usize> {
    let class = &item.classes.first().expect("class").key;
    let wearer = Wearer {
        class,
        promoted: true,
        stats: Requirements {
            level: u16::MAX,
            strength: u16::MAX,
            agility: u16::MAX,
            vitality: u16::MAX,
            energy: u16::MAX,
            command: u16::MAX,
        },
    };
    let instance = upgraded(&item.key.0, 0);
    (0..12)
        .filter(|&slot| {
            let mut equipment = [None; 12];
            equipment[slot] = Some(EquipmentItem {
                definition: item,
                instance: &instance,
            });
            !matches!(
                validate_equipment(&equipment, &wearer),
                Err(EquipmentError::WrongSlot(_))
            )
        })
        .collect()
}

// Their equipment rules are not built yet, so they can be listed and never worn.
#[test]
fn pieces_without_an_equipment_type_carry_no_options_and_cannot_be_worn() {
    for catalog in [VM, EXTRACTED] {
        let generation = with_catalog(catalog);
        for key in [
            "legendary_armor",
            "great_sword",
            "crossbow",
            "skull_staff",
            "pendant_of_fire",
            "imp",
        ] {
            let item = generation.items().get(key).expect(key);
            assert_eq!(item.equip, None, "{catalog} {key}");
        }
        let unbuilt = generation
            .items()
            .definitions()
            .filter(|item| item.equip.is_none() && !item.classes.is_empty());
        for item in unbuilt {
            assert!(item.options.is_empty(), "{catalog} {}", item.key.0);
            assert!(slots_that_accept(item).is_empty(), "{catalog} {}", item.key.0);
        }
    }
}

// The drop mark records the source column; the server's own lists and filters are not built yet.
#[test]
fn the_drop_mark_follows_the_column_and_not_what_would_really_drop() {
    let generation = with_catalog(VM);
    for key in ["horn_of_uniria", "town_portal_scroll"] {
        assert!(!generation.items().get(key).expect(key).drops, "{key}");
    }
    let ring = generation.items().get("transformation_ring").expect("ring");
    assert_eq!((ring.drops, ring.base_level), (true, 0));
}

const CONSUMABLE_DIFFERENCES: &str = "apple base_level: published 5, source 1
healing_potion base_level: published 20, source 25
large_healing_potion base_level: published 30, source 40
mana_potion base_level: published 20, source 25
large_mana_potion base_level: published 30, source 40
";

const EXTRACTED_EQUIPMENT_DIFFERENCES: &str = "kris requirements.strength: published 39, source 40
kris requirements.agility: published 39, source 40
wings_of_dragon durability: published 210, source 200
wings_of_dragon defense: published 30, source 45
box_of_luck base_level: published 0, source 80
dark_raven base_level: published 50, source 0
small_axe requirements.strength: published 33, source 50
short_bow requirements.strength: published 17, source 20
short_bow requirements.agility: published 67, source 80
short_sword requirements.strength: published 56, source 60
small_shield requirements.strength: published 67, source 70
wizard_ring base_level: published 0, source 50
wizard_ring durability: published 30, source 50
";

// Written by the importer next to each package: what the source says where we keep the published number.
#[test]
fn each_package_lists_the_numbers_it_did_not_take_from_its_source() {
    let vm = include_str!("../../../generations/season-1/content/catalogs/repack-vm/differences.txt");
    let extracted = include_str!("../../../generations/season-1/content/catalogs/repack-extracted/differences.txt");

    assert_eq!(vm, CONSUMABLE_DIFFERENCES);
    assert_eq!(
        extracted,
        format!("{EXTRACTED_EQUIPMENT_DIFFERENCES}{CONSUMABLE_DIFFERENCES}")
    );
}

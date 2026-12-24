use super::{
    Generation, LootAccess, OptionKind, Scratch, example_config, generation_copy, item, periods, policy, with_settings,
};

#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn season_items_file() -> std::path::PathBuf {
    let season = example_config().load_generation().expect("season 1");
    season.items_file().to_owned()
}

// The catalog a season selects decides the order, so each edit names its item.
#[allow(
    clippy::expect_used,
    reason = "clippy.toml allows `expect` in #[test] functions, not in their helpers"
)]
fn edit_item(items: &str, key: &str, from: &str, to: &str) -> String {
    let start = items.find(&format!("key = \"{key}\"")).expect("item in the catalog");
    let (before, item) = items.split_at(start);
    let (record, after) = item.split_at(item.find("[[item]]").unwrap_or(item.len()));
    assert!(record.contains(from), "{key} has no {from}");
    format!("{before}{}{after}", record.replacen(from, to, 1))
}

#[test]
fn reload_enabling_excellent_applies_the_excellent_lifetime() {
    let scratch = Scratch::new("excellent-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 0",
    );
    generation.reload_items(&season_items_file()).expect("allow Excellent");
    generation
        .items()
        .validate_instance(&item("kris", true))
        .expect("reloaded catalog admits Excellent Kris");
    generation
        .items()
        .validate_instance(&item("small_axe", true))
        .expect("second Excellent weapon");
    assert_eq!(periods(&generation, "kris", true), policy(LootAccess::Group, 0, 120));
}

#[test]
fn invalid_excellent_periods_leave_the_previous_catalog_in_place() {
    let scratch = Scratch::new("invalid-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 60",
    );
    let next = std::fs::read_to_string(season_items_file()).expect("catalog");
    scratch.write(
        "next.toml",
        &edit_item(&next, "small_axe", "durability = 18", "durability = 19"),
    );
    let result = generation.reload_items(&scratch.0.join("next.toml"));
    let error = result.expect_err("Excellent priority exceeds lifetime").to_string();
    for detail in [
        "world-settings.toml",
        "loot.items.kris.priority_seconds (60) exceeds",
        "loot.excellent.lifetime_seconds (30)",
    ] {
        assert!(error.contains(detail), "{error}");
    }
    let knight = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_knight")
        .expect("knight");
    assert_eq!(knight.starter_items[&0].durability, 18);
    assert_eq!(generation.items().get("small_axe").expect("axe").durability, 18);
    let kris = generation.items().get("kris").expect("original Kris");
    assert!(!kris.options.contains(&OptionKind::Excellent));
    assert_eq!(periods(&generation, "kris", false), policy(LootAccess::Group, 60, 60));
}

fn ordinary_weapons(scratch: &Scratch, settings: &str) -> Generation {
    let world = generation_copy(scratch);
    let file = "content/items.toml";
    let items = std::fs::read_to_string(scratch.0.join(file)).expect("season items");
    let items = edit_item(&items, "kris", ", \"excellent\"", "");
    scratch.write(file, &edit_item(&items, "small_axe", ", \"excellent\"", ""));
    let generation = with_settings(world, scratch, settings)
        .load_generation()
        .expect("ordinary Kris");
    assert!(
        !generation
            .items()
            .get("kris")
            .expect("Kris")
            .options
            .contains(&OptionKind::Excellent)
    );
    generation
}

#[test]
fn rejected_reload_preserves_earlier_item_periods() {
    let scratch = Scratch::new("atomic-periods");
    let generation = rejected_axe_reload(&scratch);
    assert_eq!(periods(&generation, "kris", false), policy(LootAccess::Group, 0, 60));
    assert_eq!(
        periods(&generation, "small_axe", false),
        policy(LootAccess::Group, 60, 60)
    );
}

fn rejected_axe_reload(scratch: &Scratch) -> Generation {
    let mut generation = ordinary_weapons(
        scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 0\n[loot.items.small_axe]\npriority_seconds = 60",
    );
    let error = generation
        .reload_items(&season_items_file())
        .expect_err("incompatible axe periods");
    assert!(
        error.to_string().contains("loot.items.small_axe.priority_seconds"),
        "{error}"
    );
    generation
}

#[test]
fn rejecting_the_axe_does_not_publish_the_unavailable_kris_variant() {
    let scratch = Scratch::new("unavailable-variant");
    let generation = rejected_axe_reload(&scratch);
    let unavailable = item("kris", true);
    assert!(generation.items().validate_instance(&unavailable).is_err());
    // Only this unavailable variant exposes a partial update of the first rule.
    let retained = generation.game_rules().loot.for_item(&unavailable);
    assert_eq!(
        (retained.access(), retained.priority(), retained.lifetime()),
        policy(LootAccess::Group, 0, 60)
    );
}

#[test]
fn a_compatible_reload_after_the_first_rule_fails_enables_the_second_weapon() {
    let scratch = Scratch::new("first-rule-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 60\n[loot.items.small_axe]\npriority_seconds = 10",
    );
    let full = season_items_file();
    let error = generation.reload_items(&full).expect_err("incompatible Kris periods");
    assert!(
        error.to_string().contains("loot.items.kris.priority_seconds"),
        "{error}"
    );
    let compatible = std::fs::read_to_string(full).expect("catalog");
    let compatible = edit_item(&compatible, "kris", ", \"excellent\"", "");
    scratch.write("compatible.toml", &compatible);
    generation
        .reload_items(&scratch.0.join("compatible.toml"))
        .expect("enable only Excellent axe");
    assert!(
        !generation
            .items()
            .get("kris")
            .expect("Kris")
            .options
            .contains(&OptionKind::Excellent)
    );
    assert_eq!(periods(&generation, "kris", false), policy(LootAccess::Group, 60, 60));
    assert_eq!(
        periods(&generation, "small_axe", true),
        policy(LootAccess::Group, 10, 30)
    );
}

#[test]
fn a_compatible_reload_after_rejection_uses_the_original_policy() {
    let scratch = Scratch::new("second-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 0\n[loot.items.small_axe]\npriority_seconds = 60",
    );
    let full = season_items_file();
    generation
        .reload_items(&full)
        .expect_err("Excellent axe would expire during priority");
    enable_only_excellent_kris(&mut generation, &scratch);
    generation
        .items()
        .validate_instance(&item("kris", true))
        .expect("Excellent Kris");
    assert_eq!(periods(&generation, "kris", true), policy(LootAccess::Group, 0, 30));
    let axe = generation.items().get("small_axe").expect("ordinary axe");
    assert!(!axe.options.contains(&OptionKind::Excellent));
    assert_eq!(
        periods(&generation, "small_axe", false),
        policy(LootAccess::Group, 60, 60)
    );
}

fn enable_only_excellent_kris(generation: &mut Generation, scratch: &Scratch) {
    let original = std::fs::read_to_string(scratch.0.join("content/items.toml")).expect("ordinary catalog");
    let compatible = edit_item(&original, "kris", "\"additional\"]", "\"additional\", \"excellent\"]");
    scratch.write("compatible.toml", &compatible);
    generation
        .reload_items(&scratch.0.join("compatible.toml"))
        .expect("enable only Excellent Kris");
}

#[test]
fn two_successful_reloads_enable_excellent_weapons_in_turn() {
    let scratch = Scratch::new("successive-catalogs");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 0\n[loot.items.small_axe]\npriority_seconds = 10",
    );
    enable_only_excellent_kris(&mut generation, &scratch);
    assert_eq!(periods(&generation, "kris", true), policy(LootAccess::Group, 0, 120));
    let axe = generation.items().get("small_axe").expect("ordinary axe");
    assert!(!axe.options.contains(&OptionKind::Excellent));
    assert_eq!(
        periods(&generation, "small_axe", false),
        policy(LootAccess::Group, 10, 60)
    );

    generation
        .reload_items(&season_items_file())
        .expect("enable both Excellent weapons");
    assert_eq!(periods(&generation, "kris", true), policy(LootAccess::Group, 0, 120));
    assert_eq!(
        periods(&generation, "small_axe", true),
        policy(LootAccess::Group, 10, 120)
    );
}

#[test]
#[should_panic(expected = "kris has no durability = 18")]
fn an_edit_never_reaches_into_the_next_item() {
    let items = "[[item]]\nkey = \"kris\"\n\n[[item]]\nkey = \"small_axe\"\ndurability = 18\n";

    edit_item(items, "kris", "durability = 18", "durability = 19");
}

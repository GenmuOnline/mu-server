use super::{
    Generation, LootAccess, OptionKind, Scratch, example_config, generation_copy, item, periods, with_settings,
};

#[test]
fn reload_enabling_excellent_applies_the_excellent_lifetime() {
    let scratch = Scratch::new("excellent-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 0",
    );
    generation
        .reload_items(&example_config().world.generation.join("content/items.toml"))
        .expect("allow Excellent");
    generation
        .items()
        .validate_instance(&item("kris", true))
        .expect("reloaded catalog admits Excellent Kris");
    assert_eq!(periods(&generation, "kris", true), (LootAccess::Group, 0, 120));
}

#[test]
fn invalid_excellent_periods_leave_the_previous_catalog_in_place() {
    let scratch = Scratch::new("invalid-reload");
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 60",
    );
    let next = std::fs::read_to_string(example_config().world.generation.join("content/items.toml")).expect("catalog");
    scratch.write("next.toml", &next.replacen("durability = 18", "durability = 19", 1));
    let result = generation.reload_items(&scratch.0.join("next.toml"));
    let error = result.expect_err("Excellent priority exceeds lifetime").to_string();
    for detail in [
        "world-settings.toml",
        "loot.items.kris.priority_seconds",
        "loot.excellent.lifetime_seconds",
        "exceeds",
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
    assert_eq!(periods(&generation, "kris", false), (LootAccess::Group, 60, 60));
}

fn ordinary_weapons(scratch: &Scratch, settings: &str) -> Generation {
    let world = generation_copy(scratch);
    let file = "content/items.toml";
    let items = std::fs::read_to_string(scratch.0.join(file)).expect("season items");
    scratch.write(file, &items.replacen(", \"excellent\"", "", 2));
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
    let mut generation = ordinary_weapons(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 0\n[loot.items.small_axe]\npriority_seconds = 60",
    );
    let error = generation
        .reload_items(&example_config().world.generation.join("content/items.toml"))
        .expect_err("incompatible axe periods");
    assert!(
        error.to_string().contains("loot.items.small_axe.priority_seconds"),
        "{error}"
    );
    assert_eq!(periods(&generation, "kris", true), (LootAccess::Group, 0, 60));
}

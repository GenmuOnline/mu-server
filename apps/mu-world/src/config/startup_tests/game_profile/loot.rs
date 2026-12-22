use super::{LootAccess, PROFILE, Scratch, example_config, generation_copy, loot, refuses, with_settings};

#[test]
fn profile_lifetime_overrides_the_generation() {
    let scratch = Scratch::new("general-lifetimes");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 90");
    assert_eq!(loot(&world, "kris", false), (LootAccess::Group, 30, 90));
}

#[test]
fn world_lifetime_overrides_the_profile() {
    let scratch = Scratch::new("world-lifetime");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 90");
    let world = with_settings(world, &scratch, "[loot]\nlifetime_seconds = 120");
    assert_eq!(loot(&world, "kris", false), (LootAccess::Group, 30, 120));
}

#[test]
fn item_lifetime_inherits_excellent_priority() {
    let scratch = Scratch::new("excellent-priority");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.excellent]\npriority_seconds = 0\n[loot.items.kris]\nlifetime_seconds = 120",
    );
    assert_eq!(loot(&world, "kris", true), (LootAccess::Group, 0, 120));
}

#[test]
fn rejects_misspelled_loot_access() {
    let scratch = Scratch::new("unknown-loot");
    let world = with_settings(example_config(), &scratch, "[loot]\nacces = 'public'");
    refuses(&world, &["world-settings.toml:2", "unknown field `acces`"]);
}

#[test]
fn rejects_access_inside_excellent_periods() {
    let scratch = Scratch::new("excellent-access");
    let world = with_settings(example_config(), &scratch, "[loot.excellent]\naccess = 'public'");
    refuses(&world, &["world-settings.toml:2", "unknown field `access`"]);
}

#[test]
fn rejects_misspelled_item_priority() {
    let scratch = Scratch::new("unknown-period");
    let world = with_settings(example_config(), &scratch, "[loot.items.kris]\npriority_second = 60");
    refuses(&world, &["world-settings.toml:2", "unknown field `priority_second`"]);
}

#[test]
fn item_periods_inherit_individual_access() {
    let scratch = Scratch::new("individual-item");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'individual'\n[loot.items.kris]\nlifetime_seconds = 90",
    );
    for excellent in [false, true] {
        assert_eq!(loot(&world, "kris", excellent), (LootAccess::Individual, 30, 90));
    }
}

#[test]
fn public_loot_rejects_positive_excellent_priority() {
    let scratch = Scratch::new("public-excellent");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'public'\npriority_seconds = 0\n[loot.excellent]\npriority_seconds = 30",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.access",
            "public",
            "loot.excellent.priority_seconds",
        ],
    );
}

#[test]
fn zero_profile_lifetime_cannot_be_masked_by_the_world() {
    let scratch = Scratch::new("profile-zero-life");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 0");
    let world = with_settings(world, &scratch, "[loot]\nlifetime_seconds = 120");
    refuses(&world, &[PROFILE, "loot.lifetime_seconds", "positive"]);
}

#[test]
fn zero_generation_lifetime_cannot_be_masked_by_the_profile() {
    let scratch = Scratch::new("generation-zero-life");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        "name = 'season-1'\nprotocol = 'custom-1.02.09'\n[loot]\nlifetime_seconds = 0",
    );
    refuses(&world, &["generation.toml", "loot.lifetime_seconds", "positive"]);
}

#[test]
fn individual_priority_can_last_until_expiration() {
    let scratch = Scratch::new("individual-expiration");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'individual'\npriority_seconds = 60",
    );
    assert_eq!(loot(&world, "kris", false), (LootAccess::Individual, 60, 60));
}

#[test]
fn item_priority_must_fit_the_ordinary_lifetime_too() {
    let scratch = Scratch::new("ordinary-shorter");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\nlifetime_seconds = 30\n[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 60",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.items.kris.priority_seconds",
            "exceeds",
            "loot.lifetime_seconds",
        ],
    );
}

#[test]
fn validates_catalog_keys_after_the_first_item() {
    let scratch = Scratch::new("second-key");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.items.kris]\npriority_seconds = 0\n[loot.items.unknown_sword]\npriority_seconds = 30",
    );
    refuses(&world, &["world-settings.toml", "loot.items.unknown_sword", "catalog"]);
}

#[test]
fn loot_sections_reject_positional_lists() {
    let scratch = Scratch::new("loot-lists");
    for (field, list) in [
        ("loot.excellent", "[0, 120, 0]"),
        ("loot.items.kris", "[0, 120]"),
        ("loot", "['group', 0, 60, {}, {}]"),
    ] {
        let world = with_settings(example_config(), &scratch, &format!("{field} = {list}"));
        refuses(&world, &["world-settings.toml:1", field, "table"]);
    }
}

#[test]
fn loot_access_requires_a_string() {
    let scratch = Scratch::new("loot-access-type");
    let world = with_settings(example_config(), &scratch, "loot.access = { group = {} }");
    refuses(&world, &["world-settings.toml:1", "loot.access", "string"]);
}

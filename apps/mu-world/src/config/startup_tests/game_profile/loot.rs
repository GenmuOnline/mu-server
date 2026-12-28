use std::time::Duration;

use super::super::{ENGAGEMENT, PROGRESSION};
use super::{
    Config, LootAccess, MANIFEST, PROFILE, RATES, Scratch, append, example_config, generation_copy, loot, missing_rule,
    policy, refuses, with_settings, zen,
};

const TOO_LONG: &str = "exceeds the clock's supported duration, got 9223372036854775807";

fn rejects_unreachable_period(world: &Config, file: &std::path::Path, line: usize, field: &str) {
    let error = world
        .load_generation()
        .expect_err("unreachable loot period")
        .to_string();
    let path = content::diagnostic_path(file);
    assert_eq!(error, format!("{path}:{line}: {field} {TOO_LONG}"));
}

#[test]
fn refuses_loot_deadlines_the_clock_cannot_reach() {
    let scratch = Scratch::new("loot-periods");
    for table in ["loot", "loot.excellent", "loot.items.kris", "loot.zen"] {
        for field in ["lifetime_seconds", "priority_seconds"] {
            let settings = format!("[{table}]\n{field} = {}", i64::MAX);
            let world = with_settings(example_config(), &scratch, &settings);
            rejects_unreachable_period(
                &world,
                &scratch.0.join("world-settings.toml"),
                2,
                &format!("{table}.{field}"),
            );
        }
    }
}

#[test]
fn a_profile_cannot_hide_an_unreachable_generation_priority() {
    let scratch = Scratch::new("generation-priority");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        &format!("{MANIFEST}[loot]\npriority_seconds = {}", i64::MAX),
    );
    rejects_unreachable_period(&world, &scratch.0.join("generation.toml"), 5, "loot.priority_seconds");
}

#[test]
fn world_settings_cannot_hide_an_unreachable_profile_lifetime() {
    let scratch = Scratch::new("profile-lifetime-limit");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, &format!("[loot.excellent]\nlifetime_seconds = {}", i64::MAX));
    let world = with_settings(world, &scratch, "[loot.excellent]\nlifetime_seconds = 90");
    rejects_unreachable_period(&world, &scratch.0.join(PROFILE), 2, "loot.excellent.lifetime_seconds");
}

#[test]
fn profile_lifetime_overrides_the_generation() {
    let scratch = Scratch::new("general-lifetimes");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 90");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 30, 90));
}

#[test]
fn world_lifetime_overrides_the_profile() {
    let scratch = Scratch::new("world-lifetime");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 90");
    let world = with_settings(world, &scratch, "[loot]\nlifetime_seconds = 120");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 30, 120));
}

#[test]
fn item_lifetime_inherits_excellent_priority() {
    let scratch = Scratch::new("excellent-priority");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.excellent]\npriority_seconds = 0\n[loot.items.kris]\nlifetime_seconds = 120",
    );
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 0, 120));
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
        assert_eq!(loot(&world, "kris", excellent), policy(LootAccess::Individual, 30, 90));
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
            "loot.excellent.priority_seconds is 30",
        ],
    );
}

#[test]
fn a_world_lifetime_makes_room_for_a_longer_profile_priority() {
    let scratch = Scratch::new("profile-group-priority");
    let world = generation_copy(&scratch);
    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).expect("read the copied profile");
    let periods = "priority_seconds = 30\nlifetime_seconds = 60";
    assert!(profile.contains(periods), "the profile is written another way");
    let shortened = "priority_seconds = 30\nlifetime_seconds = 20";
    scratch.write(PROFILE, &profile.replacen(periods, shortened, 1));
    refuses(
        &world,
        &[
            PROFILE,
            "loot.priority_seconds (30) exceeds",
            "loot.lifetime_seconds (20)",
        ],
    );
    let world = with_settings(world, &scratch, "[loot]\nlifetime_seconds = 60");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 30, 60));
}

#[test]
fn zero_profile_lifetime_cannot_be_masked_by_the_world() {
    let scratch = Scratch::new("profile-zero-life");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\nlifetime_seconds = 0");
    let world = with_settings(world, &scratch, "[loot]\nlifetime_seconds = 120");
    refuses(&world, &[PROFILE, "loot.lifetime_seconds", "positive, got 0"]);
}

#[test]
fn zero_generation_lifetime_cannot_be_masked_by_the_profile() {
    let scratch = Scratch::new("generation-zero-life");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        "name = 'season-1'\nprotocol = 'custom-1.02.09'\n[loot]\nlifetime_seconds = 0",
    );
    refuses(&world, &["generation.toml", "loot.lifetime_seconds", "positive, got 0"]);
}

#[test]
fn individual_priority_can_last_until_expiration() {
    let scratch = Scratch::new("individual-expiration");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'individual'\npriority_seconds = 60",
    );
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Individual, 60, 60));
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
            "loot.items.kris.priority_seconds (60) exceeds",
            "loot.lifetime_seconds (30)",
        ],
    );
}

#[test]
fn validates_catalog_keys_after_two_valid_items() {
    let scratch = Scratch::new("second-key");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.items.kris]\npriority_seconds = 0\n[loot.items.small_axe]\npriority_seconds = 10\n[loot.items.unknown_sword]\npriority_seconds = 30",
    );
    refuses(&world, &["world-settings.toml", "loot.items.unknown_sword", "catalog"]);
}

pub(super) const LISTS: [(&str, &str); 4] = [
    ("loot.zen", "[0, 30]"),
    ("loot.excellent", "[0, 120, 0]"),
    ("loot.items.kris", "[0, 120]"),
    ("loot", "['group', 0, 60, {}, {}]"),
];

#[test]
fn loot_sections_reject_positional_lists() {
    let scratch = Scratch::new("loot-lists");
    for (field, list) in LISTS {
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

#[test]
fn profile_priority_overrides_the_generation() {
    let scratch = Scratch::new("profile-priority");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\npriority_seconds = 10");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 10, 60));
}

#[test]
fn generation_excellent_priority_survives_later_lifetime_changes() {
    let scratch = Scratch::new("base-excellent-priority");
    let world = generation_copy(&scratch);
    append(&scratch, "generation.toml", "\n[loot.excellent]\npriority_seconds = 13");
    append(&scratch, PROFILE, "\n[loot.excellent]\nlifetime_seconds = 90");
    let world = with_settings(world, &scratch, "loot.items.kris.lifetime_seconds = 100");
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 13, 100));
}

#[test]
fn one_second_of_priority_past_expiration_is_rejected() {
    let scratch = Scratch::new("one-second-over");
    let world = with_settings(example_config(), &scratch, "loot.priority_seconds = 61");
    refuses(
        &world,
        &[
            "world-settings.toml:1",
            "loot.priority_seconds (61) exceeds",
            PROFILE,
            "loot.lifetime_seconds (60)",
        ],
    );
}

#[test]
fn generation_excellent_lifetime_survives_a_general_profile_rule() {
    let scratch = Scratch::new("base-excellent");
    let world = generation_copy(&scratch);
    append(&scratch, "generation.toml", "\n[loot.excellent]\nlifetime_seconds = 90");
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 30, 90));
}

#[test]
fn generation_item_priority_outweighs_later_general_and_excellent_rules() {
    let scratch = Scratch::new("base-item");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        "generation.toml",
        "\n[loot.items.kris]\npriority_seconds = 10",
    );
    append(&scratch, PROFILE, "\n[loot.excellent]\npriority_seconds = 20");
    let world = with_settings(world, &scratch, "[loot]\npriority_seconds = 40");
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 10, 60));
}

#[test]
fn profile_item_periods_outweigh_world_excellent_periods() {
    let scratch = Scratch::new("profile-item-periods");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        PROFILE,
        "\n[loot.items.kris]\npriority_seconds = 10\nlifetime_seconds = 90",
    );
    let world = with_settings(
        world,
        &scratch,
        "[loot.excellent]\npriority_seconds = 20\nlifetime_seconds = 120",
    );
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 10, 90));
}

#[test]
fn excellent_periods_merge_each_field_across_layers() {
    let scratch = Scratch::new("excellent-layers");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        "generation.toml",
        "\n[loot.excellent]\npriority_seconds = 15\nlifetime_seconds = 90",
    );
    append(
        &scratch,
        PROFILE,
        "\n[loot.excellent]\npriority_seconds = 10\nlifetime_seconds = 120",
    );
    let world = with_settings(world, &scratch, "[loot.excellent]\nlifetime_seconds = 150");
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 10, 150));
}

#[test]
fn world_item_priority_keeps_the_profile_item_lifetime() {
    let scratch = Scratch::new("item-layers");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        "generation.toml",
        "\n[loot.items.kris]\npriority_seconds = 20\nlifetime_seconds = 90",
    );
    append(&scratch, PROFILE, "\n[loot.items.kris]\nlifetime_seconds = 120");
    let world = with_settings(world, &scratch, "[loot.items.kris]\npriority_seconds = 10");
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 10, 120));
}

#[test]
fn the_world_can_replace_an_item_lifetime_without_losing_its_priority() {
    let scratch = Scratch::new("item-life-world");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        PROFILE,
        "\n[loot.items.kris]\npriority_seconds = 10\nlifetime_seconds = 90",
    );
    let world = with_settings(world, &scratch, "[loot.items.kris]\nlifetime_seconds = 120");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 10, 120));
}

#[test]
fn a_world_override_cannot_hide_a_zero_item_lifetime() {
    let scratch = Scratch::new("hidden-item-zero");
    let world = generation_copy(&scratch);
    append(&scratch, PROFILE, "\n[loot.items.kris]\nlifetime_seconds = 0");
    let world = with_settings(world, &scratch, "[loot.items.kris]\nlifetime_seconds = 90");
    refuses(
        &world,
        &[PROFILE, "loot.items.kris.lifetime_seconds", "positive, got 0"],
    );
}

#[test]
fn item_periods_inherit_public_access() {
    let scratch = Scratch::new("public-specific");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'public'\npriority_seconds = 0\n[loot.items.kris]\nlifetime_seconds = 90",
    );
    for excellent in [false, true] {
        assert_eq!(loot(&world, "kris", excellent), policy(LootAccess::Public, 0, 90));
    }
}

#[test]
fn item_rules_reject_access_overrides() {
    let scratch = Scratch::new("item-access");
    let world = with_settings(example_config(), &scratch, "[loot.items.kris]\naccess = 'public'");
    refuses(&world, &["world-settings.toml:2", "unknown field `access`"]);
}

#[test]
fn luck_alone_keeps_the_ordinary_lifetime() {
    let generation = super::content_example();
    let mut kris = super::item("kris", false);
    kris.options.insert(super::OptionKind::Luck, 1);
    generation.items().validate_instance(&kris).expect("lucky Kris");
    assert_eq!(
        generation.game_rules().loot.for_item(&kris).lifetime(),
        super::Duration::from_secs(60)
    );
}

#[test]
fn luck_and_excellent_together_use_the_excellent_lifetime() {
    let generation = super::content_example();
    let mut kris = super::item("kris", true);
    kris.options.insert(super::OptionKind::Luck, 1);
    generation
        .items()
        .validate_instance(&kris)
        .expect("lucky Excellent Kris");
    assert_eq!(
        generation.game_rules().loot.for_item(&kris).lifetime(),
        super::Duration::from_secs(120)
    );
}

#[test]
fn another_excellent_mask_keeps_the_excellent_lifetime() {
    let generation = super::content_example();
    let mut kris = super::item("kris", false);
    kris.options.insert(super::OptionKind::Excellent, 2);
    generation.items().validate_instance(&kris).expect("Excellent Kris");
    assert_eq!(
        generation.game_rules().loot.for_item(&kris).lifetime(),
        super::Duration::from_secs(120)
    );
}

#[test]
fn an_unknown_access_names_the_value_and_the_available_policies() {
    let scratch = Scratch::new("unknown-policy");
    let world = with_settings(example_config(), &scratch, "loot.access = 'nearby'");
    refuses(
        &world,
        &[
            "world-settings.toml:1",
            "loot.access",
            "unknown variant `nearby`",
            "individual",
            "group",
            "public",
        ],
    );
}

#[test]
fn the_repack_gives_zen_shorter_periods_than_equipment() {
    let world = example_config();
    assert_eq!(zen(&world), policy(LootAccess::Group, 0, 30));
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 30, 60));
}

#[test]
fn the_zen_drop_delay_follows_the_selected_profile_and_world_override() {
    let scratch = Scratch::new("zen-delay");
    let mut world = generation_copy(&scratch);
    assert_eq!(zen_drop_delay(&world), Duration::from_millis(800));

    scratch.write("profiles/one-second.toml", "[loot.zen]\ndrop_delay_milliseconds = 1000");
    world.world.game_profile = "one-second".to_owned();
    assert_eq!(zen_drop_delay(&world), Duration::from_secs(1));

    let world = with_settings(world, &scratch, "[loot.zen]\ndrop_delay_milliseconds = 0");
    assert_eq!(zen_drop_delay(&world), Duration::ZERO);
    assert_eq!(zen(&world), policy(LootAccess::Group, 0, 30));
}

#[test]
fn omitting_the_zen_delay_preserves_immediate_drops() {
    let scratch = Scratch::new("zen-delay-default");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot.zen]\nlifetime_seconds = 20");
    assert_eq!(zen_drop_delay(&world), Duration::ZERO);
}

fn zen_drop_delay(config: &Config) -> Duration {
    let generation = config.load_generation().expect("valid loot settings");
    generation.game_rules().loot.for_zen().drop_delay()
}

#[test]
fn a_shorter_zen_lifetime_in_another_world_leaves_equipment_alone() {
    let scratch = Scratch::new("zen-world-lifetime");
    let inherited = example_config();
    let world = with_settings(inherited.clone(), &scratch, "[loot.zen]\nlifetime_seconds = 20");
    assert_eq!(zen(&world), policy(LootAccess::Group, 0, 20));
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 30, 60));
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 30, 60));
    assert_eq!(zen(&inherited), policy(LootAccess::Group, 0, 30));
}

#[test]
fn zen_periods_do_not_follow_the_equipment_rules() {
    let scratch = Scratch::new("zen-apart");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\npriority_seconds = 40\nlifetime_seconds = 90\n[loot.excellent]\nlifetime_seconds = 120",
    );
    assert_eq!(zen(&world), policy(LootAccess::Group, 0, 30));
}

#[test]
fn each_later_layer_replaces_only_the_zen_period_it_declares() {
    let scratch = Scratch::new("zen-layers");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        &format!("{MANIFEST}{ENGAGEMENT}{PROGRESSION}[loot.zen]\npriority_seconds = 5\nlifetime_seconds = 40"),
    );
    let profile = example_config().world.generation.join(PROFILE);
    let profile = std::fs::read_to_string(profile).expect("repack profile");
    let (before, zen_section) = profile
        .split_once("\n[loot.zen]\n")
        .expect("the repack defines Zen periods");
    let (_, after) = zen_section.split_once("\n[").expect("a section after Zen");
    let inheriting = format!("{before}\n[{after}");
    scratch.write(PROFILE, &inheriting);
    append(&scratch, PROFILE, "\n[loot.zen]\nlifetime_seconds = 45");
    assert_eq!(zen(&world), policy(LootAccess::Group, 5, 45));
    let world = with_settings(world, &scratch, "[loot.zen]\npriority_seconds = 10");
    assert_eq!(zen(&world), policy(LootAccess::Group, 10, 45));
}

#[test]
fn zen_does_not_inherit_the_equipment_priority_when_no_layer_declares_one() {
    missing_rule(
        "missing-zen-priority",
        &format!("{RATES}[loot]\naccess = 'group'\npriority_seconds = 30\nlifetime_seconds = 60"),
        "loot.zen.priority_seconds",
    );
}

#[test]
fn zen_does_not_inherit_the_equipment_lifetime_when_no_layer_declares_one() {
    missing_rule(
        "missing-zen-lifetime",
        &format!(
            "{RATES}[loot]\naccess = 'group'\npriority_seconds = 30\nlifetime_seconds = 60\n\
             [loot.zen]\npriority_seconds = 0"
        ),
        "loot.zen.lifetime_seconds",
    );
}

#[test]
fn rejects_a_zero_zen_lifetime() {
    let scratch = Scratch::new("zen-zero-life");
    let world = with_settings(example_config(), &scratch, "[loot.zen]\nlifetime_seconds = 0");
    refuses(
        &world,
        &["world-settings.toml:2: loot.zen.lifetime_seconds must be positive, got 0"],
    );
}

#[test]
fn rejects_a_zen_priority_that_outlasts_the_pile() {
    let scratch = Scratch::new("zen-long-priority");
    let world = with_settings(example_config(), &scratch, "[loot.zen]\npriority_seconds = 31");
    refuses(
        &world,
        &[
            "world-settings.toml:2: loot.zen.priority_seconds (31) exceeds",
            PROFILE,
            "loot.zen.lifetime_seconds (30)",
        ],
    );
}

#[test]
fn public_loot_rejects_a_positive_zen_priority() {
    let scratch = Scratch::new("zen-public");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'public'\npriority_seconds = 0\n[loot.zen]\npriority_seconds = 10",
    );
    refuses(
        &world,
        &[
            "world-settings.toml:2: loot.access is public and requires zero priority",
            "world-settings.toml:5 loot.zen.priority_seconds is 10",
        ],
    );
}

#[test]
fn zen_periods_reject_access_overrides() {
    let scratch = Scratch::new("zen-access");
    let world = with_settings(example_config(), &scratch, "[loot.zen]\naccess = 'public'");
    refuses(&world, &["world-settings.toml:2", "unknown field `access`"]);
}

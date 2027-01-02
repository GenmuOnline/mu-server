mod death;
mod loot;
mod rates;
mod reload;
mod selection;

use std::time::Duration;

use content::{Generation, LootAccess};
use game::items::{ItemInstance, ItemKey, OptionKind};

use super::{Config, Scratch, example_config, load, without_obfuscation};

const WINDOW: &str = r#"
[[rewards.events]]
key = "xp_doble"
starts_at = 2026-12-26T00:00:00-03:00
ends_at = 2026-12-28T00:00:00-03:00
experience.monster_multiplier = 2.0
"#;
const REPACK_CHANCE: f64 = 30.0 / 70.0;
const PROFILE: &str = "profiles/repack-1.02i.toml";
const MANIFEST: &str = "name = 'season-1'\nprotocol = 'custom-1.02.09'\ncombat = { lucky_hit_percent = 3, lucky_damage_percent = 20, excellent_extra_percent = 20 }\n";
const EXPERIENCE: &str = "[rewards.experience]\nmonster_multiplier = 5.0\n";
const CHANCE: &str = "[rewards.loot.monsters]\ncommon_chance_multiplier = 1.5\n";
const MONSTERS: &str = "monsters = { hunt_game_masters = false, birth_attempts = 100, pending_messages = 10, decision_milliseconds = 500, path_step_milliseconds = 300, path_nodes = 14, path_retreats = 9, rest_milliseconds = 500, stuck_milliseconds = 1000, destination_attempts = 10, diagonal_percent = 130, state_pulse_milliseconds = 1000, respawn_grace_milliseconds = 1000, contribution_lapse_milliseconds = 20000, contribution_slots = 40, contribution_reach_cells = 20, chase_milliseconds = 400, blocked_milliseconds = 400, flee_milliseconds = 800, reaction_milliseconds = 100, reflect_delay_milliseconds = 10, summon_leash_cells = 14, summon_roam_cells = 15, summon_step_milliseconds = 200, summon_follow_milliseconds = 1000, engagement = { noticed_turns = 30, hit_turns = 10, blocked_turns = 10, flee_turns = 2, interrupted_turns = 1, rest_one_in = 2, summon_neighbor_one_in = 3, interrupt_min_damage = 5, interrupt_one_in = 26 } }\n";
const RATES: &str = "
[rewards.experience]
monster_multiplier = 5.0
[rewards.loot.monsters]
common_chance_multiplier = 1.5
zen_amount_multiplier = 1.0
";

#[test]
fn partial_profile_and_world_keep_unmodified_generation_rates_and_periods() {
    let scratch = Scratch::new("partial-overrides");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        &format!(
            "{MANIFEST}rewards.experience.monster_multiplier = 7.0\n\
             [rewards.loot.monsters]\ncommon_chance_multiplier = 0.25\nzen_amount_multiplier = 3.5\n\
             [loot]\naccess = 'individual'\npriority_seconds = 12\nlifetime_seconds = 80\n\
             [loot.zen]\npriority_seconds = 0\nlifetime_seconds = 30"
        ),
    );
    scratch.write(
        PROFILE,
        &format!(
            "rewards.loot.monsters.common_chance_multiplier = 0.5\nloot.priority_seconds = 17\n{MONSTERS}{}",
            super::ATTACK_TABLES
        ),
    );
    let world = with_settings(
        world,
        &scratch,
        "rewards.experience.monster_multiplier = 9.0\nloot.access = 'group'",
    );
    let generation = world.load_generation().expect("partial overrides");
    assert_rates(&generation, [9.0, 0.5, 3.5]);
    assert_eq!(periods(&generation, "kris", false), policy(LootAccess::Group, 17, 80));
}

#[test]
fn a_world_overrides_rates_per_field_without_changing_another_world() {
    let scratch = Scratch::new("game-rates");
    let inherited = example_config();
    let mut fast = with_settings(inherited.clone(), &scratch, EXPERIENCE);
    fast.world.id = 1;
    fast.world.name = "Fast".to_owned();
    // Changing XP must preserve the chosen drop threshold and the independent Zen rate.
    check_rates(&fast, [5.0, REPACK_CHANCE, 2500.0]);
    check_rates(&inherited, [1000.0, REPACK_CHANCE, 2500.0]);
}

#[test]
fn a_world_can_override_only_the_zen_amount() {
    let scratch = Scratch::new("zen-override");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = 1.5",
    );
    check_rates(&world, [1000.0, REPACK_CHANCE, 1.5]);
}

#[test]
fn a_world_can_select_a_zero_zen_rate() {
    let scratch = Scratch::new("zero-zen");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = 0.0",
    );
    check_rates(&world, [1000.0, REPACK_CHANCE, 0.0]);
}

#[test]
fn the_repack_profile_sets_experience_drop_chance_and_zen_independently() {
    check_rates(&example_config(), [1000.0, REPACK_CHANCE, 2500.0]);
}

#[test]
fn the_repack_reads_distinct_experience_and_zen_rates_from_its_profile() {
    let scratch = Scratch::new("edited-repack");
    let world = generation_copy(&scratch);
    scratch.write(
        PROFILE,
        "[rewards.experience]\nmonster_multiplier = 5.0\n[rewards.loot.monsters]\nzen_amount_multiplier = 1.5",
    );
    check_rates(&world, [5.0, 1.0, 1.5]);
}

#[test]
fn a_world_inherits_zen_declared_only_by_the_generation() {
    let scratch = Scratch::new("generation-rates");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, EXPERIENCE);
    check_rates(&with_settings(world, &scratch, CHANCE), [5.0, 1.5, 1.0]);
}

#[test]
fn missing_monster_experience_names_the_profile_and_field() {
    missing_rule("missing-experience", "", "rewards.experience.monster_multiplier");
}

#[test]
fn missing_common_chance_names_the_profile_and_field() {
    missing_rule(
        "missing-chance",
        EXPERIENCE,
        "rewards.loot.monsters.common_chance_multiplier",
    );
}

#[test]
fn missing_zen_rate_names_the_profile_and_field() {
    missing_rule(
        "missing-zen",
        &format!("{EXPERIENCE}{CHANCE}"),
        "rewards.loot.monsters.zen_amount_multiplier",
    );
}

#[test]
fn missing_access_names_the_profile_and_field() {
    missing_rule("missing-access", RATES, "loot.access");
}

#[test]
fn missing_priority_names_the_profile_and_field() {
    missing_rule(
        "missing-priority",
        &format!("{RATES}[loot]\naccess = 'group'"),
        "loot.priority_seconds",
    );
}

#[test]
fn missing_lifetime_names_the_profile_and_field() {
    missing_rule(
        "missing-lifetime",
        &format!("{RATES}[loot]\naccess = 'group'\npriority_seconds = 30"),
        "loot.lifetime_seconds",
    );
}

fn missing_rule(name: &str, settings: &str, field: &str) {
    let scratch = Scratch::new(name);
    let config = generation_copy(&scratch);
    scratch.write("generation.toml", "name = 'season-1'\nprotocol = 'custom-1.02.09'\n");
    scratch.write(PROFILE, "");
    let world = with_settings(config.clone(), &scratch, settings);
    refuses(&world, &[PROFILE, field, "no value configured"]);
    append(&scratch, "generation.toml", settings);
    refuses(&config, &[PROFILE, field, "no value configured"]);
}

#[test]
fn rejects_a_negative_common_chance() {
    let scratch = Scratch::new("negative-chance");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\ncommon_chance_multiplier = -1.0",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "rewards.loot.monsters.common_chance_multiplier",
            "got -1",
        ],
    );
}

#[test]
fn rejects_negative_generation_experience_even_when_the_profile_replaces_it() {
    let scratch = Scratch::new("negative-base");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        "name = 'season-1'\nprotocol = 'custom-1.02.09'\n[rewards.experience]\nmonster_multiplier = -1.0",
    );
    refuses(
        &world,
        &["generation.toml", "rewards.experience.monster_multiplier", "got -1"],
    );
}

#[test]
fn rejects_negative_profile_experience_even_when_the_world_replaces_it() {
    let scratch = Scratch::new("negative-profile");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.experience]\nmonster_multiplier = -1.0");
    refuses(
        &with_settings(world, &scratch, EXPERIENCE),
        &[PROFILE, "rewards.experience.monster_multiplier", "got -1"],
    );
}

#[test]
fn rejects_nan_in_world_settings() {
    let scratch = Scratch::new("nan-chance");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\ncommon_chance_multiplier = nan",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "rewards.loot.monsters.common_chance_multiplier",
            "got nan",
        ],
    );
}

#[test]
fn rejects_infinite_world_experience() {
    let scratch = Scratch::new("infinite-world");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.experience]\nmonster_multiplier = inf",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "rewards.experience.monster_multiplier",
            "got inf",
        ],
    );
}

#[test]
fn reports_the_full_path_of_a_mistyped_zen_rate() {
    let scratch = Scratch::new("mistyped-zen");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = 'twice'",
    );
    refuses(
        &world,
        &[
            "world-settings.toml:2",
            "rewards.loot.monsters.zen_amount_multiplier",
            "twice",
        ],
    );
}

#[test]
fn reports_the_full_path_of_a_mistyped_item_lifetime() {
    let scratch = Scratch::new("mistyped-item");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.items.kris]\nlifetime_seconds = 'forever'",
    );
    refuses(
        &world,
        &["world-settings.toml:2", "loot.items.kris.lifetime_seconds", "forever"],
    );
}

#[test]
fn rejects_negative_rates_with_their_source() {
    let scratch = Scratch::new("negative-rate");
    let config = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = -1.0\n",
    );
    refuses(
        &config,
        &[
            "world-settings.toml",
            "rewards.loot.monsters.zen_amount_multiplier",
            "got -1",
        ],
    );
}

#[test]
fn rejects_non_finite_rates_even_if_the_world_would_replace_them() {
    let scratch = Scratch::new("non-finite-rate");
    let config = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.experience]\nmonster_multiplier = inf\n");
    let config = with_settings(config, &scratch, RATES);
    refuses(&config, &[PROFILE, "rewards.experience.monster_multiplier", "got inf"]);
}

#[test]
fn rejects_a_mistyped_rate_with_its_full_field() {
    let scratch = Scratch::new("mistyped-rate");
    let config = with_settings(
        example_config(),
        &scratch,
        "[rewards.experience]\nmonster_multiplier = 'twice'\n",
    );
    refuses(
        &config,
        &[
            "world-settings.toml:2",
            "rewards.experience.monster_multiplier",
            "twice",
        ],
    );
}

#[test]
fn ordinary_and_excellent_items_have_30_seconds_of_priority_and_60_of_life() {
    let config = example_config();
    assert_eq!(loot(&config, "kris", false), policy(LootAccess::Group, 30, 60));
    assert_eq!(loot(&config, "kris", true), policy(LootAccess::Group, 30, 60));
}

#[test]
fn worlds_of_the_same_profile_can_choose_different_loot_access() {
    let scratch = Scratch::new("loot-access");
    let group = example_config();
    let mut public = with_settings(
        group.clone(),
        &scratch,
        "[loot]\naccess = 'public'\npriority_seconds = 0\n",
    );
    public.world.id = 1;
    public.world.name = "Public".to_owned();
    assert_eq!(loot(&public, "kris", false), policy(LootAccess::Public, 0, 60));
    assert_eq!(loot(&public, "kris", true), policy(LootAccess::Public, 0, 60));
    assert_eq!(loot(&group, "kris", false), policy(LootAccess::Group, 30, 60));
}

#[test]
fn the_profile_can_change_group_access_to_individual() {
    let scratch = Scratch::new("profile-access");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\naccess = 'individual'");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Individual, 30, 60));
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Individual, 30, 60));
}

#[test]
fn a_world_can_reserve_loot_for_an_individual() {
    let scratch = Scratch::new("individual-access");
    let world = with_settings(example_config(), &scratch, "[loot]\naccess = 'individual'");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Individual, 30, 60));
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Individual, 30, 60));
}

fn overlapping_periods(scratch: &Scratch) -> Config {
    let world = generation_copy(scratch);
    append(scratch, PROFILE, "\n[loot.excellent]\npriority_seconds = 0\n");
    append(
        scratch,
        "generation.toml",
        "\n[loot.items.kris]\npriority_seconds = 30\n",
    );
    with_settings(
        world,
        scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 60",
    )
}

#[test]
fn item_priority_wins_over_excellent_and_inherits_its_lifetime() {
    let scratch = Scratch::new("item-excellent");
    assert_eq!(
        loot(&overlapping_periods(&scratch), "kris", true),
        policy(LootAccess::Group, 60, 120)
    );
}

#[test]
fn item_priority_wins_over_general_priority() {
    let scratch = Scratch::new("item-general");
    assert_eq!(
        loot(&overlapping_periods(&scratch), "kris", false),
        policy(LootAccess::Group, 60, 60)
    );
}

#[test]
fn excellent_periods_apply_to_an_item_without_overrides() {
    let scratch = Scratch::new("excellent-alone");
    assert_eq!(
        loot(&overlapping_periods(&scratch), "small_axe", true),
        policy(LootAccess::Group, 0, 120)
    );
}

#[test]
fn item_lifetime_wins_over_excellent_lifetime() {
    let scratch = Scratch::new("item-lifetime");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\nlifetime_seconds = 30",
    );
    assert_eq!(loot(&world, "kris", true), policy(LootAccess::Group, 30, 30));
}

#[test]
fn profile_item_priority_wins_over_generation_item_priority() {
    let scratch = Scratch::new("profile-item");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        "generation.toml",
        "\n[loot.items.kris]\npriority_seconds = 60\nlifetime_seconds = 120",
    );
    append(&scratch, PROFILE, "\n[loot.items.kris]\npriority_seconds = 0");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 0, 120));
}

#[test]
fn rejects_zero_excellent_lifetime_even_with_zero_priority() {
    let scratch = Scratch::new("zero-excellent");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.excellent]\npriority_seconds = 0\nlifetime_seconds = 0",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.excellent.lifetime_seconds",
            "positive, got 0",
        ],
    );
}

#[test]
fn rejects_zero_item_lifetime_even_with_zero_priority() {
    let scratch = Scratch::new("zero-item");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.items.kris]\npriority_seconds = 0\nlifetime_seconds = 0",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.items.kris.lifetime_seconds",
            "positive, got 0",
        ],
    );
}

#[test]
fn priority_can_last_until_expiration() {
    let scratch = Scratch::new("exclusive-loot");
    let world = with_settings(example_config(), &scratch, "[loot]\npriority_seconds = 60");
    assert_eq!(loot(&world, "kris", false), policy(LootAccess::Group, 60, 60));
}

#[test]
fn rejects_general_priority_above_lifetime() {
    let scratch = Scratch::new("excess-general");
    let world = with_settings(example_config(), &scratch, "[loot]\npriority_seconds = 120");
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.priority_seconds (120) exceeds",
            PROFILE,
            "loot.lifetime_seconds (60)",
        ],
    );
}

#[test]
fn rejects_excellent_priority_above_lifetime() {
    let scratch = Scratch::new("excess-excellent");
    let world = with_settings(example_config(), &scratch, "[loot.excellent]\npriority_seconds = 120");
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.excellent.priority_seconds (120) exceeds",
            PROFILE,
            "loot.lifetime_seconds (60)",
        ],
    );
}

#[test]
fn rejects_item_priority_above_only_the_excellent_lifetime() {
    let scratch = Scratch::new("excess-excellent-item");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 60",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.items.kris.priority_seconds (60) exceeds",
            "loot.excellent.lifetime_seconds (30)",
        ],
    );
}

#[test]
fn rejects_positive_item_priority_for_public_loot() {
    let scratch = Scratch::new("public-item");
    let world = with_settings(
        example_config(),
        &scratch,
        "[loot]\naccess = 'public'\npriority_seconds = 0\n[loot.items.kris]\npriority_seconds = 30",
    );
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.access",
            "public",
            "loot.items.kris.priority_seconds is 30",
        ],
    );
}

#[test]
fn rejects_an_empty_table_for_an_unknown_item() {
    let scratch = Scratch::new("empty-item");
    let world = with_settings(example_config(), &scratch, "[loot.items.unknown_sword]");
    refuses(&world, &["world-settings.toml", "loot.items.unknown_sword", "catalog"]);
}

#[test]
fn rejects_an_unknown_item_in_the_profile() {
    let scratch = Scratch::new("profile-unknown-item");
    let world = generation_copy(&scratch);
    append(&scratch, PROFILE, "\n[loot.items.unknown_sword]\npriority_seconds = 0");
    refuses(&world, &[PROFILE, "loot.items.unknown_sword", "catalog"]);
}

#[test]
fn rejects_an_unknown_item_in_the_generation() {
    let scratch = Scratch::new("base-unknown-item");
    let world = generation_copy(&scratch);
    append(
        &scratch,
        "generation.toml",
        "\n[loot.items.unknown_sword]\npriority_seconds = 0",
    );
    refuses(&world, &["generation.toml", "loot.items.unknown_sword", "catalog"]);
}

#[test]
fn rejects_zero_loot_lifetime() {
    let scratch = Scratch::new("loot-zero");
    let config = with_settings(example_config(), &scratch, "[loot]\nlifetime_seconds = 0\n");
    refuses(
        &config,
        &["world-settings.toml", "loot.lifetime_seconds", "positive, got 0"],
    );
}

#[test]
fn rejects_priority_that_exceeds_an_inherited_lifetime() {
    let scratch = Scratch::new("loot-long-priority");
    let config = with_settings(
        example_config(),
        &scratch,
        "[loot.items.kris]\npriority_seconds = 120\n",
    );
    refuses(
        &config,
        &[
            "world-settings.toml",
            "loot.items.kris.priority_seconds (120) exceeds",
            PROFILE,
            "loot.lifetime_seconds (60)",
        ],
    );
}

#[test]
fn rejects_public_access_with_an_inherited_positive_priority() {
    let scratch = Scratch::new("loot-public-priority");
    let config = with_settings(example_config(), &scratch, "[loot]\naccess = 'public'\n");
    refuses(
        &config,
        &[
            "world-settings.toml",
            "loot.access",
            PROFILE,
            "loot.priority_seconds is 30",
        ],
    );
}

#[test]
fn rejects_an_unknown_loot_catalog_key() {
    let scratch = Scratch::new("loot-unknown-key");
    let config = with_settings(
        example_config(),
        &scratch,
        "[loot.items.unknown_sword]\npriority_seconds = 0\n",
    );
    refuses(&config, &["world-settings.toml", "loot.items.unknown_sword", "catalog"]);
}

#[test]
fn rejects_a_world_without_a_game_profile() {
    let scratch = Scratch::new("missing-game-profile");
    let text = without_obfuscation()
        .lines()
        .filter(|line| !line.starts_with("game_profile ="))
        .collect::<Vec<_>>()
        .join("\n");
    scratch.write("world.toml", &text);
    let error = load(&scratch.0.join("world.toml"))
        .expect_err("world.game_profile is required")
        .to_string();
    assert!(
        error.contains("world.toml") && error.contains("game_profile"),
        "{error}"
    );
}

#[test]
fn rejects_an_empty_profile_name_in_the_world_file() {
    invalid_name("empty-profile", "");
}

#[test]
fn rejects_a_profile_outside_the_profiles_directory() {
    invalid_name("escaping-profile", "../fast");
}

fn invalid_name(case: &str, name: &str) {
    let scratch = Scratch::new(case);
    let text = without_obfuscation().replace("\"repack-1.02i\"", &format!("{name:?}"));
    scratch.write("world.toml", &text);
    let result = load(&scratch.0.join("world.toml"));
    let Err(error) = result else {
        panic!("invalid profile name accepted")
    };
    let error = error.to_string();
    assert!(
        error.contains("ASCII") && error.contains("start") && error.contains("._-"),
        "{error}"
    );
    assert!(
        error.contains("world.toml") && error.contains("world.game_profile") && error.contains(&format!("{name:?}")),
        "{error}"
    );
}

#[test]
fn rejects_a_world_with_a_profile_the_generation_does_not_declare() {
    let scratch = Scratch::new("unknown-game-profile");
    let text = without_obfuscation().replace("game_profile = \"repack-1.02i\"", "game_profile = 'absent'");
    scratch.write("world.toml", &text);
    let mut config = load(&scratch.0.join("world.toml")).expect("the world selects a named profile");
    config.world.generation = example_config().world.generation;
    refuses(
        &config,
        &["world.toml", "world.game_profile", "absent", "profiles/absent.toml"],
    );
}

#[test]
fn a_world_can_select_another_profile_in_the_generation() {
    let scratch = Scratch::new("another-profile");
    scratch.copy_generation(&example_config().world.generation);
    scratch.write("profiles/fast.toml", EXPERIENCE);
    let text = without_obfuscation()
        .replace("repack-1.02i", "fast")
        .replace("../generations/season-1", ".");
    scratch.write("world.toml", &text);
    let world = load(&scratch.0.join("world.toml")).expect("select fast");
    check_rates(&world, [5.0, 1.0, 1.0]);
}

#[test]
fn rejects_rate_events_with_their_origin() {
    let scratch = Scratch::new("rate-events");
    let world = with_settings(example_config(), &scratch, WINDOW);
    refuses(&world, &["world-settings.toml:2:", "rewards.events is not supported"]);
}

#[test]
fn rejects_even_an_empty_rate_event_list() {
    let scratch = Scratch::new("empty-events");
    let world = with_settings(example_config(), &scratch, "rewards.events = []");
    refuses(&world, &["world-settings.toml:1:", "rewards.events is not supported"]);
}

fn content_example() -> Generation {
    let mut world = example_config();
    world.world.content_settings =
        Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/content.example.toml"));
    world.load_generation().expect("content settings example")
}

#[test]
fn the_content_example_overrides_all_three_rates() {
    assert_rates(&content_example(), [5.0, 1.5, 1.0]);
}

#[test]
fn the_content_example_gives_ordinary_kris_zero_priority() {
    assert_eq!(
        periods(&content_example(), "kris", false),
        policy(LootAccess::Group, 0, 60)
    );
}

#[test]
fn the_content_example_extends_excellent_kris_lifetime() {
    assert_eq!(
        periods(&content_example(), "kris", true),
        policy(LootAccess::Group, 0, 120)
    );
}

#[test]
fn the_content_example_keeps_general_priority_for_other_items() {
    assert_eq!(
        periods(&content_example(), "small_axe", false),
        policy(LootAccess::Group, 30, 60)
    );
}

fn generation_copy(scratch: &Scratch) -> Config {
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    config.world.generation = scratch.0.clone();
    config
}

fn append(scratch: &Scratch, file: &str, text: &str) {
    let current = std::fs::read_to_string(scratch.0.join(file)).expect("read copied file");
    scratch.write(file, &(current + text));
}

fn with_settings(mut config: Config, scratch: &Scratch, text: &str) -> Config {
    scratch.write("world-settings.toml", text);
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    config
}

#[test]
fn the_generation_rejects_positional_lists() {
    let scratch = Scratch::new("manifest-lists");
    let world = generation_copy(&scratch);
    for (field, list) in rates::LISTS.into_iter().chain(loot::LISTS) {
        scratch.write("generation.toml", &format!("{MANIFEST}{field} = {list}"));
        refuses(&world, &["generation.toml:4", field, "table"]);
    }
}

#[test]
fn the_profile_rejects_positional_lists() {
    let scratch = Scratch::new("profile-lists");
    let world = generation_copy(&scratch);
    for (field, list) in rates::LISTS.into_iter().chain(loot::LISTS) {
        scratch.write(PROFILE, &format!("{field} = {list}"));
        refuses(&world, &[&format!("{PROFILE}:1"), field, "table"]);
    }
}

fn refuses(config: &Config, details: &[&str]) {
    let Err(error) = config.load_generation() else {
        panic!("invalid game rules accepted");
    };
    let error = error.to_string();
    for detail in details {
        assert!(error.contains(detail), "missing {detail:?} in {error}");
    }
}

fn check_rates(config: &Config, expected: [f64; 3]) {
    assert_rates(&config.load_generation().expect("valid rates"), expected);
}

fn assert_rates(generation: &Generation, expected: [f64; 3]) {
    let rates = generation.game_rules().rewards;
    let actual = [
        rates.monster_experience_multiplier.get(),
        rates.common_chance_multiplier.get(),
        rates.zen_amount_multiplier.get(),
    ];
    assert!(
        actual.map(f64::to_bits) == expected.map(f64::to_bits),
        "rates {actual:?}, expected {expected:?}"
    );
}

fn loot(config: &Config, key: &str, excellent: bool) -> (LootAccess, Duration, Duration) {
    periods(&config.load_generation().expect("valid periods"), key, excellent)
}

fn periods(generation: &Generation, key: &str, excellent: bool) -> (LootAccess, Duration, Duration) {
    let item = item(key, excellent);
    generation.items().validate_instance(&item).expect("valid weapon");
    let rule = generation.game_rules().loot.for_item(&item);
    (rule.access(), rule.priority(), rule.lifetime())
}

fn zen(config: &Config) -> (LootAccess, Duration, Duration) {
    let generation = config.load_generation().expect("valid periods");
    let rule = generation.game_rules().loot.for_zen();
    (rule.access(), rule.priority(), rule.lifetime())
}

fn policy(access: LootAccess, priority: u64, lifetime: u64) -> (LootAccess, Duration, Duration) {
    (access, Duration::from_secs(priority), Duration::from_secs(lifetime))
}

fn item(key: &str, excellent: bool) -> ItemInstance {
    let mut item = ItemInstance {
        definition: ItemKey(key.to_owned()),
        level: 0,
        durability: 18,
        options: Default::default(),
    };
    if excellent {
        item.options.insert(OptionKind::Excellent, 1);
    }
    item
}

#[test]
fn versus_rules_inherit_each_field_from_the_preceding_layer() {
    use game::AutomaticAreaTargets::{MonstersAndPlayers, MonstersOnly};

    let scratch = Scratch::new("versus-layers");
    let mut world = generation_copy(&scratch);
    let config = world.load_generation().expect("initial rules");
    let rules = config.game_rules().versus.expect("versus rules");
    assert_eq!(rules.minimum_level.get(), 6);
    assert_eq!(rules.automatic_area_targets, MonstersOnly);

    scratch.write(PROFILE, "versus.minimum_level = 7");
    world = with_settings(
        world,
        &scratch,
        "versus.automatic_area_targets = 'monsters_and_players'",
    );
    let config = world.load_generation().expect("layered rules");
    let rules = config.game_rules().versus.expect("versus rules");
    assert_eq!(rules.minimum_level.get(), 7);
    assert_eq!(rules.automatic_area_targets, MonstersAndPlayers);
}

#[test]
fn self_defense_timing_and_capacity_inherit_through_world_settings() {
    let scratch = Scratch::new("self-defense-layers");
    let world = generation_copy(&scratch);
    let config = world.load_generation().expect("bundled profile");
    let rules = config.game_rules().self_defense.expect("self-defense rules");
    assert_eq!(
        (
            rules.duration.as_millis(),
            rules.sweep_milliseconds.get(),
            rules.capacity.get()
        ),
        (30_000, 1_000, 5)
    );
    let world = with_settings(world, &scratch, "versus.self_defense.capacity = 8");
    let config = world.load_generation().expect("world overrides");
    let rules = config.game_rules().self_defense.expect("self-defense rules");
    assert_eq!(
        (
            rules.duration.as_millis(),
            rules.sweep_milliseconds.get(),
            rules.capacity.get()
        ),
        (30_000, 1_000, 8)
    );
}

#[test]
fn an_incomplete_self_defense_section_reports_the_missing_key() {
    let scratch = Scratch::new("incomplete-self-defense");
    let world = generation_copy(&scratch);
    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).expect("profile");
    scratch.write(PROFILE, &profile.replace("sweep_milliseconds = 1000\n", ""));
    let error = world.load_generation().expect_err("missing sweep period").to_string();
    assert!(
        error.contains(PROFILE) && error.contains("versus.self_defense.sweep_milliseconds"),
        "{error}"
    );
}

#[test]
fn reputation_recovery_is_opt_in_and_inherits_rates() {
    let scratch = Scratch::new("reputation-recovery-layers");
    let world = generation_copy(&scratch);
    assert!(
        world
            .load_generation()
            .unwrap()
            .game_rules()
            .reputation_recovery
            .is_none()
    );
    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).unwrap();
    scratch.write(
        PROFILE,
        &format!(
            "{profile}\n[versus.reputation_recovery]\npoints_per_second = 2\npoints_per_pve_kill = 7\nstep_cost = 11\n"
        ),
    );
    let world = with_settings(world, &scratch, "versus.reputation_recovery.points_per_second = 3");
    let generation = world.load_generation().unwrap();
    let rules = generation.game_rules().reputation_recovery.unwrap();
    assert_eq!(
        (
            rules.points_per_second,
            rules.points_per_pve_kill,
            rules.step_cost.get()
        ),
        (3, 7, 11)
    );
}

#[test]
fn reputation_recovery_reports_the_missing_key() {
    let scratch = Scratch::new("incomplete-reputation-recovery");
    let config = generation_copy(&scratch);
    append(
        &scratch,
        PROFILE,
        "\n[versus.reputation_recovery]\npoints_per_second = 0\nstep_cost = 11\n",
    );
    let error = config.load_generation().expect_err("missing reward rate").to_string();
    assert!(error.contains(PROFILE) && error.contains("versus.reputation_recovery.points_per_pve_kill"));
}

#[test]
fn reputation_recovery_rejects_invalid_costs_in_the_declaring_layer() {
    for cost in [0, 2_147_483_648_u32] {
        let scratch = Scratch::new("invalid-reputation-cost");
        let config = generation_copy(&scratch);
        let text = format!("versus.reputation_recovery.step_cost = {cost}");
        let error = with_settings(config, &scratch, &text)
            .load_generation()
            .expect_err("invalid cost")
            .to_string();
        assert!(error.contains("world-settings.toml") && error.contains("versus.reputation_recovery.step_cost"));
    }
}

#[test]
fn reputation_recovery_needs_death_rules() {
    let scratch = Scratch::new("reputation-recovery-without-death");
    let config = generation_copy(&scratch);
    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).unwrap();
    let (before, death) = profile.split_once("[death]\n").unwrap();
    let (_, following) = death.split_once("[progression.stat_points.dark_knight]").unwrap();
    let table = "[versus.reputation_recovery]\npoints_per_second = 0\npoints_per_pve_kill = 0\nstep_cost = 11\n";
    scratch.write(
        PROFILE,
        &format!("{before}{table}\n[progression.stat_points.dark_knight]{following}"),
    );
    let error = config
        .load_generation()
        .expect_err("death required for recovery")
        .to_string();
    assert!(error.contains("versus.reputation_recovery requires [death]"), "{error}");
}

#[test]
fn reputation_enforcement_is_opt_in_and_inherits_each_list() {
    let scratch = Scratch::new("reputation-enforcement-layers");
    let world = generation_copy(&scratch);
    let loaded = world.load_generation().unwrap();
    assert!(loaded.game_rules().reputation_enforcement.is_none());

    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).unwrap();
    scratch.write(
        PROFILE,
        &format!("{profile}\n[versus.reputation_enforcement]\nguard_targets = ['outlaw']\ndeny_shop = ['murderer']\n"),
    );
    let world = with_settings(
        world,
        &scratch,
        "[versus.reputation_enforcement]\ndeny_shop = []\ndeny_travel = ['murderer']",
    );
    let loaded = world.load_generation().unwrap();
    let rules = loaded.game_rules().reputation_enforcement.as_ref().unwrap();
    assert_eq!(rules.guard_targets, [game::Reputation::Outlaw]);
    assert!(rules.deny_shop.is_empty());
    assert_eq!(rules.deny_travel, [game::Reputation::Murderer]);
}

#[test]
fn reputation_enforcement_reports_unknown_grades_in_the_declaring_layer() {
    let scratch = Scratch::new("reputation-enforcement-unknown-rank");
    let world = generation_copy(&scratch);
    let profile = std::fs::read_to_string(scratch.0.join(PROFILE)).unwrap();
    scratch.write(
        PROFILE,
        &format!("{profile}\n[versus.reputation_enforcement]\ndeny_vault = ['wanted']\n"),
    );
    let error = world
        .load_generation()
        .expect_err("unknown reputation grade")
        .to_string();
    assert!(
        error.contains(PROFILE) && error.contains("deny_vault") && error.contains("wanted"),
        "{error}"
    );
}

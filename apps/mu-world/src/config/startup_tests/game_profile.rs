use content::{Generation, LootAccess};
use game::items::{ItemInstance, ItemKey, OptionKind};

use super::{Config, Scratch, example_config, load, without_obfuscation};

const PROFILE: &str = "profiles/repack-1.02i.toml";
const EXPERIENCE: &str = "[rewards.experience]\nmonster_multiplier = 5.0\n";
const CHANCE: &str = "[rewards.loot.monsters]\ncommon_chance_multiplier = 1.5\n";
const RATES: &str = "
[rewards.experience]
monster_multiplier = 5.0
[rewards.loot.monsters]
common_chance_multiplier = 1.5
zen_amount_multiplier = 1.0
";

#[test]
fn a_world_overrides_rates_per_field_without_changing_another_world() {
    let scratch = Scratch::new("game-rates");
    let inherited = example_config();
    let mut fast = with_settings(inherited.clone(), &scratch, EXPERIENCE);
    fast.world.id = 1;
    fast.world.name = "Fast".to_owned();
    check_rates(&fast, [5.0, 1.0, 2500.0]);
    check_rates(&inherited, [2500.0, 1.0, 2500.0]);
}

#[test]
fn a_world_can_override_only_the_zen_amount() {
    let scratch = Scratch::new("zen-override");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = 1.5",
    );
    check_rates(&world, [2500.0, 1.0, 1.5]);
}

#[test]
fn a_zero_zen_rate_disables_the_amount() {
    let scratch = Scratch::new("zero-zen");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multiplier = 0.0",
    );
    check_rates(&world, [2500.0, 1.0, 0.0]);
}

#[test]
fn the_repack_uses_separate_multipliers_for_experience_chance_and_zen() {
    check_rates(&example_config(), [2500.0, 1.0, 2500.0]);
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
    let world = with_settings(config, &scratch, settings);
    refuses(&world, &[PROFILE, field, "no value configured"]);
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
            "-1",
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
        &["generation.toml", "rewards.experience.monster_multiplier", "-1"],
    );
}

#[test]
fn rejects_negative_profile_experience_even_when_the_world_replaces_it() {
    let scratch = Scratch::new("negative-profile");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.experience]\nmonster_multiplier = -1.0");
    refuses(
        &with_settings(world, &scratch, EXPERIENCE),
        &[PROFILE, "rewards.experience.monster_multiplier", "-1"],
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
            "NaN",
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
        &["world-settings.toml", "rewards.experience.monster_multiplier", "inf"],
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
            "-1",
        ],
    );
}

#[test]
fn rejects_non_finite_rates_even_if_the_world_would_replace_them() {
    let scratch = Scratch::new("non-finite-rate");
    let config = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.experience]\nmonster_multiplier = inf\n");
    let config = with_settings(config, &scratch, RATES);
    refuses(&config, &[PROFILE, "rewards.experience.monster_multiplier", "inf"]);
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
fn the_repack_gives_normal_and_excellent_drops_thirty_seconds_of_priority() {
    let config = example_config();
    assert_eq!(loot(&config, "kris", false), (LootAccess::Group, 30, 60));
    assert_eq!(loot(&config, "kris", true), (LootAccess::Group, 30, 60));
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
    assert_eq!(loot(&public, "kris", false), (LootAccess::Public, 0, 60));
    assert_eq!(loot(&group, "kris", false), (LootAccess::Group, 30, 60));
}

#[test]
fn the_profile_can_change_group_access_to_individual() {
    let scratch = Scratch::new("profile-access");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot]\naccess = 'individual'");
    assert_eq!(loot(&world, "kris", false), (LootAccess::Individual, 30, 60));
}

#[test]
fn a_world_can_reserve_loot_for_an_individual() {
    let scratch = Scratch::new("individual-access");
    let world = with_settings(example_config(), &scratch, "[loot]\naccess = 'individual'");
    assert_eq!(loot(&world, "kris", false), (LootAccess::Individual, 30, 60));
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
        (LootAccess::Group, 60, 120)
    );
}

#[test]
fn item_priority_wins_over_general_priority() {
    let scratch = Scratch::new("item-general");
    assert_eq!(
        loot(&overlapping_periods(&scratch), "kris", false),
        (LootAccess::Group, 60, 60)
    );
}

#[test]
fn excellent_periods_apply_to_an_item_without_overrides() {
    let scratch = Scratch::new("excellent-alone");
    assert_eq!(
        loot(&overlapping_periods(&scratch), "small_axe", true),
        (LootAccess::Group, 0, 120)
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
    assert_eq!(loot(&world, "kris", true), (LootAccess::Group, 30, 30));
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
    assert_eq!(loot(&world, "kris", false), (LootAccess::Group, 0, 120));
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
        &["world-settings.toml", "loot.excellent.lifetime_seconds", "positive"],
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
        &["world-settings.toml", "loot.items.kris.lifetime_seconds", "positive"],
    );
}

#[test]
fn priority_can_last_until_expiration() {
    let scratch = Scratch::new("exclusive-loot");
    let world = with_settings(example_config(), &scratch, "[loot]\npriority_seconds = 60");
    assert_eq!(loot(&world, "kris", false), (LootAccess::Group, 60, 60));
}

#[test]
fn rejects_general_priority_above_lifetime() {
    let scratch = Scratch::new("excess-general");
    let world = with_settings(example_config(), &scratch, "[loot]\npriority_seconds = 120");
    refuses(
        &world,
        &[
            "world-settings.toml",
            "loot.priority_seconds",
            "exceeds",
            PROFILE,
            "loot.lifetime_seconds",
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
            "loot.excellent.priority_seconds",
            "exceeds",
            PROFILE,
            "loot.lifetime_seconds",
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
            "loot.items.kris.priority_seconds",
            "exceeds",
            "loot.excellent.lifetime_seconds",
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
            "loot.items.kris.priority_seconds",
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
fn reload_enabling_excellent_applies_the_excellent_lifetime() {
    let scratch = Scratch::new("excellent-reload");
    let mut generation = ordinary_kris(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 0",
    );
    generation
        .reload_items(&example_config().world.generation.join("content/items.toml"))
        .expect("allow Excellent");
    assert_eq!(periods(&generation, "kris", true), (LootAccess::Group, 0, 120));
}

#[test]
fn invalid_excellent_periods_leave_the_previous_catalog_in_place() {
    let scratch = Scratch::new("invalid-reload");
    let mut generation = ordinary_kris(
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 30\n[loot.items.kris]\npriority_seconds = 60",
    );
    let result = generation.reload_items(&example_config().world.generation.join("content/items.toml"));
    let error = result.expect_err("Excellent priority exceeds lifetime").to_string();
    for detail in [
        "world-settings.toml",
        "loot.items.kris.priority_seconds",
        "loot.excellent.lifetime_seconds",
        "exceeds",
    ] {
        assert!(error.contains(detail), "{error}");
    }
    let kris = generation.items.get("kris").expect("original Kris");
    assert!(!kris.options.contains(&OptionKind::Excellent));
    assert_eq!(periods(&generation, "kris", false), (LootAccess::Group, 60, 60));
}

fn ordinary_kris(scratch: &Scratch, settings: &str) -> Generation {
    let world = generation_copy(scratch);
    let file = "content/items.toml";
    let items = std::fs::read_to_string(scratch.0.join(file)).expect("season items");
    scratch.write(file, &items.replacen(", \"excellent\"", "", 1));
    let generation = with_settings(world, scratch, settings)
        .load_generation()
        .expect("ordinary Kris");
    assert!(
        !generation
            .items
            .get("kris")
            .expect("Kris")
            .options
            .contains(&OptionKind::Excellent)
    );
    generation
}

#[test]
fn rejects_zero_loot_lifetime() {
    let scratch = Scratch::new("loot-zero");
    let config = with_settings(example_config(), &scratch, "[loot]\nlifetime_seconds = 0\n");
    refuses(&config, &["world-settings.toml", "loot.lifetime_seconds", "positive"]);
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
            "loot.items.kris.priority_seconds",
            PROFILE,
            "loot.lifetime_seconds",
        ],
    );
}

#[test]
fn rejects_public_access_with_an_inherited_positive_priority() {
    let scratch = Scratch::new("loot-public-priority");
    let config = with_settings(example_config(), &scratch, "[loot]\naccess = 'public'\n");
    refuses(
        &config,
        &["world-settings.toml", "loot.access", PROFILE, "loot.priority_seconds"],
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
    let error = result.expect_err("invalid profile name accepted").to_string();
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
    let window = r#"[[rewards.events]]
key = "xp_doble"
starts_at = 2026-12-26T00:00:00-03:00
ends_at = 2026-12-28T00:00:00-03:00
experience.monster_multiplier = 2.0
"#;
    let world = with_settings(example_config(), &scratch, window);
    refuses(&world, &["world-settings.toml", "rewards.events is not supported"]);
}

#[test]
fn rejects_even_an_empty_rate_event_list() {
    let scratch = Scratch::new("empty-events");
    let world = with_settings(example_config(), &scratch, "rewards.events = []");
    refuses(&world, &["world-settings.toml", "rewards.events is not supported"]);
}

#[test]
fn the_content_example_resolves_against_the_repack_profile() {
    let mut world = example_config();
    world.world.content_settings =
        Some(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/content.example.toml"));
    check_rates(&world, [5.0, 1.5, 1.0]);
    assert_eq!(loot(&world, "kris", false), (LootAccess::Group, 0, 60));
    assert_eq!(loot(&world, "kris", true), (LootAccess::Group, 0, 120));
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
    let generation = config.load_generation().expect("valid rates");
    let rates = generation.game_rules.rewards;
    let actual = [
        rates.monster_multiplier,
        rates.common_chance_multiplier,
        rates.zen_amount_multiplier,
    ];
    assert!(
        actual.map(f64::to_bits) == expected.map(f64::to_bits),
        "rates {actual:?}, expected {expected:?}"
    );
}

fn loot(config: &Config, key: &str, excellent: bool) -> (LootAccess, u64, u64) {
    periods(&config.load_generation().expect("valid periods"), key, excellent)
}

fn periods(generation: &Generation, key: &str, excellent: bool) -> (LootAccess, u64, u64) {
    let rules = &generation.game_rules;
    let mut item = ItemInstance {
        definition: ItemKey(key.to_owned()),
        level: 0,
        durability: 20,
        options: Default::default(),
    };
    if excellent {
        item.options.insert(OptionKind::Excellent, 1);
    }
    let rule = rules.loot.for_item(&item);
    (rule.access, rule.priority.as_secs(), rule.lifetime.as_secs())
}

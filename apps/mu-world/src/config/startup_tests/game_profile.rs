use content::LootAccess;
use game::items::{ItemInstance, ItemKey, OptionKind};

use super::{Config, Scratch, example_config, load, without_obfuscation};

const PROFILE: &str = "profiles/repack-1.02i.toml";
const RATES: &str = r#"
[rewards.experience]
monster_multiplier = 5.0

[rewards.loot.monsters]
common_chance_multiplier = 1.5
"#;

#[test]
fn a_world_overrides_rates_per_field_without_changing_another_world() {
    let scratch = Scratch::new("game-rates");
    let inherited = generation_copy(&scratch);
    scratch.write(
        PROFILE,
        "[rewards.experience]\nmonster_multiplier = 2500.0\n\n[rewards.loot.monsters]\ncommon_chance_multiplier = 1.0\n",
    );
    let mut fast = with_settings(inherited.clone(), &scratch, RATES);
    fast.world.id = 1;
    fast.world.name = "Fast".to_owned();
    assert_eq!(rates(&fast), [5.0_f64, 1.5, 1.0].map(f64::to_bits));
    assert_eq!(rates(&inherited), [2500.0_f64, 1.0, 1.0].map(f64::to_bits));
}

#[test]
fn the_repack_uses_separate_multipliers_for_experience_chance_and_zen() {
    assert_eq!(rates(&example_config()), [2500.0_f64, 1.0, 2500.0].map(f64::to_bits));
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
fn a_catalog_rule_overrides_one_period_and_inherits_the_excellent_period() {
    let scratch = Scratch::new("loot-specific");
    let config = generation_copy(&scratch);
    append(&scratch, PROFILE, "\n[loot.excellent]\npriority_seconds = 0\n");
    append(
        &scratch,
        "generation.toml",
        "\n[loot.items.kris]\npriority_seconds = 60\n",
    );
    let config = with_settings(
        config,
        &scratch,
        "[loot.excellent]\nlifetime_seconds = 120\n[loot.items.kris]\npriority_seconds = 30\n",
    );
    assert_eq!(loot(&config, "kris", true), (LootAccess::Group, 30, 120));
    assert_eq!(loot(&config, "kris", false), (LootAccess::Group, 30, 60));
    assert_eq!(loot(&config, "small_axe", true), (LootAccess::Group, 0, 120));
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
    let text = without_obfuscation().replace("game_profile = \"repack-1.02i\"\n", "");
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
fn rejects_a_world_with_a_profile_the_generation_does_not_declare() {
    let scratch = Scratch::new("unknown-game-profile");
    let text = without_obfuscation().replace("game_profile = \"repack-1.02i\"", "game_profile = 'absent'");
    scratch.write("world.toml", &text);
    let mut config = load(&scratch.0.join("world.toml")).expect("the world selects a named profile");
    config.world.generation = example_config().world.generation;
    refuses(&config, &["world.game_profile", "absent", "profiles/absent.toml"]);
}

#[test]
fn rejects_rate_events_with_their_origin() {
    let scratch = Scratch::new("rate-events");
    let config = with_settings(
        example_config(),
        &scratch,
        "[[rewards.events]]\nkey = 'xp_doble'\nexperience.monster_multiplier = 2.0\n",
    );
    refuses(&config, &["world-settings.toml", "rewards.events"]);
}

fn generation_copy(scratch: &Scratch) -> Config {
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    config.world.generation = scratch.0.clone();
    config
}

fn append(scratch: &Scratch, file: &str, text: &str) {
    let current = std::fs::read_to_string(scratch.0.join(file)).unwrap();
    scratch.write(file, &(current + text));
}

fn with_settings(mut config: Config, scratch: &Scratch, text: &str) -> Config {
    scratch.write("world-settings.toml", text);
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    config
}

fn refuses(config: &Config, details: &[&str]) {
    let error = config.load_generation().expect_err("invalid game rules").to_string();
    for detail in details {
        assert!(error.contains(detail), "missing {detail:?} in {error}");
    }
}

fn rates(config: &Config) -> [u64; 3] {
    let rules = config.load_generation().unwrap().game_rules.unwrap();
    [
        rules.rewards.monster_multiplier,
        rules.rewards.common_chance_multiplier,
        rules.rewards.zen_amount_multiplier,
    ]
    .map(f64::to_bits)
}

fn loot(config: &Config, key: &str, excellent: bool) -> (LootAccess, u64, u64) {
    let rules = config.load_generation().unwrap().game_rules.unwrap();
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

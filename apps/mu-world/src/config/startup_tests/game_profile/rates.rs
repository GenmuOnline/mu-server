use super::super::ATTACK_TABLES;
use super::{
    CHANCE, MANIFEST, MONSTERS, PROFILE, Scratch, check_rates, example_config, generation_copy, refuses, with_settings,
};

const ZEN: &str = "rewards.loot.monsters.zen_amount_multiplier";

#[test]
fn changing_only_chance_preserves_profile_zen() {
    let scratch = Scratch::new("chance-only");
    let world = generation_copy(&scratch);
    scratch.write(
        PROFILE,
        "[rewards.experience]\nmonster_multiplier = 2500.0\n\
         [rewards.loot.monsters]\ncommon_chance_multiplier = 0.0\nzen_amount_multiplier = 2500.0",
    );
    let world = with_settings(world, &scratch, CHANCE);
    check_rates(&world, [2500.0, 1.5, 2500.0]);
}

#[test]
fn profile_chance_overrides_the_generation() {
    let scratch = Scratch::new("profile-chance");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, CHANCE);
    check_rates(&world, [1.0, 1.5, 1.0]);
}

#[test]
fn a_world_inherits_chance_declared_only_by_the_profile() {
    let scratch = Scratch::new("only-profile-chance");
    let world = generation_copy(&scratch);
    scratch.write("generation.toml", MANIFEST);
    scratch.write(
        PROFILE,
        &format!(
            "{MONSTERS}{ATTACK_TABLES}{}[loot]\naccess = 'group'\npriority_seconds = 30\nlifetime_seconds = 60\n[loot.zen]\npriority_seconds = 0\nlifetime_seconds = 30",
            super::RATES
        ),
    );
    check_rates(&world, [5.0, 1.5, 1.0]);
}

#[test]
fn zero_profile_chance_overrides_a_positive_base() {
    let scratch = Scratch::new("profile-zero");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.loot.monsters]\ncommon_chance_multiplier = 0.0");
    check_rates(&world, [1.0, 0.0, 1.0]);
}

#[test]
fn rejects_fractional_negative_rates() {
    let scratch = Scratch::new("negative-fraction");
    for field in [
        "rewards.experience.monster_multiplier",
        "rewards.loot.monsters.common_chance_multiplier",
        ZEN,
    ] {
        let world = with_settings(example_config(), &scratch, &format!("{field} = -0.5"));
        refuses(&world, &["world-settings.toml", field, "got -0.5"]);
    }
}

#[test]
fn rejects_nonfinite_zen_in_the_world() {
    let scratch = Scratch::new("zen-finiteness");
    for (input, reason) in [("nan", "got nan"), ("inf", "got inf")] {
        let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {input}"));
        refuses(&world, &["world-settings.toml", ZEN, reason]);
    }
}

#[test]
fn rejects_nonfinite_generation_rates_before_applying_the_profile() {
    let scratch = Scratch::new("generation-finiteness");
    let world = generation_copy(&scratch);
    for (input, reason) in [("nan", "got nan"), ("inf", "got inf")] {
        scratch.write("generation.toml", &format!("{MANIFEST}{ZEN} = {input}"));
        refuses(&world, &["generation.toml", ZEN, reason]);
    }
}

#[test]
fn mistyped_generation_rate_keeps_its_path() {
    let scratch = Scratch::new("manifest-type");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        &format!("{MANIFEST}[rewards.loot.monsters]\nzen_amount_multiplier = 'double'"),
    );
    refuses(&world, &["generation.toml:4", ZEN, "double"]);
}

#[test]
fn mistyped_profile_rate_keeps_its_path() {
    let scratch = Scratch::new("profile-type");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[rewards.loot.monsters]\nzen_amount_multiplier = 'double'");
    refuses(&world, &[PROFILE, ZEN, "double"]);
}

#[test]
fn rejects_unknown_monster_reward_fields() {
    let scratch = Scratch::new("unknown-monster-rate");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.loot.monsters]\nzen_amount_multipler = 1.5",
    );
    refuses(
        &world,
        &["world-settings.toml:2", "unknown field `zen_amount_multipler`"],
    );
}

#[test]
fn rejects_events_in_the_manifest() {
    let scratch = Scratch::new("manifest-events");
    let world = generation_copy(&scratch);
    scratch.write("generation.toml", &format!("{MANIFEST}{}", super::WINDOW));
    refuses(&world, &["generation.toml:4:", "rewards.events is not supported"]);
}

#[test]
fn rejects_events_in_the_profile() {
    let scratch = Scratch::new("profile-events");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, super::WINDOW);
    refuses(&world, &["repack-1.02i.toml:2:", "rewards.events is not supported"]);
}

pub(super) const LISTS: [(&str, &str); 4] = [
    ("rewards.experience", "[5.0, -1.0]"),
    ("rewards", "[{monster_multiplier = 5.0}, {}]"),
    ("rewards.loot", "[{}, {}]"),
    ("rewards.loot.monsters", "[1.0, 2.0, -1.0]"),
];

#[test]
fn reward_sections_reject_positional_lists() {
    let scratch = Scratch::new("reward-lists");
    for (field, list) in LISTS {
        let world = with_settings(example_config(), &scratch, &format!("{field} = {list}"));
        refuses(&world, &["world-settings.toml:1", field, "table"]);
    }
}

#[test]
fn overflowing_experience_names_the_file_field_and_reason() {
    let scratch = Scratch::new("rate-overflow");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.experience]\nmonster_multiplier = -1e400",
    );
    refuses(
        &world,
        &[
            "world-settings.toml:2",
            "rewards.experience.monster_multiplier",
            "floating-point number overflowed",
        ],
    );
}

#[test]
fn a_rate_too_small_to_represent_cannot_silently_become_zero() {
    let scratch = Scratch::new("rate-underflow");
    for literal in ["-1e-400", "1e-400"] {
        let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {literal}"));
        refuses(&world, &["world-settings.toml:1", ZEN, literal, "zero"]);
    }
}

#[test]
fn explicit_zero_experience_is_valid() {
    let scratch = Scratch::new("zero-xp");
    for zero in ["0.0", "-0.0", "0.0e-400"] {
        let world = with_settings(
            example_config(),
            &scratch,
            &format!("rewards.experience.monster_multiplier = {zero}"),
        );
        let generation = world.load_generation().expect("explicit zero");
        assert_eq!(
            generation
                .game_rules()
                .rewards
                .monster_experience_multiplier
                .get()
                .abs()
                .to_bits(),
            0
        );
    }
}

#[test]
fn rejected_rates_report_the_original_literal() {
    let scratch = Scratch::new("original-rate");
    for literal in ["-9007199254740993", "-1e-300", "-inf"] {
        let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {literal}"));
        refuses(&world, &["world-settings.toml:1", ZEN, &format!("got {literal}")]);
    }
}

#[test]
fn long_rate_literals_are_abbreviated_in_errors() {
    let scratch = Scratch::new("large-rate");
    let value = format!("-1.{}5", "0".repeat(512));
    let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {value}"));
    let error = world.load_generation().expect_err("negative rate").to_string();
    assert!(
        error.contains("got -1.000") && error.ends_with("...") && !error.contains(&value),
        "{error}"
    );
}

#[test]
fn a_64_character_rate_is_shown_in_full() {
    let scratch = Scratch::new("full-rate");
    let literal = format!("-1.{}5", "0".repeat(60));
    let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {literal}"));
    let error = world.load_generation().expect_err("negative rate").to_string();
    assert!(error.ends_with(&format!("got {literal}")), "{error}");
}

#[test]
fn a_65_character_rate_shows_the_first_64_and_an_ellipsis() {
    let scratch = Scratch::new("shortened-rate");
    let first_64 = format!("-1.{}5", "0".repeat(60));
    let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {first_64}6"));
    let error = world.load_generation().expect_err("negative rate").to_string();
    assert!(error.ends_with(&format!("got {first_64}...")), "{error}");
}

#[test]
fn all_three_rates_can_come_from_the_generation() {
    let scratch = Scratch::new("distinct-base-rates");
    let world = generation_copy(&scratch);
    scratch.write(
        "generation.toml",
        &format!(
            "{MANIFEST}[rewards.experience]\nmonster_multiplier = 5.0\n\
        [rewards.loot.monsters]\ncommon_chance_multiplier = 0.25\nzen_amount_multiplier = 1.5"
        ),
    );
    scratch.write(
        PROFILE,
        &format!("{MONSTERS}{ATTACK_TABLES}[loot]\naccess = 'group'\npriority_seconds = 30\nlifetime_seconds = 60\n[loot.zen]\npriority_seconds = 0\nlifetime_seconds = 30"),
    );
    check_rates(&world, [5.0, 0.25, 1.5]);
}

#[test]
fn a_boolean_zen_rate_reports_the_nested_field() {
    let scratch = Scratch::new("boolean-rate");
    let world = with_settings(example_config(), &scratch, &format!("{ZEN} = true"));
    refuses(&world, &["world-settings.toml:1", ZEN, "true"]);
}

#[test]
fn rejects_misspelled_experience_multiplier() {
    let scratch = Scratch::new("unknown-xp");
    let world = with_settings(
        example_config(),
        &scratch,
        "[rewards.experience]\nmonster_multplier = 5.0",
    );
    refuses(&world, &["world-settings.toml:2", "unknown field `monster_multplier`"]);
}

#[test]
fn rejects_misspelled_reward_sections() {
    let scratch = Scratch::new("unknown-reward");
    let world = with_settings(example_config(), &scratch, "[rewards]\nexperienc = {}");
    refuses(&world, &["world-settings.toml:2", "unknown field `experienc`"]);
}

#[test]
fn rejects_misspelled_reward_loot_sections() {
    let scratch = Scratch::new("unknown-loot-reward");
    let world = with_settings(example_config(), &scratch, "[rewards.loot]\nmonster = {}");
    refuses(&world, &["world-settings.toml:2", "unknown field `monster`"]);
}

#[test]
fn the_game_profile_rejects_vip_packages() {
    let scratch = Scratch::new("profile-vip");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[vip]");
    refuses(&world, &[PROFILE, "unknown field `vip`"]);
}

#[test]
fn rejects_an_empty_event_table_at_its_source_line() {
    let scratch = Scratch::new("empty-events-table");
    let world = with_settings(example_config(), &scratch, "[rewards]\nevents = {}");
    refuses(&world, &["world-settings.toml:2:", "rewards.events is not supported"]);
}

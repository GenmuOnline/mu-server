use super::{CHANCE, PROFILE, Scratch, append, check_rates, example_config, generation_copy, refuses, with_settings};

const MANIFEST: &str = "name = 'season-1'\nprotocol = 'custom-1.02.09'\n";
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
            "{}[loot]\naccess = 'group'\npriority_seconds = 30\nlifetime_seconds = 60",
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
    for (input, reason) in [("nan", "got NaN"), ("inf", "got inf")] {
        let world = with_settings(example_config(), &scratch, &format!("{ZEN} = {input}"));
        refuses(&world, &["world-settings.toml", ZEN, reason]);
    }
}

#[test]
fn rejects_nonfinite_generation_rates_before_applying_the_profile() {
    let scratch = Scratch::new("generation-finiteness");
    let world = generation_copy(&scratch);
    for (input, reason) in [("nan", "got NaN"), ("inf", "got inf")] {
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
    append(&scratch, "generation.toml", super::WINDOW);
    refuses(&world, &["generation.toml", "rewards.events is not supported"]);
}

#[test]
fn rejects_events_in_the_profile() {
    let scratch = Scratch::new("profile-events");
    let world = generation_copy(&scratch);
    append(&scratch, PROFILE, super::WINDOW);
    refuses(&world, &[PROFILE, "rewards.events is not supported"]);
}

#[test]
fn reward_sections_reject_positional_lists() {
    let scratch = Scratch::new("reward-lists");
    for (field, list) in [
        ("rewards.experience", "[5.0, -1.0]"),
        ("rewards", "[{monster_multiplier = 5.0}, {}]"),
        ("rewards.loot", "[{}, {}]"),
        ("rewards.loot.monsters", "[1.0, 2.0, -1.0]"),
    ] {
        let world = with_settings(example_config(), &scratch, &format!("{field} = {list}"));
        refuses(&world, &["world-settings.toml:1", field, "table"]);
    }
}

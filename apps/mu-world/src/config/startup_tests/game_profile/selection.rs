use super::{
    EXPERIENCE, PROFILE, Scratch, check_rates, example_config, generation_copy, invalid_name, load, without_obfuscation,
};

#[test]
fn rejects_a_whitespace_only_profile() {
    invalid_name("blank-profile", "   ");
}

#[test]
fn rejects_an_absolute_profile_path() {
    invalid_name("absolute-profile", "/fast");
}

#[test]
fn profile_names_must_start_with_an_ascii_letter_or_digit() {
    for name in ["_fast", ".fast", "-fast", "ñandú"] {
        invalid_name("profile-initial", name);
    }
}

#[test]
fn rejects_separators_spaces_and_non_ascii_characters_in_profile_names() {
    for name in ["a/b", "a\\b", "a b", "añ", "a:"] {
        invalid_name("profile-suffix", name);
    }
}

#[test]
fn accepts_the_profile_name_alphabet() {
    let scratch = Scratch::new("valid-profile-name");
    scratch.copy_generation(&example_config().world.generation);
    for name in ["0", "a", "Z", "9.A_z-0"] {
        scratch.write(&format!("profiles/{name}.toml"), EXPERIENCE);
        let text = without_obfuscation()
            .replace("repack-1.02i", name)
            .replace("../generations/season-1", ".");
        scratch.write("world.toml", &text);
        let world = load(&scratch.0.join("world.toml")).expect("valid profile name");
        check_rates(&world, [5.0, 1.0, 1.0]);
    }
}

#[test]
fn the_same_profile_name_is_local_to_each_generation() {
    let first = Scratch::new("profile-first");
    let second = Scratch::new("profile-second");
    let fast = generation_copy(&first);
    let slow = generation_copy(&second);
    first.write(PROFILE, EXPERIENCE);
    second.write(PROFILE, "[rewards.experience]\nmonster_multiplier = 1.5");
    check_rates(&fast, [5.0, 1.0, 1.0]);
    check_rates(&slow, [1.5, 1.0, 1.0]);
}

#[test]
fn a_settings_error_starts_with_the_settings_file() {
    let scratch = Scratch::new("settings-origin");
    let text = without_obfuscation()
        .replace("../generations/season-1", ".")
        .replace("[client]", "content_settings = 'rules.toml'\n[client]");
    scratch.copy_generation(&example_config().world.generation);
    scratch.write("world.toml", &text);
    scratch.write("rules.toml", "[loot]\nlifetime_seconds = 0");
    let config = load(&scratch.0.join("world.toml")).expect("valid world");
    let error = config.load_generation().expect_err("invalid lifetime").to_string();
    assert!(
        error.starts_with(&format!("{}:2:", scratch.0.join("rules.toml").display())),
        "{error}"
    );
}

#[test]
fn a_toml_error_keeps_the_file_and_key_on_one_line() {
    let scratch = Scratch::new("toml-line");
    let world = generation_copy(&scratch);
    scratch.write(PROFILE, "[loot.excellent]\npriority_seconds = 'later'");
    let error = world.load_generation().expect_err("mistyped period").to_string();
    assert!(
        error.contains("loot.excellent.priority_seconds")
            && error.contains("repack-1.02i.toml:2")
            && !error.contains('\n'),
        "{error}"
    );
}

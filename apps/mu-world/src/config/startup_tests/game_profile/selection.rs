use super::{
    EXPERIENCE, PROFILE, Scratch, check_rates, example_config, generation_copy, invalid_name, load, without_obfuscation,
};

#[test]
fn a_world_list_cannot_hide_a_conflicting_profile() {
    let scratch = Scratch::new("positional-world");
    scratch.write(
        "server.toml",
        r#"world = [
            0, "Main", "192.0.2.10", 1000, true,
            "../generations/season-1", "repack-1.02i",
            "content.example.toml", "vip.toml", "gold", 120,
            { game_profile = "absent" }
        ]
        [client]
        listen = "192.0.2.10:55901""#,
    );
    let Err(error) = load(&scratch.0.join("server.toml")) else {
        panic!("positional world accepted");
    };
    let error = error.to_string();
    assert!(error.contains("server.toml") && error.contains("[world]"), "{error}");
}

#[test]
fn a_missing_profile_without_a_config_file_starts_with_the_field() {
    let text = without_obfuscation().replace("repack-1.02i", "absent");
    let mut world: super::Config = toml::from_str(&text).expect("inline configuration");
    world.world.generation = example_config().world.generation;
    let error = world.load_generation().expect_err("absent profile").to_string();
    assert!(
        error.starts_with("world.game_profile: ") && error.contains("profiles/absent.toml"),
        "{error}"
    );
}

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

#[test]
fn a_missing_rate_names_the_selected_profile_without_inventing_a_line() {
    let scratch = Scratch::new("absent-rate");
    let mut world = generation_copy(&scratch);
    scratch.write("generation.toml", "name = 'season-1'\nprotocol = 'custom-1.02.09'\n");
    scratch.write("profiles/fast.toml", "");
    world.world.game_profile = "fast".to_owned();
    super::refuses(
        &world,
        &["profiles/fast.toml: no value configured for rewards.experience.monster_multiplier"],
    );
}

#[test]
fn an_unreadable_profile_reports_its_own_path() {
    let scratch = Scratch::new("unreadable-profile");
    let mut world = generation_copy(&scratch);
    world.world.game_profile = "folder".to_owned();
    let path = scratch.0.join("profiles/folder.toml");
    std::fs::create_dir(&path).expect("directory in place of a profile");
    let error = world
        .load_generation()
        .expect_err("a directory cannot be read as TOML")
        .to_string();
    assert!(error.starts_with(&path.display().to_string()), "{error}");
}

#[test]
fn an_alternate_game_profile_coexists_with_vip_and_world_overrides() {
    let scratch = Scratch::new("game-and-vip");
    let mut world = generation_copy(&scratch);
    scratch.write("profiles/fast.toml", EXPERIENCE);
    scratch.write("vip.toml", "[vip]\npackages = [{key = 'gold', name = 'Gold'}]");
    world.world.game_profile = "fast".to_owned();
    world.world.vip_profile = Some(scratch.0.join("vip.toml"));
    world.world.required_vip = Some("gold".to_owned());
    let world = super::with_settings(world, &scratch, super::CHANCE);
    check_rates(&world, [5.0, 1.5, 1.0]);
}

#[test]
fn catalog_keys_cannot_split_a_diagnostic_across_lines() {
    let scratch = Scratch::new("control-keys");
    for value in ["30", "'late'"] {
        let text = format!("[loot.items.\"bad\\r\\nname\"]\nlifetime_seconds = {value}");
        let world = super::with_settings(example_config(), &scratch, &text);
        let error = world.load_generation().expect_err("invalid catalog entry").to_string();
        assert!(!error.contains(['\r', '\n']), "{error:?}");
        assert!(
            error.contains("world-settings.toml") && error.contains("bad\\r\\nname"),
            "{error:?}"
        );
    }
}

const UNSAFE_TEXT: &str = r"near\u001B[31m\b\r\nin `by\u0085\u2028\u2029";
const ESCAPED_TEXT: &str = r"near\u{1b}[31m\u{8}\r\nin `by\u{85}\u{2028}\u{2029}";

#[test]
fn invalid_access_escapes_controls_and_preserves_path_like_text() {
    let scratch = Scratch::new("access-controls");
    let text = format!(r#"loot.access = "{UNSAFE_TEXT}""#);
    let world = super::with_settings(example_config(), &scratch, &text);
    let error = world.load_generation().expect_err("invalid access").to_string();
    assert!(
        error.contains(&format!("unknown variant `{ESCAPED_TEXT}`")),
        "{error:?}"
    );
    assert!(error.ends_with(" in `loot.access`"), "{error:?}");
}

#[test]
fn unknown_fields_escape_controls_in_the_reason() {
    let scratch = Scratch::new("field-controls");
    let text = format!(r#"loot."{UNSAFE_TEXT}" = 30"#);
    let world = super::with_settings(example_config(), &scratch, &text);
    let error = world.load_generation().expect_err("unknown field").to_string();
    assert!(error.contains(&format!("unknown field `{ESCAPED_TEXT}`")), "{error:?}");
    assert!(
        !error.contains(char::is_control) && !error.contains(['\u{2028}', '\u{2029}']),
        "{error:?}"
    );
}

#[test]
fn a_mistyped_period_escapes_controls_in_the_toml_path() {
    let scratch = Scratch::new("path-controls");
    let text = format!(r#"loot.items."{UNSAFE_TEXT}".lifetime_seconds = 'late'"#);
    let world = super::with_settings(example_config(), &scratch, &text);
    let error = world.load_generation().expect_err("invalid period").to_string();
    assert!(
        error.ends_with(&format!(" in `loot.items.{ESCAPED_TEXT}.lifetime_seconds`")),
        "{error:?}"
    );
}

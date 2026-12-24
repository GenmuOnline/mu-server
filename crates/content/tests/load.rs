mod support;

use std::path::Path;
use std::time::Duration;
use std::{fs, io};

use content::{ContentError, Generation, load_for_world};
use game::{Cell, MapNumber};
use support::TestDirectory;

#[test]
fn invalid_pickup_access_is_safe_to_report_without_a_source_file() {
    use serde::Deserialize;
    use serde::de::value::{Error, StrDeserializer};

    let input = StrDeserializer::<Error>::new("near\u{1b}[31m\u{8}by\u{2028}");
    let error = content::LootAccess::deserialize(input)
        .expect_err("invalid access")
        .to_string();
    assert!(error.contains(r"near\u{1b}[31m\u{8}by\u{2028}"), "{error:?}");
}

#[test]
fn a_toml_diagnostic_escapes_directly_deserialized_loot_access_once() {
    use std::collections::BTreeMap;

    let text = r#"access = "a\nb\\n\"c'd\u001B\u3164" # source-only"#;
    let error = toml::from_str::<BTreeMap<String, content::LootAccess>>(text).expect_err("unknown access");
    let diagnostic = content::diagnostic_toml(&error);
    assert!(
        diagnostic.contains(r#"unknown variant `a\nb\\n\"c\'d\u{1b}\u{3164}`"#),
        "{diagnostic}"
    );
    assert!(diagnostic.ends_with(" in `access`"), "{diagnostic}");
    assert!(!diagnostic.contains("source-only"), "{diagnostic}");
}

const MAPS: &str = "
step_milliseconds = 100
max_step_milliseconds = 5000
walk_receive_milliseconds = 100
view_cells = 15
start_tolerance_cells = 3
longest_path_steps = 7
[[map]]
number = 0
terrain = 'one.cells'
";
const CLASSES: &str = "
[[class]]
key = 'magic_gladiator'
strength = 26
agility = 26
vitality = 26
energy = 26
command = 0
health = 110.0
mana = 60.0
start_map = 0
start_cell = { x = 1, y = 1 }
needs_a_character_of_level = 220
health_per_level = 1.0
mana_per_level = 1.0
health_per_vitality = 3.0
mana_per_energy = 2.0
bp_weights = [20, 25, 30, 15, 0]
";

fn load_fixture(folder: &Path) -> Result<Generation, ContentError> {
    load_for_world(folder, "fixture", None, None)
}

fn load_with_settings(folder: &Path, settings: &Path) -> Result<Generation, ContentError> {
    load_for_world(folder, "fixture", Some(settings), None)
}

#[test]
fn a_duplicate_profile_key_escapes_only_its_original_spelling() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let profile = "profiles/fixture.toml";
    fixture.write(
        profile,
        "[loot]\n\"na\u{3164}me\" = 10\n\"na\u{3164}me\" = 'value-only' # profile-source-only",
    )?;
    let error = load_fixture(fixture.path()).expect_err("duplicate profile key");
    let path = content::diagnostic_path(&fixture.path().join(profile));
    assert_eq!(
        error.to_string(),
        format!(r#"{path}:3: duplicate key `\"na\u{{3164}}me\"`"#)
    );
    Ok(())
}

#[test]
fn a_profile_error_without_a_position_does_not_blame_the_first_line() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let profile = "profiles/fixture.toml";
    let key = ["level"; 81].join(".");
    fixture.write(
        profile,
        &format!("[loot]\naccess = 'group'\npriority_seconds = 10\n{key} = 1\n"),
    )?;
    let error = load_fixture(fixture.path()).expect_err("too many dotted key segments");
    let path = content::diagnostic_path(&fixture.path().join(profile));
    assert_eq!(error.to_string(), format!("{path}: recursion limit"));
    Ok(())
}

#[test]
fn a_generation_without_monster_rules_is_rejected_by_name() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "profiles/fixture.toml",
        "[rewards.experience]\nmonster_multiplier = 1.0\n\
         [rewards.loot.monsters]\ncommon_chance_multiplier = 1.0\nzen_amount_multiplier = 1.0\n\
         [loot]\naccess = 'group'\npriority_seconds = 0\nlifetime_seconds = 60",
    )?;

    let error = load_fixture(fixture.path()).expect_err("no monster rules");

    let path = content::diagnostic_path(&fixture.path().join("profiles/fixture.toml"));
    assert_eq!(
        error.to_string(),
        format!("{path}: no value configured for monsters.decision_milliseconds")
    );
    Ok(())
}

struct Fixture(TestDirectory);

impl Fixture {
    fn new() -> io::Result<Self> {
        let fixture = Self(TestDirectory::new()?);
        fs::create_dir_all(fixture.path().join("content/maps"))?;
        fs::create_dir(fixture.path().join("profiles"))?;
        fixture.write(
            "profiles/fixture.toml",
            "[rewards.experience]\nmonster_multiplier = 1.0\n\
             [rewards.loot.monsters]\ncommon_chance_multiplier = 1.0\nzen_amount_multiplier = 1.0\n\
             [loot]\naccess = 'group'\npriority_seconds = 0\nlifetime_seconds = 60\n\
             [monsters]\ndecision_milliseconds = 500\npath_step_milliseconds = 300\npath_nodes = 14\npath_retreats = 9\nrest_milliseconds = 500\nstuck_milliseconds = 1000\ndestination_attempts = 10\ndiagonal_percent = 130\nstate_pulse_milliseconds = 1000\nrespawn_grace_milliseconds = 1000\ncontribution_lapse_milliseconds = 20000\ncontribution_slots = 40\ncontribution_reach_cells = 20\nchase_milliseconds = 400\nblocked_milliseconds = 400\nflee_milliseconds = 800\nreaction_milliseconds = 100",
        )?;
        fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n")?;
        fixture.write(
            "content/characters.toml",
            "per_account = 5\nname_pattern = '^[A-Za-z0-9]{3,10}$'\n",
        )?;
        fixture.write("content/maps.toml", MAPS)?;
        fixture.write("content/npcs.toml", "")?;
        fixture.write("content/classes.toml", CLASSES)?;
        fixture.write(
            "content/items.toml",
            "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n",
        )?;
        let row = format!("{}\n", "0".repeat(256));
        fixture.write("content/maps/one.cells", &format!("4{}{}", &row[1..], row.repeat(255)))?;
        Ok(fixture)
    }

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        fs::write(self.path().join(file), text)
    }

    fn path(&self) -> &Path {
        self.0.path()
    }
}

#[test]
fn reads_a_generation_from_disk() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.name, "fixture");
    assert_eq!(generation.protocol, "example");
    assert_eq!(generation.characters.per_account, 5);
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::from_millis(100));
    Ok(())
}

#[test]
fn an_incomplete_death_timing_names_the_missing_setting() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let path = "profiles/fixture.toml";
    let profile = fs::read_to_string(fixture.path().join(path))?;
    fixture.write(path, &profile.replace("respawn_grace_milliseconds = 1000", ""))?;
    let error = load_fixture(fixture.path()).expect_err("no respawn grace");
    assert!(error.to_string().contains("monsters.respawn_grace_milliseconds"));
    Ok(())
}

#[test]
fn loads_the_generations_walk_length_limit() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.maps[&MapNumber(0)].longest_path_steps, 7);
    Ok(())
}

#[test]
fn names_file_and_line_of_a_wrong_value() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/characters.toml", "per_account = 5\nname_pattern = '['\n")?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("characters.toml:2"), "{error}");
    assert!(error.contains("name_pattern"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_map_that_is_not_256_by_256() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/maps/one.cells", &format!("{}\n01\n", "0".repeat(256)))?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("one.cells:2"), "{error}");
    assert!(error.contains("256"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_class_born_on_a_blocked_cell() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/classes.toml", &CLASSES.replace("x = 1, y = 1", "x = 0, y = 0"))?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("classes.toml:12"), "{error}");
    assert!(error.contains("blocked"), "{error}");
    Ok(())
}

#[test]
fn server_settings_override_step_time_requirement_and_spawn() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "world.toml",
        "step_milliseconds = 42\n[[class]]\nkey = 'magic_gladiator'\nneeds_a_character_of_level = 0\nstart_map = 0\nstart_cell = { x = 2, y = 3 }\n",
    )?;
    let generation = load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::from_millis(42));
    assert_eq!(generation.classes[0].needs_a_character_of_level, None);
    assert_eq!(generation.classes[0].start_cell, Cell { x: 2, y: 3 });
    assert_eq!(
        load_fixture(fixture.path()).expect("valid generation").classes[0].needs_a_character_of_level,
        Some(220)
    );
    Ok(())
}

#[test]
fn names_a_missing_server_settings_file_without_a_line_number() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("world.toml: "), "{error}");
    Ok(())
}

#[test]
fn a_base_class_can_use_level_zero_to_disable_the_requirement() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/classes.toml", &CLASSES.replace("= 220", "= 0"))?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.classes[0].needs_a_character_of_level, None);
    Ok(())
}

#[test]
fn rejects_an_override_with_only_one_part_of_the_spawn() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "[[class]]\nkey = 'magic_gladiator'\nstart_map = 0\n")?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("world.toml:3"), "{error}");
    assert!(error.contains("start_cell"), "{error}");
    Ok(())
}

#[test]
fn a_class_cannot_start_with_an_unknown_item() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/classes.toml",
        &format!("{CLASSES}starter_items = [{{ slot = 0, item = 'unknown_blade' }}]\n"),
    )?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("classes.toml:19:"), "{error}");
    assert!(error.contains("unknown_blade"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_duplicate_map_number() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/maps.toml",
        &format!("{MAPS}\n[[map]]\nnumber = 0\nterrain = 'one.cells'\n"),
    )?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("maps.toml:13: duplicate map 0"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_terrain_path_outside_the_maps_directory() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/maps.toml", &MAPS.replace("one.cells", "../one.cells"))?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(
        error.contains("maps.toml:10: terrain must be a .cells filename"),
        "{error}"
    );
    Ok(())
}

#[test]
fn rejects_invalid_or_duplicate_class_keys() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (classes, reason) in [
        (CLASSES.replace("magic_gladiator", "invalid class"), "invalid class key"),
        (CLASSES.repeat(2), "duplicate class magic_gladiator"),
    ] {
        fixture.write("content/classes.toml", &classes)?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string();
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_an_override_to_an_unknown_map_or_blocked_cell() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (map, line, reason) in [(0, 4, "blocked start_cell"), (3, 3, "unknown start_map 3")] {
        fixture.write(
            "world.toml",
            &format!("[[class]]\nkey = 'magic_gladiator'\nstart_map = {map}\nstart_cell = {{ x = 0, y = 0 }}\n"),
        )?;
        let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("world.toml:{line}: {reason}")), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_an_unknown_server_settings_key() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "step_millisecond = 42\n")?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("world.toml:1: unknown field"), "{error}");
    Ok(())
}

#[test]
fn accepts_classes_named_by_a_generation() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/classes.toml",
        &CLASSES.replace("magic_gladiator", "garden_guard"),
    )?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.classes[0].key.0, "garden_guard");
    Ok(())
}

#[test]
fn rejects_an_override_for_a_class_absent_from_the_generation() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "world.toml",
        "[[class]]\nkey = 'garden_guard'\nneeds_a_character_of_level = 10\n",
    )?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("world.toml:2: class garden_guard is absent from this generation"),
        "{error}"
    );
    Ok(())
}

#[test]
fn rejects_repeated_overrides_for_the_same_class() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let row = "[[class]]\nkey = 'magic_gladiator'\nneeds_a_character_of_level = 100\n";
    fixture.write("world.toml", &row.repeat(2))?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("world.toml:5: duplicate class magic_gladiator"),
        "{error}"
    );
    Ok(())
}

#[test]
fn names_file_and_line_of_a_stat_out_of_range() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/classes.toml",
        &CLASSES.replace("health = 110.0", "health = inf"),
    )?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(
        error.contains("classes.toml:9: health must be finite and positive"),
        "{error}"
    );
    Ok(())
}

#[test]
fn requires_growth_for_each_class() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let (without_growth, _) = CLASSES.split_once("health_per_level").unwrap();
    fixture.write("content/classes.toml", without_growth)?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("health_per_level"), "{error}");
    Ok(())
}

#[test]
fn rejects_negative_or_non_finite_growth_at_its_source_line() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (line, field, invalid) in [
        (14, "health_per_level", "-1.0"),
        (15, "mana_per_level", "inf"),
        (16, "health_per_vitality", "-inf"),
        (17, "mana_per_energy", "nan"),
    ] {
        let original = CLASSES.lines().find(|row| row.starts_with(field)).unwrap();
        let classes = CLASSES.replace(original, &format!("{field} = {invalid}"));
        fixture.write("content/classes.toml", &classes)?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string();
        assert!(
            error.contains(&format!("classes.toml:{line}: {field} must be finite and nonnegative")),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn requires_five_nonnegative_bp_weights() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for weights in ["[-1, 0, 0, 0, 0]", "[10, 20, 30, 40]"] {
        fixture.write("content/classes.toml", &CLASSES.replace("[20, 25, 30, 15, 0]", weights))?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string();
        assert!(error.contains("classes.toml:18:"), "{error}");
    }
    Ok(())
}

#[test]
fn permits_immediate_movement_for_one_server() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "step_milliseconds = 0\n")?;
    let generation = load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::ZERO);
    assert_eq!(generation.classes[0].needs_a_character_of_level, Some(220));
    Ok(())
}

#[test]
fn uses_the_generations_step_ceiling_for_its_base_speed() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for time in [0, 5000, 5001] {
        fixture.write(
            "content/maps.toml",
            &MAPS.replace("step_milliseconds = 100", &format!("step_milliseconds = {time}")),
        )?;
        let result = load_fixture(fixture.path());
        if time == 5001 {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("maps.toml:2: step_milliseconds"), "{error}");
            assert!(error.contains("5000"), "{error}");
        } else {
            assert_eq!(result.unwrap().maps[&MapNumber(0)].step, Duration::from_millis(time));
        }
    }
    Ok(())
}

#[test]
fn uses_the_generations_step_ceiling_for_server_overrides() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/maps.toml", &MAPS.replace("= 5000", "= 1234"))?;
    fixture.write("world.toml", "step_milliseconds = 1234\n")?;
    let settings = fixture.path().join("world.toml");
    assert_eq!(
        load_with_settings(fixture.path(), &settings)
            .expect("valid generation")
            .maps[&MapNumber(0)]
            .step,
        Duration::from_millis(1234)
    );
    fixture.write("world.toml", "\nstep_milliseconds = 1235\n")?;
    let error = load_with_settings(fixture.path(), &settings)
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("world.toml:2: step_milliseconds"), "{error}");
    assert!(error.contains("1234"), "{error}");
    Ok(())
}

#[test]
fn server_settings_can_override_starting_health_and_mana_independently() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (override_value, pools) in [("health = 150.0", [150.0, 60.0]), ("mana = 80.0", [110.0, 80.0])] {
        fixture.write(
            "world.toml",
            &format!("[[class]]\nkey = 'magic_gladiator'\n{override_value}\n"),
        )?;
        let generation =
            load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
        assert_eq!([generation.classes[0].health, generation.classes[0].mana], pools);
    }
    Ok(())
}

#[test]
fn rejects_invalid_starting_health_and_mana_in_server_settings() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (override_value, reason) in [
        ("health = 0.0", "health must be finite and positive"),
        ("mana = nan", "mana must be finite and nonnegative"),
    ] {
        fixture.write(
            "world.toml",
            &format!("[[class]]\nkey = 'magic_gladiator'\n{override_value}\n"),
        )?;
        let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains(&format!("world.toml:3: {reason}")), "{error}");
    }
    Ok(())
}

#[test]
fn locates_invalid_utf8_in_toml() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fs::write(
        fixture.path().join("content/characters.toml"),
        b"per_account = 5\n\n# character names\nname_pattern = '\xff'\n",
    )?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("characters.toml:4:"), "{error}");
    assert!(error.contains("UTF-8"), "{error}");
    Ok(())
}

#[test]
fn locates_invalid_utf8_in_terrain() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut cells = format!("{}\n", "0".repeat(256)).repeat(256).into_bytes();
    cells[6 * 257 + 10] = 0xff;
    fs::write(fixture.path().join("content/maps/one.cells"), cells)?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("one.cells:7:"), "{error}");
    assert!(error.contains("UTF-8"), "{error}");
    Ok(())
}

#[test]
fn defaults_to_simultaneous_visibility_updates() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.visibility_update, game::VisibilityUpdate::Simultaneous);
    Ok(())
}

#[test]
fn a_server_can_override_the_generations_visibility_updates() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/maps.toml",
        &format!("visibility_update = 'sequential'\n{MAPS}"),
    )?;
    fixture.write("world.toml", "visibility_update = 'simultaneous'\n")?;
    let base = load_fixture(fixture.path()).expect("valid generation");
    let server = load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
    assert_eq!(base.visibility_update, game::VisibilityUpdate::Sequential);
    assert_eq!(server.visibility_update, game::VisibilityUpdate::Simultaneous);

    fixture.write("world.toml", "step_milliseconds = 400\n")?;
    let server = load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
    assert_eq!(server.visibility_update, game::VisibilityUpdate::Sequential);
    Ok(())
}

#[test]
fn invalid_visibility_distinguishes_a_newline_from_a_literal_backslash_n() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", r#"visibility_update = "a\nb\\n\"c\\d""#)?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .expect_err("unknown visibility")
        .to_string();
    assert!(
        error.contains(r#"unknown visibility_update "a\nb\\n\"c\\d", expected simultaneous or sequential"#),
        "{error:?}"
    );
    Ok(())
}

#[test]
fn mistyped_period_distinguishes_a_newline_from_a_literal_backslash_n() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", r#"loot.priority_seconds = "a\nb\\n\"c\\d""#)?;
    let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
        .expect_err("mistyped priority")
        .to_string();
    assert!(
        error.ends_with(r#"invalid type: string "a\nb\\n\"c\\d", expected u64 in `loot.priority_seconds`"#),
        "{error:?}"
    );
    Ok(())
}

#[test]
fn a_starter_item_error_shows_the_untrusted_key_once() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let settings = fixture.path().join("world.toml");
    fixture.write(
        "world.toml",
        r#"[[class]]
key = 'magic_gladiator'
starter_items = [{ item = "bad\n\u001B[31m\u202E\u200B\u3164" }]"#,
    )?;
    let error = load_with_settings(fixture.path(), &settings)
        .expect_err("invalid starter item")
        .to_string();
    let file = content::diagnostic_path(&settings);
    let key = r"bad\n\u{1b}[31m\u{202e}\u{200b}\u{3164}";
    assert_eq!(
        error,
        format!("{file}:3: magic_gladiator starter item {key}: unknown definition")
    );
    Ok(())
}

#[test]
fn rejects_invalid_visibility_updates_in_map_rules() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (value, reason) in [
        ("'alternate'", "expected simultaneous or sequential"),
        ("42", "expected a string"),
        ("{ sequential = {} }", "expected a string"),
    ] {
        fixture.write("content/maps.toml", &format!("\nvisibility_update = {value}\n{MAPS}"))?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string();
        assert!(error.contains("maps.toml:2:"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn rejects_invalid_visibility_updates_in_server_settings() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (value, reason) in [
        ("'alternate'", "expected simultaneous or sequential"),
        ("42", "expected a string"),
        ("{ sequential = {} }", "expected a string"),
    ] {
        fixture.write(
            "world.toml",
            &format!("step_milliseconds = 400\nvisibility_update = {value}\n"),
        )?;
        let error = load_with_settings(fixture.path(), &fixture.path().join("world.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("world.toml:2:"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn a_server_can_change_the_receive_interval_without_changing_step_time() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "walk_receive_milliseconds = 240\n")?;
    let world = load_with_settings(fixture.path(), &fixture.path().join("world.toml")).expect("valid generation");
    assert_eq!(world.walk_receive_interval, Duration::from_millis(240));
    assert_eq!(world.maps[&MapNumber(0)].step, Duration::from_millis(100));
    Ok(())
}

#[test]
fn a_world_cannot_grant_an_item_only_defined_by_another_generation() {
    let fixture = Fixture::new().unwrap();
    fixture
        .write(
            "world.toml",
            "[[starter_grant]]\nenabled = true\nitems = [{ item = 'ring_of_warrior_80' }]\n",
        )
        .unwrap();
    let settings = fixture.path().join("world.toml");
    let error = load_with_settings(fixture.path(), &settings)
        .expect_err("invalid generation")
        .to_string();
    assert!(
        error.contains("ring_of_warrior_80") && error.contains("unknown definition"),
        "{error}"
    );
    let original = fs::read_to_string(fixture.path().join("content/items.toml")).unwrap();
    let item = "[[item]]\nkey = 'ring_of_warrior_80'\nclient = { group = 8, number = 3 }\nsize = [2, 2]\nbase_level = 0\ndurability = 7\n";
    fixture
        .write("content/items.toml", &format!("{original}{item}"))
        .unwrap();
    let other = load_with_settings(fixture.path(), &settings).expect("valid generation");
    let instance = &other.classes[0].starter_items[&12];
    assert_eq!(instance.durability, 7);
    let definition = other.items().validate_instance(instance).expect("valid catalog entry");
    assert_eq!((definition.client.group, definition.client.number), (8, 3));
    assert!(other.items().from_client(13, 20, 2).is_none());
}

#[test]
fn loads_npcs_and_rejects_invalid_configuration() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let row = "[[npc]]\nkey = 'merchant'\nkind = 'shop'\nshop = 'weapons'\nmap = 0\ncell = { x = 1, y = 1 }\nfacing = 3\nclass = 251\n";
    fixture.write("content/npcs.toml", row)?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(generation.npcs.len(), 1);
    assert_eq!(generation.npcs[0].interaction_range, 5);
    for (invalid, reason) in [
        (row.replace("shop = 'weapons'\n", ""), "shop"),
        (row.replace("map = 0", "map = 2"), "unknown map"),
        (row.replace("x = 1, y = 1", "x = 0, y = 0"), "walkable"),
        (row.replace("kind = 'shop'", "kind = 'other'"), "kind"),
        (row.replace("class = 251", "class = 240"), "class"),
        (row.replace("x = 1", "x = 256"), "x"),
        (format!("{row}{row}"), "duplicate"),
        (row.replace("facing = 3", "facing = 8"), "facing"),
        (
            row.replace("class = 251", "class = 251\ninteraction_range = 0"),
            "interaction_range",
        ),
    ] {
        fixture.write("content/npcs.toml", &invalid)?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string();
        assert!(error.contains("npcs.toml:") && error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn a_generation_without_an_npc_file_has_no_npcs() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fs::remove_file(fixture.path().join("content/npcs.toml"))?;
    assert!(load_fixture(fixture.path()).expect("valid generation").npcs.is_empty());
    Ok(())
}

#[test]
fn rejects_more_npcs_than_available_object_indexes() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let records = (0..4800)
        .map(|index| format!("[[npc]]\nkey = 'npc_{index}'\nkind = 'vault'\nmap = 0\ncell = {{ x = 1, y = 1 }}\nfacing = 1\nclass = 240\n"))
        .collect::<String>();
    fixture.write("content/npcs.toml", &records)?;
    let error = load_fixture(fixture.path())
        .expect_err("invalid generation")
        .to_string();
    assert!(error.contains("4799"), "{error}");
    Ok(())
}

#[test]
fn shop_stock_rejects_overlapping_and_unknown_items() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/items.toml", "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n[[item]]\nkey = 'thing'\nclient = { group = 14, number = 0 }\nsize = [2, 2]\ndurability = 1\nbase_level = 0\n")?;
    fixture.write("content/shops.toml", "[[shop]]\nkey = 'test'\nentries = [{ slot = 0, item = 'thing', raw_price = 100 }, { slot = 1, item = 'thing', raw_price = 100 }]\n")?;
    assert!(
        load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string()
            .contains("overlap")
    );
    fixture.write(
        "content/shops.toml",
        "[[shop]]\nkey = 'test'\nentries = [{ slot = 0, item = 'missing', raw_price = 100 }]\n",
    )?;
    assert!(
        load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string()
            .contains("missing")
    );
    Ok(())
}

#[test]
fn vip_profile_replaces_generation_catalog_and_world_can_clear_it() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 20 }]\n")?;
    fixture.write(
        "profile.toml",
        "[vip]\npackages = [{ key = 'hunter', name = 'Hunter', item_drop_bonus_percent = 10 }]\n",
    )?;
    fixture.write("settings.toml", "[vip]\npackages = []\n")?;
    let profile = fixture.path().join("profile.toml");
    let settings = fixture.path().join("settings.toml");
    let generation = load_for_world(fixture.path(), "fixture", None, Some(&profile)).expect("valid VIP profile");
    assert!(generation.vip.package("gold").is_none());
    assert_eq!(generation.vip.package("hunter").unwrap().item_drop_bonus_percent, 10);
    let generation =
        load_for_world(fixture.path(), "fixture", Some(&settings), Some(&profile)).expect("valid VIP profile");
    assert!(generation.vip.package("hunter").is_none());
    Ok(())
}

#[test]
fn configured_shop_reference_must_exist_when_stock_file_exists() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/npcs.toml", "[[npc]]\nkey = 'shop'\nkind = 'shop'\nshop = 'typo'\nmap = 0\ncell = { x = 1, y = 1 }\nfacing = 0\nclass = 251\n")?;
    fixture.write("content/shops.toml", "[[shop]]\nkey = 'test'\nentries = []\n")?;
    assert!(
        load_fixture(fixture.path())
            .expect_err("invalid generation")
            .to_string()
            .contains("typo")
    );
    Ok(())
}

#[test]
fn vip_inherits_missing_lists_and_resolves_each_effect_independently() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 20 }, { key = 'hunter', name = 'Hunter', experience_bonus_percent = 10, item_drop_bonus_percent = 30, allow_overlap = true }]\n")?;
    fixture.write("profile.toml", "[vip]\n")?;
    fixture.write("settings.toml", "[vip]\n")?;
    let generation = load_for_world(
        fixture.path(),
        "fixture",
        Some(&fixture.path().join("settings.toml")),
        Some(&fixture.path().join("profile.toml")),
    )
    .unwrap();
    let gold = generation.vip.package("gold").unwrap();
    assert_eq!(gold.item_drop_bonus_percent, 0);
    assert!(!gold.allow_overlap);
    assert!(generation.vip.package("hunter").unwrap().allow_overlap);
    let bonuses = generation.vip.bonuses([
        ("gold", false),
        ("hunter", false),
        ("hunter", false),
        ("unknown", false),
    ]);
    assert_eq!(bonuses.experience_bonus_percent, 20);
    assert_eq!(bonuses.item_drop_bonus_percent, 30);
    Ok(())
}

#[test]
fn shop_entries_validate_bounds_price_and_attributes() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/items.toml", "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n[[item]]\nkey = 'thing'\nclient = { group = 14, number = 0 }\nsize = [2, 2]\ndurability = 1\nbase_level = 0\n")?;
    for (entry, expected) in [
        ("slot = 7, item = 'thing', raw_price = 100", "outside"),
        ("slot = 112, item = 'thing', raw_price = 100", "outside"),
        ("slot = 0, item = 'thing', raw_price = 0", "nonzero"),
        (
            "slot = 0, item = 'thing', raw_price = 100, options = { unknown = 1 }",
            "unknown item option",
        ),
        ("slot = 0, item = 'thing', raw_price = 100, level = 1", "level"),
    ] {
        fixture.write(
            "content/shops.toml",
            &format!("[[shop]]\nkey = 'test'\nentries = [{{ {entry} }}]\n"),
        )?;
        let error = load_fixture(fixture.path())
            .expect_err("invalid shop entry")
            .to_string();
        assert!(error.contains(expected), "{error}");
    }
    Ok(())
}

#[test]
fn vip_rejects_duplicate_keys_even_when_a_later_layer_replaces_them() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\npackages = [\n  { key = 'gold', name = 'Gold' },\n  { key = 'gold', name = 'Other' },\n]\n")?;
    fixture.write("profile.toml", "[vip]\npackages = []\n")?;
    let error = load_for_world(
        fixture.path(),
        "fixture",
        None,
        Some(&fixture.path().join("profile.toml")),
    )
    .expect_err("invalid VIP catalog")
    .to_string();
    assert!(error.contains("generation.toml:6"), "{error}");
    assert!(error.contains("duplicate"), "{error}");
    Ok(())
}

#[test]
fn vip_reports_invalid_package_fields_in_their_source_file() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for (entry, reason) in [
        ("{ key = 'Gold', name = 'Gold' }", "key"),
        ("{ key = 'gold', name = ' ' }", "name"),
        ("{ key = 'gold', name = 'Gold', experience_bonus_percent = -1 }", "u32"),
    ] {
        fixture.write("profile.toml", &format!("[vip]\npackages = [\n  {entry}\n]\n"))?;
        let error = load_for_world(
            fixture.path(),
            "fixture",
            None,
            Some(&fixture.path().join("profile.toml")),
        )
        .expect_err("invalid VIP catalog")
        .to_string();
        assert!(error.contains("profile.toml:3"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

#[test]
fn vip_profile_rejects_unrelated_settings() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("profile.toml", "step_milliseconds = 100\n[vip]\n")?;
    let error = load_for_world(
        fixture.path(),
        "fixture",
        None,
        Some(&fixture.path().join("profile.toml")),
    )
    .expect_err("invalid VIP catalog")
    .to_string();
    assert!(error.contains("profile.toml:1"), "{error}");
    Ok(())
}

#[test]
fn vip_can_cap_overlapping_grants_and_restore_max_in_a_child_layer() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\nexperience_stacking = { sum_cap_percent = 50 }\nitem_drop_stacking = { sum_cap_percent = 25 }\npackages = [{ key = 'gold', name = 'Gold', allow_overlap = true, experience_bonus_percent = 30, item_drop_bonus_percent = 20 }]\n")?;
    fixture.write("profile.toml", "[vip]\nexperience_stacking = 'max'\n")?;
    let generation = load_fixture(fixture.path()).expect("VIP generation");
    let bonuses = generation.vip.bonuses([("gold", false), ("gold", true)]);
    assert_eq!(bonuses.experience_bonus_percent, 50);
    assert_eq!(bonuses.item_drop_bonus_percent, 25);
    let generation = load_for_world(
        fixture.path(),
        "fixture",
        None,
        Some(&fixture.path().join("profile.toml")),
    )
    .expect("valid VIP profile");
    let bonuses = generation.vip.bonuses([("gold", false), ("gold", true)]);
    assert_eq!(bonuses.experience_bonus_percent, 30);
    assert_eq!(bonuses.item_drop_bonus_percent, 25);
    Ok(())
}

#[test]
fn vip_capped_stacking_combines_distinct_packages_and_deduplicates_disallowed_overlap() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\nexperience_stacking = { sum_cap_percent = 100 }\npackages = [{ key = 'gold', name = 'Gold', experience_bonus_percent = 30 }, { key = 'hunter', name = 'Hunter', experience_bonus_percent = 20 }]\n")?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(
        generation
            .vip
            .bonuses([("gold", false), ("gold", false), ("hunter", false)])
            .experience_bonus_percent,
        50
    );
    Ok(())
}

#[test]
fn vip_capped_stacking_saturates_before_applying_the_cap() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\nexperience_stacking = { sum_cap_percent = 4294967295 }\npackages = [{ key = 'gold', name = 'Gold', allow_overlap = true, experience_bonus_percent = 4294967295 }]\n")?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    assert_eq!(
        generation
            .vip
            .bonuses([("gold", false), ("gold", true)])
            .experience_bonus_percent,
        u32::MAX
    );
    Ok(())
}

#[test]
fn vip_ordinary_grants_in_multiple_scopes_do_not_stack_even_when_overlap_is_allowed() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n[vip]\nexperience_stacking = { sum_cap_percent = 100 }\npackages = [{ key = 'gold', name = 'Gold', allow_overlap = true, experience_bonus_percent = 20 }, { key = 'hunter', name = 'Hunter', experience_bonus_percent = 10 }]\n")?;
    let generation = load_fixture(fixture.path()).expect("valid generation");
    for grants in [
        [
            ("gold", false),
            ("gold", false),
            ("gold", true),
            ("hunter", true),
            ("hunter", false),
        ],
        [
            ("hunter", false),
            ("gold", true),
            ("hunter", true),
            ("gold", false),
            ("gold", false),
        ],
    ] {
        assert_eq!(generation.vip.bonuses(grants).experience_bonus_percent, 50);
    }
    Ok(())
}

#[test]
fn the_public_loader_rejects_names_outside_the_profile_grammar() -> io::Result<()> {
    let fixture = Fixture::new()?;
    for name in ["", "../fast", "/fast", "a/b", "  "] {
        let error = load_for_world(fixture.path(), name, None, None)
            .expect_err("profile name must be checked by content")
            .to_string();
        assert!(
            error.contains("invalid game profile name") && error.contains(&format!("{name:?}")),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn absent_keys_point_to_the_array_table() -> io::Result<()> {
    for (file, table) in [("items", "item"), ("classes", "class"), ("npcs", "npc")] {
        let fixture = Fixture::new()?;
        fixture.write(&format!("content/{file}.toml"), &format!("[[{table}]]\n"))?;
        let error = load_fixture(fixture.path()).expect_err("missing key").to_string();
        assert!(
            error.contains(&format!("{file}.toml:1: missing field `key` in `{table}`")),
            "{error}"
        );
    }
    Ok(())
}

#[test]
fn mistyped_keys_in_array_tables_name_the_field() -> io::Result<()> {
    for (file, table) in [("items", "item"), ("classes", "class"), ("npcs", "npc")] {
        let fixture = Fixture::new()?;
        fixture.write(&format!("content/{file}.toml"), &format!("[[{table}]]\nkey = 345\n"))?;
        let error = load_fixture(fixture.path())
            .expect_err("key must be a string")
            .to_string();
        assert!(
            error.contains(&format!("{file}.toml:2:")) && error.contains(&format!("in `{table}.key`")),
            "{error}"
        );
    }
    Ok(())
}

const NO_BONUS: &str =
    "[durability]\nnormal_bonus = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]\nexcellent_bonus = 0\n";

fn one_item_catalog(key: &str) -> String {
    format!(
        "{NO_BONUS}[[item]]\nkey = '{key}'\nclient = {{ group = 14, number = 0 }}\nsize = [1, 1]\ndurability = 1\nbase_level = 0\n"
    )
}

fn add_catalog(fixture: &Fixture, name: &str, items: &str) -> io::Result<()> {
    fs::create_dir_all(fixture.path().join("content/catalogs").join(name))?;
    fixture.write(&format!("content/catalogs/{name}/items.toml"), items)
}

fn select_catalog(fixture: &Fixture, name: &str) -> io::Result<()> {
    fixture.write(
        "generation.toml",
        &format!("name = 'fixture'\nprotocol = 'example'\ncatalog = '{name}'\n"),
    )
}

#[test]
fn the_selected_catalog_replaces_the_content_folder() -> io::Result<()> {
    let fixture = Fixture::new()?;
    add_catalog(&fixture, "other-source", &one_item_catalog("chosen"))?;
    select_catalog(&fixture, "other-source")?;

    let generation = load_fixture(fixture.path()).expect("selected catalog");

    assert!(generation.items().get("chosen").is_some());
    Ok(())
}

#[test]
fn without_a_catalog_the_content_folder_is_read() -> io::Result<()> {
    let fixture = Fixture::new()?;
    add_catalog(&fixture, "other-source", &one_item_catalog("chosen"))?;
    fixture.write("content/items.toml", &one_item_catalog("plain"))?;

    let generation = load_fixture(fixture.path()).expect("content folder");

    assert!(generation.items().get("plain").is_some());
    assert!(generation.items().get("chosen").is_none());
    Ok(())
}

#[test]
fn the_other_catalog_is_never_read() -> io::Result<()> {
    let fixture = Fixture::new()?;
    add_catalog(&fixture, "chosen", &one_item_catalog("chosen"))?;
    add_catalog(&fixture, "broken", "not a catalog")?;
    fixture.write("content/items.toml", "not a catalog")?;
    select_catalog(&fixture, "chosen")?;

    load_fixture(fixture.path()).expect("only the chosen catalog is read");

    Ok(())
}

#[test]
fn an_unknown_catalog_names_the_available_ones() -> io::Result<()> {
    let fixture = Fixture::new()?;
    add_catalog(&fixture, "second", &one_item_catalog("b"))?;
    add_catalog(&fixture, "first", &one_item_catalog("a"))?;
    select_catalog(&fixture, "missing")?;

    let error = load_fixture(fixture.path()).expect_err("unknown catalog");

    let path = content::diagnostic_path(&fixture.path().join("generation.toml"));
    assert_eq!(
        error.to_string(),
        format!("{path}:3: unknown catalog \"missing\"; available: first, second")
    );
    Ok(())
}

#[test]
fn only_selectable_catalogs_are_offered() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fs::create_dir_all(fixture.path().join("content/catalogs/.hidden"))?;
    fs::create_dir_all(fixture.path().join("content/catalogs/two words"))?;
    fs::create_dir_all(fixture.path().join("content/catalogs/empty"))?;
    for folder in [".hidden", "two words"] {
        add_catalog(&fixture, folder, &one_item_catalog("unreachable"))?;
    }
    select_catalog(&fixture, "missing")?;

    let error = load_fixture(fixture.path()).expect_err("unknown catalog").to_string();

    assert!(error.ends_with("available: none"), "{error}");
    Ok(())
}

#[test]
fn a_catalog_name_cannot_leave_the_catalog_folder() -> io::Result<()> {
    let fixture = Fixture::new()?;
    select_catalog(&fixture, "..")?;

    let error = load_fixture(fixture.path())
        .expect_err("path as a catalog name")
        .to_string();

    assert!(
        error.contains("generation.toml:3:")
            && error.contains("invalid catalog name")
            && error.contains("ASCII letter"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_chosen_catalog_without_its_item_file_is_blamed_on_the_selector() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fs::create_dir_all(fixture.path().join("content/catalogs/empty"))?;
    select_catalog(&fixture, "empty")?;

    let error = load_fixture(fixture.path()).expect_err("empty catalog").to_string();

    assert!(
        error.contains("generation.toml:3:") && error.contains("\"empty\" has no items.toml"),
        "{error}"
    );
    Ok(())
}

#[test]
fn a_catalog_folder_that_cannot_be_read_is_not_reported_as_unknown() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/catalogs", "a file where the folder goes")?;
    select_catalog(&fixture, "any")?;

    let error = load_fixture(fixture.path())
        .expect_err("unreadable catalogs")
        .to_string();

    assert!(
        error.contains("generation.toml:3:") && error.contains("catalogs") && !error.contains("unknown catalog"),
        "{error}"
    );
    Ok(())
}

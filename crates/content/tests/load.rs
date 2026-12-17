use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use std::{fs, io};

use content::{load, load_for_server};
use game::{Cell, MapNumber};

const MAPS: &str =
    "step_milliseconds = 100\nview_cells = 15\nstart_tolerance_cells = 3\n[[map]]\nnumber = 0\nterrain = 'one.cells'\n";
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
";

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!(
            "mu-content-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&folder)?;
        let fixture = Self(folder);
        fs::create_dir_all(fixture.0.join("content/maps"))?;
        fixture.write("generation.toml", "name = 'fixture'\nprotocol = 'example'\n")?;
        fixture.write(
            "content/characters.toml",
            "per_account = 5\nname_pattern = '^[A-Za-z0-9]{3,10}$'\n",
        )?;
        fixture.write("content/maps.toml", MAPS)?;
        fixture.write("content/classes.toml", CLASSES)?;
        let row = format!("{}\n", "0".repeat(256));
        fixture.write("content/maps/one.cells", &format!("4{}{}", &row[1..], row.repeat(255)))?;
        Ok(fixture)
    }

    fn write(&self, file: &str, text: &str) -> io::Result<()> {
        fs::write(self.0.join(file), text)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn reads_a_generation_from_disk() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load(fixture.path()).unwrap();
    assert_eq!(generation.name, "fixture");
    assert_eq!(generation.protocol, "example");
    assert_eq!(generation.characters.per_account, 5);
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::from_millis(100));
    Ok(())
}

#[test]
fn names_file_and_line_of_a_wrong_value() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/characters.toml", "per_account = 5\nname_pattern = '['\n")?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(error.contains("characters.toml:2"), "{error}");
    assert!(error.contains("name_pattern"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_map_that_is_not_256_by_256() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/maps/one.cells", &format!("{}\n01\n", "0".repeat(256)))?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(error.contains("one.cells:2"), "{error}");
    assert!(error.contains("256"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_class_born_on_a_blocked_cell() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/classes.toml", &CLASSES.replace("x = 1, y = 1", "x = 0, y = 0"))?;
    let error = load(fixture.path()).unwrap_err().to_string();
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
    let generation = load_for_server(fixture.path(), &fixture.0.join("world.toml")).unwrap();
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::from_millis(42));
    assert_eq!(generation.classes[0].needs_a_character_of_level, None);
    assert_eq!(generation.classes[0].start_cell, Cell { x: 2, y: 3 });
    assert_eq!(
        load(fixture.path()).unwrap().classes[0].needs_a_character_of_level,
        Some(220)
    );
    Ok(())
}

#[test]
fn rejects_a_missing_server_settings_file() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("world.toml:1"), "{error}");
    Ok(())
}

#[test]
fn rejects_an_override_with_only_one_part_of_the_spawn() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "[[class]]\nkey = 'magic_gladiator'\nstart_map = 0\n")?;
    let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
        .unwrap_err()
        .to_string();
    assert!(error.contains("world.toml:3"), "{error}");
    assert!(error.contains("start_cell"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_duplicate_map_number() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write(
        "content/maps.toml",
        &format!("{MAPS}\n[[map]]\nnumber = 0\nterrain = 'one.cells'\n"),
    )?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(error.contains("maps.toml:9: duplicate map 0"), "{error}");
    Ok(())
}

#[test]
fn rejects_a_terrain_path_outside_the_maps_directory() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("content/maps.toml", &MAPS.replace("one.cells", "../one.cells"))?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(
        error.contains("maps.toml:6: terrain must be a .cells filename"),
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
        let error = load(fixture.path()).unwrap_err().to_string();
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
        let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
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
    let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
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
    let generation = load(fixture.path()).unwrap();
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
    let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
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
    let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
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
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(
        error.contains("classes.toml:9: health must be finite and positive"),
        "{error}"
    );
    Ok(())
}

#[test]
fn permits_immediate_movement_for_one_server() -> io::Result<()> {
    let fixture = Fixture::new()?;
    fixture.write("world.toml", "step_milliseconds = 0\n")?;
    let generation = load_for_server(fixture.path(), &fixture.0.join("world.toml")).unwrap();
    assert_eq!(generation.maps[&MapNumber(0)].step, Duration::ZERO);
    assert_eq!(generation.classes[0].needs_a_character_of_level, Some(220));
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
        let generation = load_for_server(fixture.path(), &fixture.0.join("world.toml")).unwrap();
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
        let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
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
        fixture.0.join("content/characters.toml"),
        b"per_account = 5\n\n# character names\nname_pattern = '\xff'\n",
    )?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(error.contains("characters.toml:4:"), "{error}");
    assert!(error.contains("UTF-8"), "{error}");
    Ok(())
}

#[test]
fn locates_invalid_utf8_in_terrain() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let mut cells = format!("{}\n", "0".repeat(256)).repeat(256).into_bytes();
    cells[6 * 257 + 10] = 0xff;
    fs::write(fixture.0.join("content/maps/one.cells"), cells)?;
    let error = load(fixture.path()).unwrap_err().to_string();
    assert!(error.contains("one.cells:7:"), "{error}");
    assert!(error.contains("UTF-8"), "{error}");
    Ok(())
}

#[test]
fn defaults_to_simultaneous_visibility_updates() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let generation = load(fixture.path()).unwrap();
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
    let base = load(fixture.path()).unwrap();
    let server = load_for_server(fixture.path(), &fixture.0.join("world.toml")).unwrap();
    assert_eq!(base.visibility_update, game::VisibilityUpdate::Sequential);
    assert_eq!(server.visibility_update, game::VisibilityUpdate::Simultaneous);

    fixture.write("world.toml", "step_milliseconds = 400\n")?;
    let server = load_for_server(fixture.path(), &fixture.0.join("world.toml")).unwrap();
    assert_eq!(server.visibility_update, game::VisibilityUpdate::Sequential);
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
        let error = load(fixture.path()).unwrap_err().to_string();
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
        let error = load_for_server(fixture.path(), &fixture.0.join("world.toml"))
            .unwrap_err()
            .to_string();
        assert!(error.contains("world.toml:2:"), "{error}");
        assert!(error.contains(reason), "{error}");
    }
    Ok(())
}

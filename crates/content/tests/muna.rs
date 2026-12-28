mod support;

use std::fs;
use std::path::Path;

use content::{MunaSettings, ServerContent, load_for_world};
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const EXAMPLE: &str = include_str!("../../../config/muna.example.toml");

type Loaded = Result<ServerContent, Box<dyn std::error::Error>>;

fn load(settings: &str) -> Loaded {
    let root = TestDirectory::new()?;
    let path = root.path().join("world.toml");
    fs::write(&path, settings)?;
    let folder = Path::new(SEASON);
    Ok(load_for_world(folder, "repack-1.02i", Some(&path), None)?)
}

fn muna(settings: &str) -> Result<MunaSettings, Box<dyn std::error::Error>> {
    Ok(load(settings)?.muna.ok_or("no [muna] section was read")?)
}

fn with_modules(list: &str) -> String {
    EXAMPLE.replacen("modules = []", &format!("modules = {list}"), 1)
}

fn names(settings: &MunaSettings) -> Vec<&str> {
    settings.modules.iter().map(|module| module.name.as_str()).collect()
}

fn line_of(settings: &str, start: &str) -> Option<usize> {
    let found = settings.lines().position(|line| line.starts_with(start));
    found.map(|line| line + 1)
}

#[test]
fn muna_only_loads_in_selected_worlds() {
    assert!(load("step_milliseconds = 400\n").expect("no section").muna.is_none());
    let empty = muna(EXAMPLE).expect("the example");
    assert!(empty.modules.is_empty());
    assert_eq!(empty.api, 1);
}

#[test]
fn the_example_limits_are_read_as_written() {
    let limits = muna(EXAMPLE).expect("the example").limits;
    let read = [
        limits.modules.get(),
        limits.source_bytes.get(),
        limits.memory_bytes.get(),
        limits.additions_per_class.get(),
    ];
    assert_eq!(read, [8, 65_536, 4_194_304, 64]);
    assert_eq!(limits.timeout_ms.get(), 500);
}

#[test]
fn modules_keep_the_declared_order_and_lines() {
    let text = with_modules("[\n    \"welcome\",\n    \"festival\",\n]");
    let selected = muna(&text).expect("two modules");
    assert_eq!(names(&selected), ["welcome", "festival"]);
    let lines: Vec<_> = selected.modules.iter().map(|module| module.line).collect();
    let first = line_of(&text, "    \"welcome\"").expect("welcome line");
    assert_eq!(lines, [first, first + 1]);
    assert_eq!(Some(selected.api_line), line_of(&text, "api = 1"));
    assert!(selected.file.ends_with("world.toml"));
}

#[test]
fn muna_rejects_invalid_module_settings() {
    let cases = [
        (with_modules("[\"welcome\", \"welcome\"]"), "duplicate module"),
        (with_modules("[\"scripts/welcome\"]"), "module name"),
        (with_modules("[\"welcome.luau\"]"), "module name"),
        (with_modules("[\"..\"]"), "module name"),
        (with_modules("[\"\"]"), "module name"),
        (with_modules("[]\nextra = true"), "extra"),
        (EXAMPLE.replacen("modules = []", "", 1), "modules"),
        (EXAMPLE.replacen("api = 1", "", 1), "api"),
        (EXAMPLE.replacen("timeout_ms = 500", "", 1), "timeout_ms"),
        (
            EXAMPLE.split("[muna.limits]").next().unwrap_or_default().to_owned(),
            "limits",
        ),
        (
            EXAMPLE.replacen("additions_per_class = 64", "additions_per_class = 0", 1),
            "nonzero",
        ),
        (
            with_modules("[\"a\", \"b\"]").replacen("modules = 8", "modules = 1", 1),
            "muna.limits.modules",
        ),
    ];
    for (settings, expected) in cases {
        let error = load(&settings).expect_err(expected).to_string();
        assert!(error.contains(expected), "{expected}: {error}");
        assert!(error.contains("world.toml:"), "{expected}: {error}");
    }
}

#[test]
fn a_rejected_module_name_points_at_its_line() {
    let text = with_modules("[\n    \"welcome\",\n    \"../x\",\n]");
    let error = load(&text).expect_err("a path").to_string();
    let line = line_of(&text, "    \"../x\"").expect("path line");
    assert!(error.contains(&format!("world.toml:{line}:")), "{error}");
}

#[test]
fn exactly_the_module_limit_is_accepted() {
    let text = with_modules("[\"a\", \"b\"]").replacen("modules = 8", "modules = 2", 1);
    assert_eq!(names(&muna(&text).expect("two modules")), ["a", "b"]);
}

#[test]
fn names_that_differ_only_in_case_are_one_module() {
    let text = with_modules("[\n    \"welcome\",\n    \"Welcome\",\n]");
    let error = load(&text).expect_err("one file on some systems").to_string();
    let first = line_of(&text, "    \"welcome\"").expect("first line");
    for detail in [format!("world.toml:{}:", first + 1), format!("world.toml:{first}")] {
        assert!(error.contains(&detail), "{error}");
    }
}

#[test]
fn too_many_modules_points_at_the_first_one_past_the_limit() {
    let text = with_modules("[\n    \"a\",\n    \"b\",\n    \"c\",\n]").replacen("modules = 8", "modules = 1", 1);
    let root = TestDirectory::new().expect("a settings directory");
    let path = root.path().join("world.toml");
    fs::write(&path, &text).expect("the world settings");
    let error = load_for_world(Path::new(SEASON), "repack-1.02i", Some(&path), None)
        .expect_err("three modules")
        .to_string();
    let line = line_of(&text, "    \"b\"").expect("second line");
    assert_eq!(
        error,
        format!(
            "{}:{line}: muna.modules has more than muna.limits.modules (1)",
            path.display()
        )
    );
}

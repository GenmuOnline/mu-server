use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use content::{ClassData, Generation, MunaLimits, MunaModule, MunaSettings, load_for_world};

use super::prepare;

const FESTIVAL: &str = "MUna.on_starter(function(kit, items) kit:add(items.box_of_luck, { count = 2 }) end)";

fn season_one() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1")
}

fn base() -> Generation {
    let server = load_for_world(&season_one(), "repack-1.02i", None, None).expect("season 1");
    server.generation
}

fn not_zero(value: usize) -> NonZeroUsize {
    NonZeroUsize::new(value).expect("a positive limit")
}

fn settings(modules: &[&str]) -> MunaSettings {
    MunaSettings {
        api: 1,
        modules: modules
            .iter()
            .zip(3..)
            .map(|(&name, line)| MunaModule {
                name: name.into(),
                line,
            })
            .collect(),
        limits: MunaLimits {
            modules: not_zero(8),
            source_bytes: not_zero(65_536),
            memory_bytes: not_zero(4_194_304),
            timeout_ms: NonZeroU64::new(2_000).expect("a positive limit"),
            additions_per_class: not_zero(64),
        },
        file: PathBuf::from("world-settings.toml"),
        api_line: 2,
    }
}

/// A generation folder that holds nothing but the modules of one test.
struct Modules(PathBuf);

impl Modules {
    fn new(sources: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("mu-world-muna-{}-{number}", std::process::id()));
        std::fs::create_dir_all(folder.join("scripts")).expect("create the scripts folder");
        for (name, source) in sources {
            std::fs::write(folder.join(format!("scripts/{name}.luau")), source).expect("write a module");
        }
        Self(folder)
    }

    fn prepare(&self, settings: &MunaSettings) -> Result<Vec<ClassData>, String> {
        prepare(&self.0, &base(), settings)
    }
}

impl Drop for Modules {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(source: &str) -> Result<Vec<ClassData>, String> {
    Modules::new(&[("welcome", source)]).prepare(&settings(&["welcome"]))
}

fn rejected(source: &str) -> String {
    run(source).expect_err(source)
}

fn kit<'a>(classes: &'a [ClassData], name: &str) -> Vec<(u8, &'a str, u8)> {
    let class = classes.iter().find(|class| class.key.0 == name).expect(name);
    class
        .starter_items
        .iter()
        .map(|(&slot, item)| (slot, item.definition.0.as_str(), item.durability))
        .collect()
}

fn slots(classes: &[ClassData], name: &str, item: &str) -> Vec<u8> {
    let found = kit(classes, name).into_iter().filter(|entry| entry.1 == item);
    found.map(|entry| entry.0).collect()
}

#[test]
fn muna_uses_the_generation_types() {
    let prepared = prepare(&season_one(), &base(), &settings(&["welcome"])).expect("the bundled module");
    let lord = kit(&prepared, "dark_lord");
    let worn: Vec<_> = lord.iter().map(|entry| (entry.0, entry.1)).collect();
    assert_eq!(
        worn,
        [
            (0, "short_sword"),
            (1, "small_shield"),
            (12, "ring_of_warrior_40"),
            (13, "ring_of_warrior_80")
        ]
    );
    assert_eq!([lord[2].2, lord[3].2], [31, 32]);
    let normal = base().classes;
    for class in normal.iter().filter(|class| class.key.0 != "dark_lord") {
        assert_eq!(kit(&prepared, &class.key.0), kit(&normal, &class.key.0));
    }
}

#[test]
fn a_world_without_modules_keeps_the_base_kits() {
    let prepared = prepare(&season_one(), &base(), &settings(&[])).expect("no modules");
    for class in &base().classes {
        assert_eq!(kit(&prepared, &class.key.0), kit(&base().classes, &class.key.0));
    }
}

#[test]
fn muna_copies_each_request_in_module_order() {
    let rings = include_str!("../../../../generations/season-1/scripts/welcome.luau");
    let modules = Modules::new(&[("welcome", rings), ("festival", FESTIVAL)]);
    let prepared = modules
        .prepare(&settings(&["welcome", "festival"]))
        .expect("two modules");
    assert_eq!(slots(&prepared, "dark_lord", "box_of_luck"), [14, 15]);
    for class in prepared.iter().filter(|class| class.key.0 != "dark_lord") {
        assert_eq!(slots(&prepared, &class.key.0, "box_of_luck"), [12, 13]);
    }
}

#[test]
fn a_module_reads_the_game_and_cannot_change_an_addition_afterwards() {
    let source = "MUna.on_starter(function(kit, items, classes)
        if kit.class ~= classes.dark_lord then return end
        assert(kit.class.key == classes.dark_lord.key)
        assert(kit.class ~= classes.fairy_elf)
        assert(items.kris:required_strength(3) == 35)
        assert(items.ring_of_warrior_80.durability == 32)
        local options = { luck = 1 }
        kit:add(items.kris, { level = 3, durability = 9, options = options })
        options.luck = 0
    end)";
    let prepared = run(source).expect("the queries hold");
    let lord = prepared
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .expect("dark lord");
    let kris = &lord.starter_items[&12];
    assert_eq!(
        (kris.definition.0.as_str(), kris.level, kris.durability),
        ("kris", 3, 9)
    );
    assert_eq!(kris.options.values().copied().collect::<Vec<_>>(), [1]);
}

#[test]
fn muna_exposes_only_starter_capabilities() {
    for source in [
        "MUna.on_starter(function(kit) local _ = kit.player end)",
        "MUna.on_win(function() end)",
        "MUna.on_starter(function(kit) kit:add({ key = 'kris' }) end)",
        "MUna.on_starter(function() local _ = os.time() end)",
        "MUna.on_starter(function() local _ = io.open('x') end)",
        "local _ = require('socket') MUna.on_starter(function() end)",
    ] {
        rejected(source);
    }
}

#[test]
fn muna_reports_the_offending_call() {
    let cases = [
        ("kit:add(items.kriss)", "did you mean items.kris"),
        ("local _ = classes.dark_lrod", "did you mean classes.dark_lord"),
        ("kit:add(items.kris, { count = '2' })", "count"),
        ("kit:add(items.kris, { count = 1.5 })", "count"),
        ("kit:add(items.kris, { count = 0 })", "count"),
        ("kit:add(items.kris, { count = 256 })", "count"),
        ("kit:add(items.kris, { levle = 1 })", "levle"),
        ("kit:add(items.kris, { level = 16 })", "upgrade level"),
    ];
    for (call, cause) in cases {
        let error = rejected(&format!("MUna.on_starter(function(kit, items, classes)\n{call}\nend)"));
        assert!(error.contains(cause), "{call}: {error}");
        assert!(error.contains("welcome.luau:2"), "{call}: {error}");
        assert!(error.contains("dark_"), "{call}: {error}");
    }
}

#[test]
fn a_missing_or_escaping_module_names_its_declaration() {
    let modules = Modules::new(&[]);
    let error = modules.prepare(&settings(&["welcome"])).expect_err("no file");
    for detail in ["world-settings.toml:3:", "\"welcome\"", "No such file"] {
        assert!(error.contains(detail), "{error}");
    }
    assert!(!error.contains("source_bytes"), "no budget was exhausted: {error}");
}

#[cfg(unix)]
#[test]
fn a_module_linked_from_outside_the_scripts_folder_is_refused() {
    let modules = Modules::new(&[]);
    let outside = modules.0.join("outside.luau");
    std::fs::write(&outside, FESTIVAL).expect("write");
    std::os::unix::fs::symlink(outside, modules.0.join("scripts/welcome.luau")).expect("link");
    let error = modules.prepare(&settings(&["welcome"])).expect_err("a link");
    assert!(error.contains("must be inside"), "{error}");
}

#[test]
fn the_source_budget_covers_all_modules_together() {
    let modules = Modules::new(&[("welcome", FESTIVAL), ("festival", FESTIVAL)]);
    let mut limited = settings(&["welcome", "festival"]);
    limited.limits.source_bytes = not_zero(FESTIVAL.len() * 2);
    modules.prepare(&limited).expect("exactly the budget");
    limited.limits.source_bytes = not_zero(FESTIVAL.len() * 2 - 1);
    let error = modules.prepare(&limited).expect_err("one byte over");
    assert!(
        error.contains("muna.limits.source_bytes") && error.contains("\"festival\""),
        "{error}"
    );
}

#[test]
fn the_copy_limit_covers_all_modules_together() {
    let modules = Modules::new(&[("welcome", FESTIVAL), ("festival", FESTIVAL)]);
    let mut limited = settings(&["welcome", "festival"]);
    limited.limits.additions_per_class = not_zero(4);
    modules.prepare(&limited).expect("exactly the limit");
    limited.limits.additions_per_class = not_zero(3);
    let error = modules.prepare(&limited).expect_err("one copy over");
    for detail in ["muna.limits.additions_per_class", "festival.luau:1", "dark_"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_module_that_never_ends_is_stopped_at_the_preparation_deadline() {
    let modules = Modules::new(&[("welcome", "MUna.on_starter(function() while true do end end)")]);
    let mut limited = settings(&["welcome"]);
    limited.limits.timeout_ms = NonZeroU64::new(100).expect("positive");
    let error = modules.prepare(&limited).expect_err("an endless module");
    assert!(error.contains("muna.limits.timeout_ms"), "{error}");
}

#[test]
fn a_module_that_outgrows_its_memory_is_stopped() {
    let source = "local t = {} MUna.on_starter(function() local s = 'x' for i = 1, 40 do s = s .. s end end)";
    let error = rejected(source);
    assert!(error.contains("muna.limits.memory_bytes"), "{error}");
}

#[test]
fn an_unknown_api_version_is_refused_at_its_line() {
    let mut old = settings(&[]);
    old.api = 2;
    let error = prepare(&season_one(), &base(), &old).expect_err("another contract");
    assert!(
        error.contains("world-settings.toml:2:") && error.contains("muna.api is 2"),
        "{error}"
    );
}

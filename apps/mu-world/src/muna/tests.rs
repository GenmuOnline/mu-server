use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use content::{ClassData, Generation, MunaLimits, MunaModule, MunaSettings, load_for_world};
use game::items::OptionKind;

use super::{ModuleProblem, MunaError};
use crate::luau_module::SourceError;

fn prepare(folder: &Path, base: &Generation, settings: &MunaSettings) -> Result<Vec<ClassData>, String> {
    let classes = super::prepare(folder, base, settings).and_then(super::Prepared::in_time);
    classes.map_err(|error| error.to_string())
}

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
    let prepared = run("local used = false
        MUna.on_starter(function(kit, items, classes)
            assert(not used)
            used = true
            if kit.class == classes.dark_lord then
                kit:add(items.ring_of_warrior_40)
                kit:add(items.ring_of_warrior_80)
            end
        end)")
    .expect("every class starts with a clean state");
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
        let after = prepared
            .iter()
            .find(|other| other.key == class.key)
            .expect("same classes");
        assert_eq!(after.starter_items, class.starter_items, "{}", class.key.0);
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
    assert_eq!(kris.options, BTreeMap::from([(OptionKind::Luck, 1)]));
}

fn rejected_call(call: &str) -> String {
    rejected(&format!("MUna.on_starter(function(kit, items, classes)\n{call}\nend)"))
}

#[test]
fn muna_exposes_only_starter_capabilities() {
    for (call, cause) in [
        ("local _ = kit.player", "unknown kit.player"),
        ("kit:add({ key = 'kris' })", "borrowed item"),
        ("local _ = os.time()", "index nil with 'time'"),
        ("local _ = io.open('x')", "index nil with 'open'"),
        ("local _ = require('socket')", "call a nil value"),
        ("kit.class = nil", "readonly table"),
        ("items.kris = nil", "readonly table"),
        ("classes.dark_lord = nil", "readonly table"),
    ] {
        let error = rejected_call(call);
        assert!(error.contains(cause), "{call}: {error}");
    }
    let error = rejected("MUna.on_win(function() end)");
    assert!(error.contains("call a nil value"), "{error}");
}

#[test]
fn muna_reports_the_offending_call() {
    let cases = [
        ("kit:add(items.kriss)", "did you mean items.kris"),
        ("local _ = classes.dark_lrod", "did you mean classes.dark_lord"),
        ("kit.add({}, items.kris)", "invalid kit:add call"),
        ("kit:add('kris')", "borrowed item"),
        ("kit:add(classes.dark_lord)", "definition of this generation"),
        ("kit:add(items.kris, { count = '2' })", "count"),
        ("kit:add(items.kris, { count = 1.5 })", "count"),
        ("kit:add(items.kris, { count = 0 })", "count"),
        ("kit:add(items.kris, { count = 256 })", "count"),
        ("kit:add(items.kris, { count = 1/0 })", "count"),
        ("kit:add(items.kris, { count = 0/0 })", "count"),
        ("kit:add(items.kris, {}, 1)", "invalid kit:add call"),
        ("kit:add(items.kris, { levle = 1 })", "levle"),
        ("kit:add(items.kris, items)", "plain settings table"),
        ("local t = {} t.level = t kit:add(items.kris, t)", "level"),
        ("kit:add(items.kris, { level = 16 })", "upgrade level"),
    ];
    for (call, cause) in cases {
        let error = rejected_call(call);
        assert!(error.contains(cause), "{call}: {error}");
        assert!(error.contains("welcome.luau:2"), "{call}: {error}");
        // A refused upgrade level comes from the catalog, which names the class its own way.
        let named = ["class dark_wizard", "dark_wizard starter item kris"];
        assert!(named.iter().any(|class| error.contains(class)), "{call}: {error}");
    }
}

#[test]
fn a_modules_own_message_never_names_a_limit() {
    for source in [
        "MUna.on_starter(function() error('not enough memory') end)",
        "error('time limit exceeded')",
        "MUna.on_starter(function() error('starter copy limit exceeded') end)",
    ] {
        let error = rejected(source);
        assert!(!error.contains("muna.limits"), "{error}");
    }
}

fn typed_problem(modules: &Modules, settings: &MunaSettings) -> ModuleProblem {
    let error = super::prepare(&modules.0, &base(), settings).expect_err("a rejected module");
    match error {
        MunaError::Module { problem, .. } => *problem,
        other => panic!("not about a module: {other}"),
    }
}

#[test]
fn a_missing_or_escaping_module_names_its_declaration() {
    let modules = Modules::new(&[]);
    let chosen = settings(&["welcome"]);
    let missing = typed_problem(&modules, &chosen);
    assert!(
        matches!(&missing, ModuleProblem::Source { source: SourceError::Io(error), .. }
            if error.kind() == std::io::ErrorKind::NotFound),
        "{missing}"
    );
    let error = modules.prepare(&chosen).expect_err("no file");
    let path = content::diagnostic_path(&modules.0.join("scripts").join("welcome.luau"));
    for detail in ["world-settings.toml:3:", "\"welcome\"", &path] {
        assert!(error.contains(detail), "{error}");
    }
    assert!(!error.contains("source_bytes"), "no budget was exhausted: {error}");
}

#[cfg(unix)]
#[test]
fn a_missing_or_escaping_module_that_is_a_link_is_refused() {
    let modules = Modules::new(&[]);
    let outside = modules.0.join("outside.luau");
    std::fs::write(&outside, FESTIVAL).expect("write");
    std::os::unix::fs::symlink(outside, modules.0.join("scripts/welcome.luau")).expect("link");
    let error = modules.prepare(&settings(&["welcome"])).expect_err("a link");
    for detail in ["world-settings.toml:3:", "\"welcome\"", "must be inside"] {
        assert!(error.contains(detail), "{error}");
    }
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
fn a_source_past_what_is_left_of_the_budget_is_not_decoded() {
    let modules = Modules::new(&[("welcome", FESTIVAL)]);
    let mut binary = vec![b' '; 4];
    binary.push(0xff);
    std::fs::write(modules.0.join("scripts/festival.luau"), binary).expect("write");
    let mut limited = settings(&["welcome", "festival"]);
    limited.limits.source_bytes = not_zero(FESTIVAL.len());
    let problem = typed_problem(&modules, &limited);
    assert!(matches!(problem, ModuleProblem::OverBudget { .. }), "{problem}");
}

#[cfg(unix)]
#[test]
fn two_names_for_one_file_are_refused_with_both_declarations() {
    let modules = Modules::new(&[("welcome", FESTIVAL)]);
    let link = modules.0.join("scripts/festival.luau");
    std::os::unix::fs::symlink(modules.0.join("scripts/welcome.luau"), link).expect("link");
    let error = modules
        .prepare(&settings(&["welcome", "festival"]))
        .expect_err("one file");
    for detail in [
        "world-settings.toml:4:",
        "\"festival\"",
        "\"welcome\"",
        "world-settings.toml:3",
    ] {
        assert!(error.contains(detail), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn a_hard_linked_module_is_refused_before_it_is_read_again() {
    let modules = Modules::new(&[("welcome", FESTIVAL)]);
    let link = modules.0.join("scripts/festival.luau");
    std::fs::hard_link(modules.0.join("scripts/welcome.luau"), link).expect("link");
    let mut limited = settings(&["welcome", "festival"]);
    // Nothing is left for a second read, so reading first would report the budget.
    limited.limits.source_bytes = not_zero(FESTIVAL.len());
    let error = modules.prepare(&limited).expect_err("one file");
    for detail in ["is the same file", "world-settings.toml:4:", "world-settings.toml:3"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn the_host_checks_count_against_the_preparation_deadline() {
    let modules = Modules::new(&[("welcome", FESTIVAL)]);
    let mut limited = settings(&["welcome"]);
    limited.limits.timeout_ms = NonZeroU64::new(60_000).expect("positive");
    let limit = Duration::from_secs(60);
    let before = Instant::now();
    let mut prepared = super::prepare(&modules.0, &base(), &limited).expect("in time");
    let after = Instant::now();
    let deadline = prepared.deadline.as_mut().expect("modules ran under a deadline");
    assert!((before + limit..=after + limit).contains(&deadline.at));
    // Expires the deadline as slow host checks would, without waiting for it.
    deadline.at = Instant::now();
    let error = prepared.in_time().expect_err("the checks ended late").to_string();
    assert!(error.contains("world-settings.toml: time limit exceeded"), "{error}");
    assert!(error.contains("muna.limits.timeout_ms = 60000"), "{error}");
}

#[test]
fn the_copy_limit_covers_all_modules_together() {
    let modules = Modules::new(&[("welcome", FESTIVAL), ("festival", FESTIVAL)]);
    let mut limited = settings(&["welcome", "festival"]);
    limited.limits.additions_per_class = not_zero(4);
    modules.prepare(&limited).expect("exactly the limit");
    limited.limits.additions_per_class = not_zero(3);
    let error = modules.prepare(&limited).expect_err("one copy over");
    for detail in [
        "muna.limits.additions_per_class",
        "festival.luau:1",
        "class dark_wizard",
    ] {
        assert!(error.contains(detail), "{error}");
    }
    // The limit comes before the library's text, which ends in a traceback.
    assert!(
        error.find("muna.limits") < error.find("starter copy limit exceeded"),
        "{error}"
    );
}

#[test]
fn a_module_that_never_ends_is_stopped_at_the_preparation_deadline() {
    let modules = Modules::new(&[("welcome", "MUna.on_starter(function() while true do end end)")]);
    let mut limited = settings(&["welcome"]);
    limited.limits.timeout_ms = NonZeroU64::new(100).expect("positive");
    let (finished, result) = mpsc::channel();
    // The test must be able to time out even if preparation never returns.
    std::thread::spawn(move || finished.send(modules.prepare(&limited)));
    let error = result
        .recv_timeout(Duration::from_secs(10))
        .expect("preparation must finish within the outer timeout")
        .expect_err("an endless module");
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

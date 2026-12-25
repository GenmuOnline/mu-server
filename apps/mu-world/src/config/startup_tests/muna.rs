use super::{Config, Scratch, example_config};

const SETTINGS: &str = include_str!("../../../../../config/muna.example.toml");

/// A copy of the generation with one module, selected by the world's settings.
fn world_with(name: &str, module: &str, settings: &str) -> (Scratch, Config) {
    let scratch = Scratch::with_scripts(name);
    scratch.write("scripts/welcome.luau", module);
    scratch.write("world-settings.toml", settings);
    let mut config = example_config();
    config.world.generation = scratch.0.clone();
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    (scratch, config)
}

fn selecting_welcome() -> String {
    // None of these tests is about the time limit, so a loaded machine must not reach it.
    let settings = SETTINGS.replace("timeout_ms = 500", "timeout_ms = 30000");
    assert_ne!(settings, SETTINGS);
    settings.replace("modules = []", "modules = [\"welcome\"]")
}

fn lord_items(config: &Config) -> Vec<(u8, String)> {
    let generation = config.load_generation().expect("a valid world");
    let lord = generation.classes.iter().find(|class| class.key.0 == "dark_lord");
    let items = lord.expect("dark lord").starter_items.iter();
    items.map(|(&slot, item)| (slot, item.definition.0.clone())).collect()
}

#[test]
fn a_world_that_selects_a_module_prepares_its_additions() {
    let module = "MUna.on_starter(function(kit, items) kit:add(items.box_of_luck) end)";
    let (_scratch, config) = world_with("muna-selected", module, &selecting_welcome());
    assert!(lord_items(&config).contains(&(12, "box_of_luck".to_owned())));
}

#[test]
fn a_world_without_selected_modules_never_reads_them() {
    for (name, settings) in [("muna-empty", SETTINGS), ("muna-absent", "")] {
        let (_scratch, config) = world_with(name, "this is not Luau", settings);
        assert!(!lord_items(&config).iter().any(|(_, item)| item == "box_of_luck"));
    }
}

#[test]
fn an_unknown_muna_api_keeps_the_world_closed() {
    let settings = SETTINGS.replace("api = 1", "api = 2");
    let (_scratch, config) = world_with("muna-api", "", &settings);
    let error = config.load_generation().expect_err("another contract").to_string();
    let line = 1 + settings.lines().position(|line| line == "api = 2").expect("line");
    for detail in ["\"Main\"", &format!("world-settings.toml:{line}:"), "muna.api is 2"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_module_that_equips_what_creation_cannot_show_keeps_the_world_closed() {
    let module = "MUna.on_starter(function(kit, items, classes)
        if kit.class == classes.dark_lord then kit:add(items.dark_raven, { slot = 1 }) end
    end)";
    let settings = format!(
        "[[class]]\nkey = 'dark_lord'\nstarter_items = []\n{}",
        selecting_welcome()
    );
    let (_scratch, config) = world_with("muna-raven", module, &settings);
    let error = config.load_generation().expect_err("an equipped Raven").to_string();
    for detail in ["world \"Main\"", "dark_lord", "13:5", "slot 1", "welcome.luau:2"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_misspelled_item_names_the_world_module_class_line_and_suggestion() {
    let module = "MUna.on_starter(function(kit, items)
        kit:add(items.kriss)
    end)";
    let (_scratch, config) = world_with("muna-kriss", module, &selecting_welcome());
    let error = config.load_generation().expect_err("no such item").to_string();
    for detail in [
        "\"Main\"",
        "module \"welcome\"",
        "class dark_wizard",
        "welcome.luau:2",
        "did you mean items.kris",
    ] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_selected_module_without_a_file_names_its_declaration_and_source() {
    let settings = selecting_welcome().replace("\"welcome\"", "\"absent\"");
    let (scratch, config) = world_with("muna-no-file", "", &settings);
    let error = config
        .load_generation()
        .expect_err("there is no such module")
        .to_string();
    let source = content::diagnostic_path(&scratch.0.join("scripts/absent.luau"));
    assert!(
        error.contains("muna.modules: module \"absent\"") && error.contains(&source),
        "{error}"
    );
}

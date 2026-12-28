use protocol::TextEncoding;

use super::{Config, Scratch, example_config, load, within_outer_timeout, without_obfuscation};

/// A world with its own `/move` module and the modes the test asks for.
fn world_with_filter(name: &str, source: &str, travel: bool, staff: bool) -> (Scratch, Config) {
    let scratch = Scratch::with_scripts(name);
    scratch.write("scripts/move.luau", source);
    scratch.write("roles.toml", "[game_master]\nmay = ['player.move']");
    let mut config = example_config();
    config.world.generation = scratch.0.clone();
    let movement = config.commands.movement.as_mut().expect("the example enables /move");
    movement.module = scratch.0.join("scripts/move.luau");
    movement.aliases = None;
    movement.execution_milliseconds = 2_000.try_into().unwrap();
    movement.travel.enabled = travel;
    movement.travel.arrivals.clear();
    movement.staff.enabled = staff;
    movement.staff.roles = Some(scratch.0.join("roles.toml"));
    (scratch, config)
}

fn startup_error(config: &Config) -> Option<String> {
    let generation = config.load_generation().expect("valid generation");
    crate::session::GameServices::prepare_rules(config, &generation).err()
}

fn filter(body: &str) -> String {
    format!("MUna.on_command('move', function(player, command)\n{body}\nend)")
}

#[test]
fn a_filter_that_fails_only_for_travel_keeps_a_world_with_travel_closed() {
    let source = filter("if not command.target then error('no travel today') end return command:allow()");
    let (_scratch, config) = world_with_filter("move-travel-fails", &source, true, true);
    let error = startup_error(&config).expect("the travel sample fails");
    for detail in ["no travel today", "move.luau:", "travel move", "dark_wizard"] {
        assert!(error.contains(detail), "{error}");
    }
    let (_scratch, config) = world_with_filter("move-travel-off", &source, false, true);
    assert_eq!(startup_error(&config), None);
}

#[test]
fn a_filter_that_fails_only_for_staff_keeps_a_world_with_staff_moves_closed() {
    let source = filter("if command.target then error('no staff today') end return command:allow()");
    let (_scratch, config) = world_with_filter("move-staff-fails", &source, true, true);
    let error = startup_error(&config).expect("the staff sample fails");
    assert!(
        error.contains("no staff today") && error.contains("staff move"),
        "{error}"
    );
    let (_scratch, config) = world_with_filter("move-staff-off", &source, true, false);
    assert_eq!(startup_error(&config), None);
}

#[test]
fn a_filter_that_denies_the_startup_samples_is_valid() {
    let source = filter("return command:deny('closed')");
    let (_scratch, config) = world_with_filter("move-denies", &source, true, true);
    assert_eq!(startup_error(&config), None);
}

#[test]
fn the_startup_sample_is_a_new_character_going_to_the_first_arrival_by_key() {
    let source = filter(
        "assert(player.level == 1 and player.zen == 0 and player.class.key == 'dark_wizard')
        assert(command.destination.map == 'lorencia')
        assert(command.destination.x == 130 and command.destination.y == 116)
        local staff_sample = command.target ~= nil
        assert(player.gm_active == staff_sample)
        assert(player:has_permission('player.move') == staff_sample)
        return command:allow()",
    );
    let (_scratch, mut config) = world_with_filter("move-sample", &source, true, true);
    let movement = config.commands.movement.as_mut().unwrap();
    movement.travel.arrivals =
        toml::from_str("noria = { x = 175, y = 112 }\nlorencia = { x = 130, y = 116 }").expect("two arrivals");
    assert_eq!(startup_error(&config), None);
}

#[test]
fn a_filter_that_never_ends_names_the_time_limit() {
    let source = filter("while true do end");
    let (_scratch, mut config) = world_with_filter("move-loops", &source, true, false);
    let movement = config.commands.movement.as_mut().unwrap();
    movement.execution_milliseconds = 100.try_into().unwrap();
    let error = within_outer_timeout(move || startup_error(&config)).expect("the sample never ends");
    assert!(error.contains("commands.move.execution_milliseconds = 100"), "{error}");
}

#[test]
fn the_builtin_commands_cannot_be_move_aliases_in_the_module() {
    for alias in ["vault", "VaUlT", "wh", "WH", "hide", "HIDE", "unhide", "UNHIDE"] {
        let source =
            format!("MUna.on_command('move', {{aliases = {{'{alias}'}}}}, function(_, c) return c:allow() end)");
        let (_scratch, config) = world_with_filter(&format!("move-alias-{alias}-module"), &source, true, false);
        let error = startup_error(&config).expect(alias);
        let reserved = format!("reserved {}", alias.to_ascii_lowercase());
        assert!(error.contains(&reserved) && error.contains("move.luau/move"), "{error}");
    }
}

#[test]
fn the_builtin_commands_cannot_be_move_aliases_in_the_world_file() {
    let source = filter("return command:allow()");
    for alias in ["vault", "VaUlT", "wh", "WH", "hide", "HIDE", "unhide", "UNHIDE"] {
        let (_scratch, mut config) = world_with_filter(&format!("move-alias-{alias}-toml"), &source, true, false);
        config.commands.movement.as_mut().unwrap().aliases = Some(vec![alias.to_owned()]);
        let error = startup_error(&config).expect(alias);
        let reserved = format!("reserved {}", alias.to_ascii_lowercase());
        assert!(error.contains(&reserved) && error.contains("world/move"), "{error}");
    }
}

#[test]
fn a_script_message_is_not_blamed_on_a_budget() {
    for message in ["time limit exceeded", "not enough memory"] {
        let source = filter(&format!("error('{message}') return command:allow()"));
        let (_scratch, config) = world_with_filter(&format!("move-says-{}", &message[..3]), &source, true, false);
        let error = startup_error(&config).expect(message);
        assert!(error.contains(message) && !error.contains("commands.move."), "{error}");
    }
}

#[test]
fn a_denial_outside_the_client_encoding_keeps_the_world_closed() {
    let source = filter("return command:deny('closed \u{2192}')");
    let (_scratch, config) = world_with_filter("move-unencodable", &source, true, false);
    let error = startup_error(&config).expect("Windows-1252 has no arrow");
    for detail in ["sample travel move", "move.luau", "Notice"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_reply_too_long_for_a_notice_keeps_a_world_with_staff_moves_closed() {
    let long = "x".repeat(242);
    let source = filter(&format!(
        "if command.target then return command:reply('{long}') end return command:allow()"
    ));
    let (_scratch, config) = world_with_filter("move-too-long", &source, true, true);
    let error = startup_error(&config).expect("the reply does not fit");
    for detail in ["sample staff move", "Notice", "241"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn a_denial_that_fills_the_whole_notice_is_valid() {
    let source = filter(&format!("return command:deny('{}')", "x".repeat(241)));
    let (_scratch, config) = world_with_filter("move-longest", &source, true, true);
    assert_eq!(startup_error(&config), None);
}

#[test]
fn the_startup_denial_is_written_with_the_encoding_of_the_world() {
    let source = filter("return command:deny('caf\u{e9}')");
    let (_scratch, mut config) = world_with_filter("move-encoding", &source, true, false);
    config.client.text_encoding = TextEncoding::Windows1252;
    assert_eq!(startup_error(&config), None);
    config.client.text_encoding = TextEncoding::Ascii;
    let error = startup_error(&config).expect("ASCII has no accents");
    assert!(error.contains("Notice"), "{error}");
}

/// A world file with the given alias list; travel off also leaves it without a module.
fn world_file(name: &str, aliases: &str, travel: bool) -> (Option<String>, String) {
    let scratch = Scratch::with_scripts(name);
    scratch.write("scripts/move.luau", &filter("return command:allow()"));
    let module = if travel {
        "scripts/move.luau"
    } else {
        "scripts/absent.luau"
    };
    let example = without_obfuscation()
        .replace("../generations/season-1/scripts/move.luau", module)
        .replace("../generations/season-1", ".")
        .replace("aliases = [\"warp\"]", &format!("aliases = {aliases}"))
        .replace("execution_milliseconds = 50", "execution_milliseconds = 2000")
        .replacen("enabled = false", &format!("enabled = {travel}"), 1);
    scratch.write("world.toml", &example);
    let config = load(&scratch.0.join("world.toml")).expect("valid world configuration");
    let line = 1 + example
        .lines()
        .position(|line| line.starts_with("aliases = "))
        .expect("the list is in the file");
    (
        startup_error(&config),
        format!("world.toml:{line}: commands.move.aliases: "),
    )
}

#[test]
fn a_world_with_both_modes_off_needs_no_module_for_a_valid_alias_list() {
    for (at, aliases) in ["['warp', 'viajar']", "[]"].into_iter().enumerate() {
        let (error, _) = world_file(&format!("move-off-valid-{at}"), aliases, false);
        assert_eq!(error, None, "{aliases}");
    }
}

#[test]
fn a_world_with_both_modes_off_starts_no_luau_machine_for_its_aliases() {
    // No Luau state fits in one byte, so starting at all proves that none was created.
    let (_scratch, mut config) = world_with_filter("move-off-no-vm", "local =", false, false);
    let movement = config.commands.movement.as_mut().unwrap();
    movement.aliases = Some(vec!["warp".to_owned()]);
    movement.memory_bytes = 1.try_into().unwrap();
    movement.execution_milliseconds = 1.try_into().unwrap();
    assert_eq!(startup_error(&config), None);
}

#[test]
fn a_bad_alias_list_keeps_a_world_with_both_modes_off_closed_at_its_line() {
    for (at, (aliases, reason)) in [
        ("['']", "invalid command name \"\" in world/move[1]"),
        ("['mal nombre']", "invalid command name \"mal nombre\" in world/move[1]"),
        ("['warp', '/viaje']", "invalid command name \"/viaje\" in world/move[2]"),
        ("['mal\u{a0}nombre']", "invalid command name"),
        ("[\"mal\\u0007nombre\"]", "invalid command name"),
        ("['Move']", "reserved move in world/move[1]"),
        ("['gm']", "reserved gm"),
        ("['post']", "reserved post"),
        ("['RESET']", "reserved reset"),
        ("['WH']", "reserved wh"),
        ("['vault']", "reserved vault"),
        ("['viaje', 'VIAJE']", "duplicate viaje in world/move[2]"),
    ]
    .into_iter()
    .enumerate()
    {
        let (error, declared) = world_file(&format!("move-off-bad-{at}"), aliases, false);
        let error = error.expect(aliases);
        assert!(error.contains(&declared) && error.contains(reason), "{error}");
        assert!(!error.contains("commands.move.module"), "{error}");
    }
}

#[test]
fn a_bad_alias_list_of_a_world_that_moves_players_names_its_line() {
    let (error, declared) = world_file("move-on-bad", "['mal nombre']", true);
    let error = error.expect("the list is malformed");
    let reason = "invalid command name \"mal nombre\" in world/move[1]";
    assert!(error.contains(&declared) && error.contains(reason), "{error}");
}

#[test]
fn a_malformed_alias_of_the_module_is_not_blamed_on_the_world_file() {
    let source = "MUna.on_command('move', {aliases = {'mal nombre'}}, function(_, c) return c:allow() end)";
    let (_scratch, config) = world_with_filter("move-inherited-malformed", source, true, false);
    let error = startup_error(&config).expect("the module alias is malformed");
    assert!(error.contains("mal nombre") && error.contains("move.luau"), "{error}");
    assert!(!error.contains("world/move"), "{error}");
}

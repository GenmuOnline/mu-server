use super::{Config, Scratch, example_config};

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
        if command.target then assert(player.gm_active and player:has_permission('player.move')) end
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
    let error = startup_error(&config).expect("the sample never ends");
    assert!(error.contains("commands.move.execution_milliseconds = 100"), "{error}");
}

#[test]
fn the_vault_commands_cannot_be_move_aliases_in_the_module() {
    for alias in ["vault", "VaUlT", "wh", "WH"] {
        let source =
            format!("MUna.on_command('move', {{aliases = {{'{alias}'}}}}, function(_, c) return c:allow() end)");
        let (_scratch, config) = world_with_filter(&format!("move-alias-{alias}-module"), &source, true, false);
        let error = startup_error(&config).expect(alias);
        let reserved = format!("reserved {}", alias.to_ascii_lowercase());
        assert!(error.contains(&reserved) && error.contains("move.luau/move"), "{error}");
    }
}

#[test]
fn the_vault_commands_cannot_be_move_aliases_in_the_world_file() {
    let source = filter("return command:allow()");
    for alias in ["vault", "VaUlT", "wh", "WH"] {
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

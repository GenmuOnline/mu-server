use super::*;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    log: LogConfig,
    #[serde(default)]
    console: ConsoleConfig,
    #[serde(default)]
    database: DatabaseConfig,
}

fn parse(text: &str) -> Result<File, toml::de::Error> {
    toml::from_str(text)
}

#[test]
fn logs_to_the_console_only_by_default() {
    let file = parse("").expect("an empty file");
    let expected = LogConfig {
        level: LogLevel::Info,
        targets: BTreeMap::new(),
        directory: None,
        files_kept: 14,
        waiting_lines: NonZeroUsize::new(128_000).expect("not zero"),
    };
    assert_eq!(file.log, expected);
}

#[test]
fn accepts_loglevels_for_individual_targets() {
    let file = parse(
        r#"[log.targets]
"mu_world::world_thread::loot" = "debug"
"runtime::connection" = "warn"
"#,
    )
    .unwrap();
    let settings = runtime::LogSettings::from(&file.log);
    assert_eq!(settings.level, tracing::Level::INFO);
    assert_eq!(settings.targets["mu_world::world_thread::loot"], tracing::Level::DEBUG);
    assert_eq!(settings.targets["runtime::connection"], tracing::Level::WARN);
}

#[test]
fn the_console_is_interactive_without_a_history_file_by_default() {
    let console = parse("").expect("an empty file").console;
    assert!(console.interactive && console.history_file.is_none());
    assert_eq!((console.history_lines.get(), console.waiting_lines.get()), (1000, 1000));
}

#[test]
fn reads_the_database_address_from_database_url_by_default() {
    let database = parse("").expect("an empty file").database;
    assert_eq!(database.url_env, "DATABASE_URL");
    assert_eq!((database.connections.get(), database.acquire_seconds.get()), (5, 5));
}

#[test]
fn asks_before_updating_an_existing_database_unless_told_to_apply() {
    assert_eq!(
        parse("").expect("an empty file").database.schema_updates,
        SchemaUpdates::Ask
    );
    let apply = parse("[database]\nschema_updates = \"apply\"\n").expect("apply");
    assert_eq!(apply.database.schema_updates, SchemaUpdates::Apply);
}

#[test]
fn rejects_a_schema_update_mode_it_does_not_know() {
    let message = parse("[database]\nschema_updates = \"always\"\n")
        .expect_err("not a mode")
        .to_string();
    assert!(message.contains("unknown variant `always`"), "{message}");
}

#[test]
fn rejects_an_unknown_log_level() {
    let message = parse("[log]\nlevel = \"loud\"\n").expect_err("not a level").to_string();
    assert!(message.contains("unknown variant `loud`"), "{message}");
}

#[test]
fn rejects_a_log_or_console_that_cannot_wait_for_any_line() {
    for section in ["log", "console"] {
        let message = parse(&format!("[{section}]\nwaiting_lines = 0\n"))
            .expect_err("no line could wait")
            .to_string();
        assert!(message.contains("nonzero"), "{section}: {message}");
    }
}

#[test]
fn names_a_misspelled_field() {
    let message = parse("[database]\nacquire_secs = 5\n")
        .expect_err("misspelled")
        .to_string();
    assert!(
        message.contains("acquire_secs") && message.contains("line 2"),
        "{message}"
    );
}

#[test]
fn turns_the_settings_into_what_the_log_the_console_and_the_pool_take() {
    let file = parse(
        "[log]\nlevel = \"debug\"\ndirectory = \"logs\"\n\n\
         [console]\nhistory_file = \"world.history\"\n\n\
         [database]\nconnections = 2\nacquire_seconds = 7\n",
    )
    .expect("a valid file");

    let log = runtime::LogSettings::from(&file.log);
    let console = runtime::ConsoleSettings::from(&file.console);
    let pool = storage::PoolLimits::from(&file.database);

    assert_eq!(
        (log.level, log.directory),
        (tracing::level_filters::LevelFilter::DEBUG, Some(PathBuf::from("logs")))
    );
    assert_eq!(console.history_file, Some(PathBuf::from("world.history")));
    assert_eq!((pool.connections, pool.acquire), (2, Duration::from_secs(7)));
}

#[test]
fn accepts_each_named_console_theme() {
    for (theme, expected) in [
        ("jade", ConsoleTheme::Jade),
        ("violet", ConsoleTheme::Violet),
        ("amber", ConsoleTheme::Amber),
        ("mono", ConsoleTheme::Mono),
    ] {
        let file = parse(&format!("[console]\ntheme = \"{theme}\"\n")).expect("a valid theme");
        let settings = runtime::ConsoleSettings::from(&file.console);
        assert_eq!(settings.theme, expected);
    }
}

#[test]
fn names_an_invalid_console_theme() {
    let message = parse("[console]\ntheme = \"rainbow\"\n")
        .expect_err("an unknown theme")
        .to_string();
    assert!(message.contains("unknown variant `rainbow`"), "{message}");
}

#[test]
fn keeps_a_default_console_theme_without_a_theme_setting() {
    for config in ["", "[console]\ninteractive = false\nhistory_file = \"world.history\"\n"] {
        let file = parse(config).expect("an existing configuration");
        let settings = runtime::ConsoleSettings::from(&file.console);
        assert_eq!(settings.theme, ConsoleTheme::Jade);
    }
}

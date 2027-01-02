use super::{Config, ConfigProblem, VaultFeeModuleConfig, example::EXAMPLE, load, parse};

/// Fails, instead of hanging the suite, when the limit under test never stops the work.
fn within_outer_timeout<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (finished, result) = std::sync::mpsc::channel();
    std::thread::spawn(move || finished.send(work()));
    result
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("the preparation must finish within the outer timeout")
}

fn without_obfuscation() -> String {
    EXAMPLE.replace("obfuscation = true", "obfuscation = false")
}

fn rejected_change(original: &str, replacement: &str) -> String {
    let example = without_obfuscation();
    assert!(example.contains(original));
    parse(&example.replace(original, replacement))
        .expect_err("the file must be rejected")
        .to_string()
}

#[test]
fn debugging_a_world_parse_failure_keeps_the_document_private() {
    let scratch = Scratch::new("debug-config");
    let text = "[world]\nid = 'bad\u{3164}id' # document-only-marker\u{115f}\n";
    scratch.write("world's.toml", text);
    let path = scratch.0.join("world's.toml");
    let problem = parse(text).expect_err("invalid world id");
    let error = load(&path).expect_err("invalid world file");
    let start = crate::program::StartError::from(error);
    for diagnostic in [format!("{problem:?}"), format!("{start:?}"), format!("{start:#?}")] {
        assert!(
            diagnostic.contains(r"bad\u{3164}id")
                && !diagnostic.contains("document-only-marker")
                && !diagnostic.contains(['\u{115f}', '\u{3164}']),
            "{diagnostic:?}"
        );
    }
    assert!(format!("{start:?}").contains(r"world\'s.toml: TOML parse error at line 2, column 6"));
}

#[test]
fn a_duplicate_world_key_identifies_only_the_rejected_segment() {
    let scratch = Scratch::new("duplicate-world-key");
    scratch.write("world.toml", "[world]\nid = 0\n  id = 1 # world-source-only");
    let path = scratch.0.join("world.toml");
    let file = content::diagnostic_path(&path);
    let error = load(&path).expect_err("duplicate world id");
    assert_eq!(
        error.to_string(),
        format!("{file}: TOML parse error at line 3, column 3: duplicate key `id`")
    );
}

#[test]
fn an_unlocated_world_error_keeps_the_file_and_reason() {
    let scratch = Scratch::new("deep-world-key");
    let key = ["level"; 81].join(".");
    scratch.write("world.toml", &format!("[world]\nid = 0\nname = 'Main'\n{key} = 1"));
    let path = scratch.0.join("world.toml");
    let file = content::diagnostic_path(&path);
    let error = load(&path).expect_err("too many dotted key segments");
    assert_eq!(error.to_string(), format!("{file}: recursion limit"));
}

#[test]
fn a_world_parse_error_reports_the_location_and_escaped_key() {
    let scratch = Scratch::new("world-key");
    scratch.write(
        "world.toml",
        "[world]\n\"bad\\u001B[31m\u{202e}\u{200b}\\u3164\\\\n\" = 1",
    );
    let path = scratch.0.join("world.toml");
    let error = load(&path).expect_err("unknown world key").to_string();
    let file = content::diagnostic_path(&path);
    let key = r"bad\u{1b}[31m\u{202e}\u{200b}\u{3164}\\n";
    assert!(
        error.starts_with(&format!(
            "{file}: TOML parse error at line 2, column 1: unknown field `{key}`"
        )),
        "{error:?}"
    );
    assert!(
        !error.contains(char::is_control) && !error.contains(['\u{202e}', '\u{200b}', '\u{3164}']),
        "{error:?}"
    );
}

#[test]
fn rejects_a_text_encoding_it_does_not_know() {
    let error = rejected_change("windows-1252", "latin1");
    assert!(error.contains("unsupported text encoding") && error.contains("latin1"));
}

#[test]
fn accepts_client_name_parts() {
    let example = without_obfuscation().replace("[client]", "[client]\nrefused_name_parts = ['mask']");
    parse(&example).expect("the client profile accepts a replacement list");
}

#[test]
fn world_name_parts_override_the_validated_protocol_default() {
    let example = without_obfuscation();
    for (setting, expected, other) in [
        ("", &["webzen"][..], &[][..]),
        ("refused_name_parts = []", &[][..], &[][..]),
        (
            "refused_name_parts = ['B Ad', '1234567890', 'B Ad', 'B A']",
            &["b ad", "1234567890", "b ad", "b a"][..],
            &["b ad", "1234567890", "b ad", "b a"][..],
        ),
    ] {
        let config = parse(&example.replace("[client]", &format!("[client]\n{setting}"))).unwrap();
        assert_eq!(
            config.client.effective_refused_name_parts(super::NAME).unwrap(),
            expected
        );
        assert_eq!(config.client.effective_refused_name_parts("other").unwrap(), other);
    }
}

#[test]
fn built_in_name_parts_obey_the_world_setting_rules() {
    assert_eq!(
        super::checked_protocol_name_parts(super::NAME, super::DEFAULT_REFUSED_NAME_PARTS),
        Ok(vec!["webzen".to_owned()])
    );
    assert_eq!(
        super::checked_protocol_name_parts(super::NAME, &["valid", ""]).unwrap_err(),
        "protocol custom-1.02.09 refused_name_parts[1]: must not be empty"
    );
}

#[test]
fn rejects_invalid_client_name_parts_at_their_file_positions() {
    let scratch = Scratch::new("refused-name-parts");
    let path = scratch.0.join("world.toml");
    let file = content::diagnostic_path(&path);
    let example = without_obfuscation();
    let client_line = example
        .lines()
        .position(|line| line == "[client]")
        .expect("client table")
        + 1;

    for (part, reason) in [
        ("''", "must not be empty"),
        ("'   '", "must not consist only of spaces"),
        ("'café'", "must contain only ASCII"),
        ("'abcdefghijk'", "must be at most 10 bytes"),
        (r#""a\u001fb""#, "must not contain ASCII control bytes"),
        (r#""\u007f""#, "must not contain ASCII control bytes"),
    ] {
        let text = example.replace(
            "[client]",
            &format!("[client]\nrefused_name_parts = [\n  'ok',\n  {part},\n]"),
        );
        scratch.write("world.toml", &text);
        let error = load(&path).expect_err("invalid name part").to_string();
        assert_eq!(
            error,
            format!("{file}:{}: client.refused_name_parts[1]: {reason}", client_line + 3)
        );
    }
}

#[test]
fn rejects_wrong_name_part_types_with_their_positions() {
    let scratch = Scratch::new("name-part-types");
    let path = scratch.0.join("world.toml");
    let example = without_obfuscation();
    let client_line = example
        .lines()
        .position(|line| line == "[client]")
        .expect("client table")
        + 1;
    let file = content::diagnostic_path(&path);
    for (value, offset, field, reason) in [
        ("'ok'", 1, "client.refused_name_parts", "must be an array of text"),
        ("[\n  'ok',\n  7,\n]", 3, "client.refused_name_parts[1]", "must be text"),
    ] {
        let text = example.replace("[client]", &format!("[client]\nrefused_name_parts = {value}"));
        scratch.write("world.toml", &text);
        assert_eq!(
            load(&path).expect_err("invalid name parts").to_string(),
            format!("{file}:{}: {field}: {reason}", client_line + offset)
        );
    }
}

#[test]
fn rejects_an_unknown_client_name_filter_key() {
    let error = rejected_change("[client]", "[client]\nrefused_name_part = ['webzen']");
    assert!(error.contains("unknown field `refused_name_part`"), "{error}");
}

#[test]
fn rejects_a_notice_its_text_encoding_cannot_write() {
    let example = without_obfuscation()
        .replace("windows-1252", "ascii")
        .replace("Server shutdown in {seconds} s", "Sesión termina en {seconds} s");
    let error = parse(&example).expect_err("ASCII cannot write the notice");
    assert!(error.to_string().contains("shutdown.notice"));
}

#[test]
fn rejects_a_notice_without_exactly_one_countdown_placeholder() {
    for notice in ["Server shutting down", "{seconds}: {seconds} seconds"] {
        let error = rejected_change("Server shutdown in {seconds} s", notice);
        assert!(error.contains("shutdown.notice") && error.contains("{seconds}"));
    }
}

#[test]
fn rejects_a_notice_longer_than_the_wire_field() {
    let error = rejected_change(
        "Server shutdown in {seconds} s",
        &format!("{}{{seconds}}", "é".repeat(238)),
    );
    assert!(error.contains("shutdown.notice") && error.contains("only 241 fit"));
}

#[test]
fn rejects_an_invalid_leave_notice() {
    for notice in ["Leaving soon", "{seconds} {seconds}", "雪 {seconds}"] {
        let error = rejected_change("Leaving in {seconds} s", notice);
        assert!(error.contains("presence.leave_notice"), "{error}");
    }
}

#[test]
fn accepts_the_default_vault_notices() {
    let example = without_vault_notices();
    let config = parse(&example).expect("vault notices may be omitted");
    assert_eq!(
        config.vaults.fee_notice,
        "Usted necesita {fee} zen para retirar items del bault"
    );
    assert_eq!(config.vaults.locked_notice, "WareHouse");
}

fn without_vault_notices() -> String {
    without_obfuscation()
        .lines()
        .filter(|line| !line.starts_with("fee_notice = ") && !line.starts_with("locked_notice = "))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn accepts_a_vault_fee_notice_with_one_placeholder() {
    let example = without_vault_notices().replace("[vaults]", "[vaults]\nfee_notice = \"Withdrawal costs {fee} Zen\"");
    parse(&example).expect("a custom fee notice with one placeholder is valid");
}

#[test]
fn rejects_a_vault_fee_notice_without_exactly_one_fee_placeholder() {
    for notice in ["", "Withdrawal costs Zen", "{fee} Zen required ({fee})"] {
        let example = without_vault_notices().replace("[vaults]", &format!("[vaults]\nfee_notice = {notice:?}"));
        let error = parse(&example).expect_err("the fee notice must have exactly one placeholder");
        assert!(
            matches!(
                error,
                ConfigProblem::NoticePlaceholder {
                    field: "vaults.fee_notice",
                    ..
                }
            ),
            "{error}"
        );
    }
}

#[test]
fn rejects_an_empty_locked_vault_notice() {
    for notice in ["", "  "] {
        let example = without_vault_notices().replace("[vaults]", &format!("[vaults]\nlocked_notice = {notice:?}"));
        let error = parse(&example).expect_err("the locked notice must not be empty");
        assert!(
            matches!(error, ConfigProblem::EmptyNotice("vaults.locked_notice")),
            "{error}"
        );
    }
}

#[test]
fn rejects_a_vault_fee_notice_that_only_fits_with_a_short_fee() {
    let notice = format!("{}{{fee}}", "a".repeat(240));
    let example = without_vault_notices().replace("[vaults]", &format!("[vaults]\nfee_notice = {notice:?}"));
    let error = parse(&example).expect_err("the fee notice must fit with the largest fee");
    assert!(
        matches!(
            error,
            ConfigProblem::InvalidNotice {
                field: "vaults.fee_notice",
                source: protocol::profiles::WriteError::TextTooLong {
                    length: 250,
                    max: 241,
                    ..
                },
            }
        ),
        "{error}"
    );
}

#[test]
fn rejects_a_vault_fee_notice_its_text_encoding_cannot_write() {
    let example = without_vault_notices().replace("[vaults]", "[vaults]\nfee_notice = \"雪 {fee}\"");
    let error = parse(&example).expect_err("Windows-1252 cannot write the fee notice");
    assert!(
        matches!(
            error,
            ConfigProblem::InvalidNotice {
                field: "vaults.fee_notice",
                source: protocol::profiles::WriteError::UnencodableText { .. },
            }
        ),
        "{error}"
    );
}

#[test]
fn rejects_a_locked_vault_notice_its_text_encoding_cannot_write() {
    let example = without_vault_notices().replace("[vaults]", "[vaults]\nlocked_notice = \"雪\"");
    let error = parse(&example).expect_err("Windows-1252 cannot write the locked notice");
    assert!(
        matches!(
            error,
            ConfigProblem::InvalidNotice {
                field: "vaults.locked_notice",
                ..
            }
        ),
        "{error}"
    );
}

#[test]
fn existing_worlds_save_every_minute_unless_they_choose_another_interval() {
    use std::time::Duration;

    use crate::presence::PresenceLimits;

    let example = without_obfuscation();
    let setting = "save_interval_seconds = 60";
    assert!(example.contains(setting));
    for (replacement, seconds) in [("", 60), (setting, 60), ("save_interval_seconds = 7", 7)] {
        let config = parse(&example.replace(setting, replacement)).expect("valid save interval");
        assert_eq!(
            PresenceLimits::from(&config).save_interval,
            Duration::from_secs(seconds)
        );
    }
}

#[test]
fn refuses_an_invalid_save_interval() {
    for seconds in ["0", "-1", "4294967296"] {
        let error = rejected_change(
            "save_interval_seconds = 60",
            &format!("save_interval_seconds = {seconds}"),
        );
        assert!(
            error.contains("save_interval_seconds") && error.contains(seconds),
            "{error}"
        );
    }
}

#[test]
fn configures_the_number_of_extra_vaults_with_a_safe_database_bound() {
    let example = without_obfuscation();
    let config = parse(&example).expect("the example configuration is valid");
    assert_eq!(config.vaults.extra_count, 3);
    let error = rejected_change("extra_count = 3", "extra_count = 32768");
    assert!(error.contains("vaults.extra_count") && error.contains("32768"));
}

#[test]
fn accepts_a_fixed_vault_withdrawal_price_including_zero() {
    for fee in [0, 17, 2_000_000_000] {
        let example = without_obfuscation().replace("[vaults]", &format!("[vaults]\nwithdrawal_fee_zen = {fee}"));
        parse(&example).expect("the configured fee is valid");
    }
}

#[test]
fn rejects_a_fixed_vault_fee_above_the_zen_cap() {
    let example = without_obfuscation().replace("[vaults]", "[vaults]\nwithdrawal_fee_zen = 2000000001");
    let error = parse(&example).expect_err("the fee cannot exceed the carried Zen cap");
    assert!(error.to_string().contains("vaults.withdrawal_fee_zen"));
}

#[test]
fn fixed_and_scripted_vault_fees_cannot_be_configured_together() {
    let plain = without_obfuscation();
    let scripted = plain.replace(
        "[supervision]",
        "[vaults.fee_module]\npath = 'vault_fee.luau'\nmemory_bytes = 1048576\nexecution_milliseconds = 50\nconcurrent_evaluations = 4\n\n[supervision]",
    );
    parse(&scripted).expect("a world can opt into MUna fees");
    let conflicting = scripted.replace("[vaults]", "[vaults]\nwithdrawal_fee_zen = 0");
    let error = parse(&conflicting).expect_err("the world must have one fee source");
    assert!(error.to_string().contains("cannot both be set"));
}

#[test]
fn rejects_identifiers_that_do_not_fit_their_wire_fields() {
    for (original, replacement, field) in [
        ("10209", "102090", "client.version"),
        ("10209", "é209", "client.version"),
        ("MULORDSVERSAO102", "MULORDSVERSAO10", "client.serial"),
        ("MULORDSVERSAO102", r"MULORDSVERSAO10\t", "client.serial"),
    ] {
        let error = rejected_change(original, replacement);
        assert!(error.contains(field) && error.contains("printable ASCII"));
    }
}

#[cfg(not(feature = "obfuscation"))]
#[test]
fn rejects_obfuscation_in_a_build_without_it() {
    let error = parse(EXAMPLE).expect_err("obfuscation was requested but is unavailable");
    assert!(error.to_string().contains("client.obfuscation"));
}

#[test]
fn existing_worlds_need_no_listen_backlog_setting() {
    let example = without_obfuscation();
    let original = example.replace("listen_backlog = 1024", "");
    let previous = parse(&original).expect("valid previous configuration");
    assert_eq!(previous.limits.listen_backlog.get(), 1024);
    assert_eq!(previous.limits, parse(&example).expect("valid example").limits);
}

#[test]
fn the_world_can_choose_its_listen_backlog_without_changing_admission() {
    let example = without_obfuscation();
    let default = parse(&example).expect("valid example");
    for size in [1, 128, 2_147_483_647] {
        let changed = example.replace("listen_backlog = 1024", &format!("listen_backlog = {size}"));
        let world = parse(&changed).expect("supported listen backlog");
        assert_eq!(world.limits.listen_backlog.get(), size);
        assert_eq!(world.limits.connections, default.limits.connections);
        assert_eq!(
            world.limits.connections_per_address,
            default.limits.connections_per_address
        );
    }
}

#[test]
fn refuses_an_invalid_listen_backlog() {
    for size in ["0", "-1", "2147483648"] {
        let error = rejected_change("listen_backlog = 1024", &format!("listen_backlog = {size}"));
        assert!(error.contains("listen_backlog") && error.contains(size), "{error}");
    }
}

#[test]
fn refuses_more_connections_than_the_profile_has_keys() {
    let error = rejected_change("connections = 10000", "connections = 27969");
    assert!(error.contains("limits.connections") && error.contains("27968"));
}

#[test]
fn refuses_a_timeout_the_clock_cannot_reach() {
    let error = rejected_change("timeout_seconds = 60", "timeout_seconds = 9223372036854775807");
    assert!(error.contains("shutdown.timeout_seconds") && error.contains("clock"));
}

#[test]
fn applies_the_selected_servers_content_settings_on_startup() {
    use game::VisibilityUpdate;

    let scratch = Scratch::new("settings");
    let mut config = example_config();
    let defaults = config.load_generation().expect("load the unchanged generation");
    assert_eq!(defaults.visibility_update, VisibilityUpdate::Simultaneous);
    scratch.write("world-settings.toml", "visibility_update = \"sequential\"\n");
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    let generation = config.load_generation().expect("load the server settings");
    assert_eq!(generation.visibility_update, VisibilityUpdate::Sequential);
}

#[test]
fn refuses_a_generation_the_protocol_cannot_carry() {
    let scratch = Scratch::new("capacity");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    config.world.generation = scratch.0.clone();
    for (slots, pattern, field) in [
        (6, "^[A-Za-z0-9]{3,10}$", "per_account"),
        (5, "^[A-Za-z0-9]{3,11}$", "name_pattern"),
    ] {
        scratch.write(
            "content/characters.toml",
            &format!("per_account = {slots}\nname_pattern = {pattern:?}\n"),
        );
        let error = config
            .load_generation()
            .expect_err("generation exceeds profile capacity");
        assert!(error.to_string().contains(field), "{error}");
    }
}

#[test]
fn refuses_a_generation_for_a_different_protocol() {
    let scratch = Scratch::new("protocol");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    config.world.generation = scratch.0.clone();
    scratch.write(
        "generation.toml",
        &format!("name = \"season-1\"\nprotocol = \"different-profile\"\n{ENGAGEMENT}{PROGRESSION}[combat]\nlucky_hit_percent = 3\nlucky_damage_percent = 20\nexcellent_extra_percent = 20\n"),
    );
    let error = config
        .load_generation()
        .expect_err("the protocol does not match")
        .to_string();
    assert!(
        error.contains("generation.toml") && error.contains("different-profile") && error.contains("custom-1.02.09")
    );
}

#[test]
fn accepts_the_deployed_webzen_profile_as_a_generation_alias() {
    let scratch = Scratch::new("profile-alias");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    config.world.generation = scratch.0.clone();
    scratch.write(
        "generation.toml",
        &format!("name = \"season-1\"\nprotocol = \"webzen-1.02i\"\n{ENGAGEMENT}{PROGRESSION}[combat]\nlucky_hit_percent = 3\nlucky_damage_percent = 20\nexcellent_extra_percent = 20\n"),
    );

    let generation = config
        .load_generation()
        .expect("deployed generation manifests keep working");
    assert_eq!(generation.protocol, "custom-1.02.09");
}

#[test]
fn does_not_ignore_a_missing_server_settings_file() {
    let mut config = example_config();
    let scratch = Scratch::new("missing-settings");
    config.world.content_settings = Some(scratch.0.join("unknown.toml"));
    let error = config.load_generation().expect_err("the requested file does not exist");
    assert!(error.to_string().contains("unknown.toml"), "{error}");
}

#[test]
fn resolves_generation_and_settings_relative_to_the_config() {
    let scratch = Scratch::new("relative-paths");
    let example = without_obfuscation().replace("[client]", "content_settings = \"settings/custom.toml\"\n\n[client]");
    scratch.write("world.toml", &example);
    let config = load(&scratch.0.join("world.toml")).expect("load a config in another directory");
    assert_eq!(config.world.generation, scratch.0.join("../generations/season-1"));
    assert_eq!(
        config.world.content_settings,
        Some(scratch.0.join("settings/custom.toml"))
    );
}

#[test]
fn resolves_the_vault_fee_module_relative_to_the_config() {
    let scratch = Scratch::new("relative-vault-fee");
    scratch.write("world.toml", &with_vault_fee_module(&without_obfuscation()));
    let config = load(&scratch.0.join("world.toml")).expect("load a config in another directory");
    assert_eq!(
        config.vaults.fee_module.unwrap().path,
        scratch.0.join("scripts/vault_fee.luau")
    );
}

#[test]
fn startup_refuses_a_vault_fee_module_without_a_registration() {
    reject_vault_fee_source(
        "fee-no-registration",
        "local fee = 7",
        "missing on_vault_withdrawal_fee",
    );
}

#[test]
fn startup_refuses_a_vault_fee_module_with_two_registrations() {
    reject_vault_fee_source(
        "fee-duplicate",
        "local function fee() return 7 end\nMUna.on_vault_withdrawal_fee(fee)\nMUna.on_vault_withdrawal_fee(fee)",
        "duplicate on_vault_withdrawal_fee",
    );
}

#[test]
fn startup_refuses_a_vault_fee_module_with_a_syntax_error() {
    reject_vault_fee_source("fee-syntax", "local =", "Expected identifier");
}

#[test]
fn startup_refuses_a_missing_vault_fee_module() {
    let scratch = Scratch::with_scripts("fee-missing");
    assert_vault_fee_startup_error(&scratch, "scripts/missing.luau", 4_194_304, "No such file");
}

#[test]
fn startup_refuses_a_directory_as_the_vault_fee_module() {
    let scratch = Scratch::with_scripts("fee-directory");
    assert_vault_fee_startup_error(&scratch, "scripts", 4_194_304, "expected a regular Luau file");
}

#[test]
fn startup_refuses_a_vault_fee_module_that_is_not_utf8() {
    let scratch = Scratch::with_scripts("fee-utf8");
    std::fs::write(scratch.0.join(FEE_PATH), [0xff]).expect("write invalid UTF-8");
    assert_vault_fee_startup_error(&scratch, FEE_PATH, 4_194_304, "invalid utf-8");
}

#[test]
fn startup_refuses_vault_fee_source_larger_than_the_memory_budget() {
    let scratch = Scratch::with_scripts("fee-size");
    scratch.write(FEE_PATH, &" ".repeat(1025));
    assert_vault_fee_startup_error(&scratch, FEE_PATH, 1024, "exceeds the 1024-byte budget");
}

#[test]
fn startup_refuses_a_vault_fee_module_that_fails_only_the_item_sample() {
    reject_vault_fee_source(
        "fee-item-sample",
        "MUna.on_vault_withdrawal_fee(function(withdrawal) if withdrawal.kind == 'item' then error('Item fee not available') end return 0 end)",
        "Item fee not available",
    );
}

#[test]
fn startup_refuses_a_vault_fee_module_that_fails_only_the_zen_sample() {
    reject_vault_fee_source(
        "fee-zen-sample",
        "MUna.on_vault_withdrawal_fee(function(withdrawal) if withdrawal.kind == 'zen' then error('Zen fee not available') end return 0 end)",
        "Zen fee not available",
    );
}

fn reject_vault_fee_source(name: &str, source: &str, reason: &str) {
    let scratch = Scratch::with_scripts(name);
    scratch.write(FEE_PATH, source);
    assert_vault_fee_startup_error(&scratch, FEE_PATH, 4_194_304, reason);
}

fn assert_vault_fee_startup_error(world: &Scratch, module: &str, memory_bytes: usize, reason: &str) {
    let path = &world.0.join(module);
    let mut config = example_config();
    config.world.generation = world.0.clone();
    config.commands.movement = None;
    config.vaults.fee_module = Some(super::VaultFeeModuleConfig {
        path: path.to_owned(),
        memory_bytes: memory_bytes.try_into().unwrap(),
        execution_milliseconds: 2_000.try_into().unwrap(),
        concurrent_evaluations: 1.try_into().unwrap(),
    });
    let generation = config.load_generation().expect("valid generation");
    let error = crate::session::GameServices::prepare_rules(&config, &generation)
        .err()
        .expect("a bad vault fee module must prevent startup");
    assert!(error.contains("vault withdrawal fees"), "{error}");
    assert!(error.contains(&content::diagnostic_path(path)), "{error}");
    assert!(error.contains(reason), "{error}");
}

fn with_vault_fee_module(example: &str) -> String {
    example.replace(
        "[supervision]",
        "[vaults.fee_module]\npath = 'scripts/vault_fee.luau'\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\nconcurrent_evaluations = 1\n\n[supervision]",
    )
}

#[cfg(feature = "obfuscation")]
pub(crate) fn config_with_bundled_vault_fee() -> (Config, Scratch) {
    let scratch = Scratch::new("bundled-vault-fee");
    let generation = example_config()
        .world
        .generation
        .canonicalize()
        .expect("find the bundled generation");
    let relative_path = scratch
        .0
        .ancestors()
        .skip(1)
        .find_map(|ancestor| {
            generation.strip_prefix(ancestor).ok().map(|path| {
                let parents = scratch.0.strip_prefix(ancestor).unwrap().components().count();
                std::path::PathBuf::from("../".repeat(parents))
                    .join(path)
                    .join("scripts/vault_fee.luau")
            })
        })
        .expect("both paths share the filesystem root");
    let example = with_vault_fee_module(EXAMPLE)
        .replace("../generations/season-1", generation.to_str().unwrap())
        .replace("scripts/vault_fee.luau", relative_path.to_str().unwrap());
    scratch.write("world.toml", &example);
    let config = load(&scratch.0.join("world.toml")).expect("load the bundled fee as a relative path");
    (config, scratch)
}

fn example_config() -> Config {
    let mut config = parse(&without_obfuscation()).expect("valid example config");
    config.world.generation = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../config")
        .join(&config.world.generation);
    config
}

const ENGAGEMENT: &str = "[monsters.engagement]\nnoticed_turns = 30\nhit_turns = 10\nblocked_turns = 10\nflee_turns = 2\ninterrupted_turns = 1\nrest_one_in = 2\nsummon_neighbor_one_in = 3\ninterrupt_min_damage = 5\ninterrupt_one_in = 26\n";

// What the copied profile does not declare of the leveling rules.
const PROGRESSION: &str = "[monsters]\nbirth_attempts = 100\npending_messages = 10\n[progression]\nmaximum_level = 400\nmaximum_stat_value = 64000\n\
[progression.stat_points.magic_gladiator]\nby_level = [{ from_level = 2, points = 7 }]\n";

const ATTACK_TABLES: &str = "attack_speed = { mode = 'observe', credits = 2, base_interval_milliseconds = 800, \
    milliseconds_per_speed = 5.33, minimum_interval_milliseconds = 200 }\n\
    attack_reach = { hand_tenths = 18, spear_tenths = 22, bow_tenths = 60 }\n\
    versus = { minimum_level = 6, automatic_area_targets = 'monsters_only' }\n";

const FEE_PATH: &str = "scripts/vault_fee.luau";

pub(crate) struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("mu-world-config-{}-{name}", std::process::id()));
        std::fs::create_dir(&path).expect("create test directory");
        Self(path)
    }

    /// A copy of the bundled generation that a test can put rules in.
    fn with_scripts(name: &str) -> Self {
        let scratch = Self::new(name);
        scratch.copy_generation(&example_config().world.generation);
        std::fs::create_dir(scratch.0.join("scripts")).expect("create the scripts folder");
        let rule = "scripts/monster_experience.luau";
        let bundled = example_config().world.generation.join(rule);
        std::fs::copy(bundled, scratch.0.join(rule)).expect("copy the mandatory rule");
        scratch
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.0.join(file), text).expect("write test file");
    }

    fn copy_generation(&self, generation: &std::path::Path) {
        std::fs::create_dir_all(self.0.join("content/maps")).expect("create generation directories");
        std::fs::create_dir_all(self.0.join("profiles")).expect("create profiles directory");
        for file in [
            "generation.toml",
            "profiles/repack-1.02i.toml",
            "content/characters.toml",
            "content/classes.toml",
            "content/items.toml",
            "content/upgrades.toml",
            "content/maps.toml",
            "content/skills.toml",
            "content/maps/lorencia.cells",
            "content/maps/noria.cells",
        ] {
            std::fs::copy(generation.join(file), self.0.join(file)).expect("copy generation file");
        }
        // A test profile declares only what it tests, so the copy itself carries the attack tables.
        let manifest = std::fs::read_to_string(self.0.join("generation.toml")).expect("read the manifest");
        self.write("generation.toml", &format!("{ATTACK_TABLES}{manifest}"));
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_broken_experience_rule_stops_the_start_naming_its_file() {
    let scratch = Scratch::new("broken-experience");
    std::fs::create_dir_all(scratch.0.join("scripts")).expect("scripts folder");
    let mut config = example_config();
    config.commands.movement = None;
    let generation = config.load_generation().expect("the example generation");
    config.world.generation = scratch.0.clone();

    for (source, phase) in [("local =", "(compile): "), ("error('broken')", ": load: ")] {
        scratch.write("scripts/monster_experience.luau", source);
        let error = crate::session::GameServices::prepare_rules(&config, &generation)
            .map(drop)
            .expect_err("the rule is mandatory");

        assert!(error.contains("monster_experience.luau:1:"), "{error}");
        assert!(error.contains(phase), "{error}");
    }
}

#[test]
fn rejects_a_starter_the_creation_preview_cannot_show() {
    let scratch = Scratch::new("unsupported-starter");
    let mut config = example_config();
    scratch.write(
        "world-settings.toml",
        r#"[[class]]
key = "dark_lord"
starter_items = [{ slot = 1, item = "dark_raven" }]
"#,
    );
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    let result = config.load_generation();
    let error = result
        .expect_err("a high group cannot fit the creation preview")
        .to_string();
    assert!(
        error.contains("dark_lord") && error.contains("slot 1") && error.contains("13:5"),
        "{error}"
    );
}

#[test]
fn rejects_an_equipped_starter_grant_the_creation_preview_cannot_show() {
    let scratch = Scratch::new("equipped-raven-grant");
    let error = raven_grant_config(&scratch, 1)
        .load_generation()
        .expect_err("an equipped Raven cannot fit the creation preview")
        .to_string();
    for detail in ["world-settings.toml", "dark_lord", "dark_raven", "13:5", "slot 1"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn accepts_the_same_starter_grant_in_the_backpack() {
    let scratch = Scratch::new("backpack-raven-grant");
    let generation = raven_grant_config(&scratch, 12)
        .load_generation()
        .expect("a Raven in the backpack does not appear in the creation preview");
    let class = generation
        .classes
        .iter()
        .find(|class| class.key.0 == "dark_lord")
        .unwrap();
    assert_eq!(class.starter_items[&12].definition.0, "dark_raven");
}

fn raven_grant_config(scratch: &Scratch, slot: u8) -> Config {
    scratch.write(
        "world-settings.toml",
        &format!(
            r#"[[class]]
key = "dark_lord"
starter_items = [{{ slot = 0, item = "short_sword" }}]

[[starter_grant]]
enabled = true
classes = ["dark_lord"]
items = [{{ slot = {slot}, item = "dark_raven" }}]
"#,
        ),
    );
    let generation = example_config().world.generation;
    let example = without_obfuscation()
        .replace(
            "../generations/season-1",
            generation.to_str().expect("UTF-8 generation path"),
        )
        .replace("[client]", "content_settings = \"world-settings.toml\"\n\n[client]");
    scratch.write("world.toml", &example);
    load(&scratch.0.join("world.toml")).expect("valid world configuration")
}

#[test]
fn vip_profile_path_is_relative_to_the_world_config() {
    let directory = std::env::temp_dir().join(format!("mu-world-vip-config-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("world.toml");
    let text = without_obfuscation().replace(
        "generation =",
        "vip_profile = \"vip.toml\"\nrequired_vip = \"gold\"\ngeneration =",
    );
    std::fs::write(&path, text).unwrap();
    let config = super::load(&path).unwrap();
    assert_eq!(
        config.world.vip_profile.as_deref(),
        Some(directory.join("vip.toml").as_path())
    );
    assert_eq!(config.world.required_vip.as_deref(), Some("gold"));
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn required_vip_must_exist_in_the_effective_catalog() {
    let scratch = Scratch::new("required-vip");
    scratch.write("vip.toml", "[vip]\npackages = [{ key = 'gold', name = 'Gold' }]\n");
    let mut config = example_config();
    config.world.vip_profile = Some(scratch.0.join("vip.toml"));
    config.world.required_vip = Some("gold".into());
    config.load_generation().expect("gold exists");
    config.world.required_vip = Some("silver".into());
    let error = config.load_generation().expect_err("silver is absent").to_string();
    assert!(
        error.contains("world.required_vip") && error.contains("silver"),
        "{error}"
    );
    scratch.write("world-settings.toml", "[vip]\npackages = []\n");
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    config.world.required_vip = Some("gold".into());
    let error = config
        .load_generation()
        .expect_err("the world removed gold")
        .to_string();
    assert!(
        error.contains("world.required_vip") && error.contains("gold"),
        "{error}"
    );
}

#[test]
fn rejects_a_class_without_combat_coefficients() {
    let scratch = Scratch::new("class-without-combat");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    let path = scratch.0.join("content/classes.toml");
    let classes = std::fs::read_to_string(&path).expect("read classes");
    let incomplete: Vec<_> = classes
        .split("[[class]]")
        .map(|class| match class.split_once("[class.combat]") {
            Some((rest, _)) if class.contains("\"dark_knight\"") => rest,
            _ => class,
        })
        .collect();
    std::fs::write(&path, incomplete.join("[[class]]")).expect("write classes");
    config.world.generation = scratch.0.clone();
    let error = config
        .load_generation()
        .expect_err("a knight could not fight")
        .to_string();
    for detail in ["classes.toml", "dark_knight", "[class.combat]"] {
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn reports_an_impossible_starter_kit_before_the_combat_tables() {
    let scratch = Scratch::new("kit-before-combat");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    let manifest = config.world.generation.join("generation.toml");
    std::fs::copy(manifest, scratch.0.join("generation.toml")).expect("restore the manifest");
    let path = scratch.0.join("profiles/repack-1.02i.toml");
    let profile = std::fs::read_to_string(&path).expect("read the profile");
    let (before, rest) = profile.split_once("[attack_reach]").expect("the table");
    let after = rest
        .split_once("\n[")
        .map_or(String::new(), |(_, next)| format!("[{next}"));
    std::fs::write(&path, format!("{before}{after}")).expect("write the profile");
    let settings = "[[class]]\nkey = 'dark_lord'\nstarter_items = [{ slot = 1, item = 'dark_raven' }]\n";
    scratch.write("world-settings.toml", settings);
    config.world.generation = scratch.0.clone();
    config.world.content_settings = Some(scratch.0.join("world-settings.toml"));
    let error = config.load_generation().expect_err("two problems").to_string();
    assert!(error.contains("dark_lord") && error.contains("slot 1"), "{error}");
}

#[test]
fn rejects_a_game_profile_without_its_attack_tables() {
    for table in ["attack_speed", "attack_reach"] {
        let scratch = Scratch::new(table);
        let mut config = example_config();
        scratch.copy_generation(&config.world.generation);
        // Without the tables the copy adds, so that the profile is the only one declaring them.
        let manifest = config.world.generation.join("generation.toml");
        std::fs::copy(manifest, scratch.0.join("generation.toml")).expect("restore the manifest");
        let path = scratch.0.join("profiles/repack-1.02i.toml");
        let profile = std::fs::read_to_string(&path).expect("read the profile");
        let (before, rest) = profile.split_once(&format!("[{table}]")).expect("the table");
        let after = rest
            .split_once("\n[")
            .map_or(String::new(), |(_, next)| format!("[{next}"));
        std::fs::write(&path, format!("{before}{after}")).expect("write the profile");
        config.world.generation = scratch.0.clone();
        let error = config.load_generation().expect_err("nobody could attack").to_string();
        assert!(error.contains(&format!("[{table}]")), "{error}");
    }
}

mod death_zen;
mod declarations;
mod experience;
mod game_profile;
mod move_filter;
mod muna;
mod scripts;
mod stat_points;

#[test]
fn rejects_a_world_that_does_not_declare_pvp() {
    let scratch = Scratch::new("missing-pvp");
    let text = without_obfuscation().replace("pvp = false\n", "");
    scratch.write("world.toml", &text);
    let error = load(&scratch.0.join("world.toml")).unwrap_err().to_string();
    assert!(error.contains("world.toml") && error.contains("pvp"), "{error}");
}

#[test]
fn a_world_without_pvp_still_requires_versus_rules() {
    let scratch = Scratch::new("missing-versus");
    let mut config = example_config();
    scratch.copy_generation(&config.world.generation);
    let path = scratch.0.join("profiles/repack-1.02i.toml");
    let profile = std::fs::read_to_string(&path).unwrap();
    std::fs::copy(
        config.world.generation.join("generation.toml"),
        scratch.0.join("generation.toml"),
    )
    .unwrap();
    let (before, versus) = profile.split_once("\n[versus]").expect("the versus table");
    let (_, self_defense) = versus
        .split_once("\n[versus.self_defense]")
        .expect("the self-defense table");
    let (_, after) = self_defense.split_once("\n[").expect("the next profile table");
    scratch.write("profiles/repack-1.02i.toml", &format!("{before}\n[{after}"));
    config.world.generation = scratch.0.clone();
    let error = config.load_generation().expect_err("missing versus rules").to_string();
    assert!(error.contains("[versus]"), "{error}");
}

#[test]
fn a_world_without_pvp_rejects_an_unknown_automatic_area_policy() {
    let scratch = Scratch::new("invalid-versus");
    let mut config = example_config();
    scratch.write("world-rules.toml", "versus.automatic_area_targets = 'everyone'");
    config.world.content_settings = Some(scratch.0.join("world-rules.toml"));
    let error = config.load_generation().expect_err("invalid area policy").to_string();
    assert!(
        error.contains("world-rules.toml") && error.contains("monsters_only"),
        "{error}"
    );
}

#[test]
fn missing_or_invalid_staff_role_check_period_names_its_world_file() {
    let scratch = Scratch::new("staff-check-period");
    let path = scratch.0.join("world.toml");
    let example = without_obfuscation();
    let line = "staff_role_check_seconds = 10";
    assert!(example.contains(line));
    for replacement in ["", "staff_role_check_seconds = 0", "staff_role_check_seconds = 'fast'"] {
        scratch.write("world.toml", &example.replace(line, replacement));
        let error = load(&path)
            .expect_err("a positive staff role check period is required")
            .to_string();
        assert!(
            error.contains("world.toml") && error.contains("line ") && error.contains("staff_role_check_seconds"),
            "{error}"
        );
    }
}

#[test]
fn staff_role_check_cannot_exceed_one_minute() {
    let scratch = Scratch::new("staff-check-limit");
    let path = scratch.0.join("world.toml");
    let example = without_obfuscation();
    let field = "staff_role_check_seconds = 10";
    let line = example
        .lines()
        .position(|entry| entry.starts_with(field))
        .expect("staff check period")
        + 1;
    scratch.write("world.toml", &example.replace(field, "staff_role_check_seconds = 60"));
    load(&path).expect("one minute is valid");
    scratch.write("world.toml", &example.replace(field, "staff_role_check_seconds = 61"));
    let error = load(&path).expect_err("one minute is the maximum").to_string();
    assert!(
        error.contains("world.toml")
            && error.contains(&format!("line {line},"))
            && error.contains("world.staff_role_check_seconds"),
        "{error}"
    );
}

use std::path::PathBuf;

use super::*;

const PREPARATION: &str = " (stat_points_module.preparation_milliseconds = 300)";

fn settings() -> StatPointsModuleConfig {
    StatPointsModuleConfig {
        path: PathBuf::new(),
        source_bytes: 65_536.try_into().unwrap(),
        memory_bytes: 1_048_576.try_into().unwrap(),
        execution_milliseconds: 100.try_into().unwrap(),
        preparation_milliseconds: 300.try_into().unwrap(),
        max_points: 100,
    }
}

fn late(config: &StatPointsModuleConfig) -> Budget<'_> {
    Budget {
        config,
        end: Instant::now(),
    }
}

#[test]
fn a_call_out_of_time_past_the_deadline_names_the_preparation_limit() {
    let config = settings();

    let setting = late(&config).exhausted("runtime error: time limit exceeded");

    assert_eq!(setting, PREPARATION);
}

#[test]
fn a_memory_error_that_ends_late_names_the_memory_limit() {
    let config = settings();

    let setting = late(&config).exhausted("memory error: not enough memory\ntime limit exceeded");

    assert_eq!(setting, " (stat_points_module.memory_bytes = 1048576)");
}

#[test]
fn a_script_error_that_ends_late_names_no_limit() {
    let config = settings();

    for message in [
        "runtime error: points.luau:2: last level\ntime limit exceeded",
        "points.luau: from 0 to 100, not 101\ntime limit exceeded",
    ] {
        assert_eq!(late(&config).exhausted(message), "", "{message}");
    }
}

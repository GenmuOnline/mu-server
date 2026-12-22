//! Reading the configuration again while the server runs: what can change now and what waits for a restart.

use std::path::Path;

use crate::config::{self, Config, ConfigError};

/// Reads the file at `path` and says which settings only a restart applies.
pub fn reload(path: &Path, running: &Config) -> Result<Vec<&'static str>, ConfigError> {
    let next = config::load(path)?;
    Ok(restart_needed(running, &next))
}

fn restart_needed(running: &Config, next: &Config) -> Vec<&'static str> {
    [
        ("client.listen", running.client.listen != next.client.listen),
        (
            "client.obfuscation",
            running.client.obfuscation != next.client.obfuscation,
        ),
        (
            "client.launcher_version",
            running.client.launcher_version != next.client.launcher_version,
        ),
        ("limits", running.limits != next.limits),
        ("log", running.log != next.log),
        ("console", running.console != next.console),
        ("database", running.database != next.database),
        ("worlds", running.worlds != next.worlds),
        ("characters", running.characters != next.characters),
        ("item_history", running.item_history != next.item_history),
    ]
    .into_iter()
    .filter_map(|(name, changed)| changed.then_some(name))
    .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::config::example::{example, example_with};

    /// A configuration file in a folder of its own, removed when the test ends.
    struct ScratchFile {
        folder: PathBuf,
        path: PathBuf,
    }

    impl ScratchFile {
        fn new(name: &str, text: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("mu-login-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("temp dir");
            let path = folder.join("mu-login.toml");
            std::fs::write(&path, text).expect("write config");
            Self { folder, path }
        }
    }

    impl Drop for ScratchFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn running_from(name: &str) -> (ScratchFile, Config) {
        let file = ScratchFile::new(name, &example());
        let running = config::load(&file.path).expect("good file");
        (file, running)
    }

    #[test]
    fn a_broken_file_is_refused_and_names_the_file() {
        let (file, running) = running_from("broken");
        std::fs::write(&file.path, "[client\nlisten =").expect("break the file");
        let message = reload(&file.path, &running).expect_err("broken").to_string();
        assert!(message.starts_with(&file.path.display().to_string()), "{message}");
    }

    #[test]
    fn a_good_file_that_changes_nothing_needs_no_restart() {
        let (file, running) = running_from("good");
        assert!(reload(&file.path, &running).expect("reload").is_empty());
    }

    #[test]
    fn changed_limits_and_launcher_version_ask_for_a_restart() {
        let (file, running) = running_from("limits");
        let edited = example_with("idle_seconds = 180", "idle_seconds = 60").replace("0.97.02", "0.97.03");
        std::fs::write(&file.path, edited).expect("edit the file");
        let restart_needed = reload(&file.path, &running).expect("reload");
        assert_eq!(restart_needed, ["client.launcher_version", "limits"]);
    }

    #[test]
    fn a_changed_log_asks_for_a_restart() {
        let (file, running) = running_from("log");
        std::fs::write(&file.path, example_with("level = \"info\"", "level = \"debug\"")).expect("edit the file");
        let restart_needed = reload(&file.path, &running).expect("reload");
        assert_eq!(restart_needed, ["log"]);
    }

    #[test]
    fn changed_worlds_settings_ask_for_a_restart() {
        let (file, running) = running_from("worlds");
        std::fs::write(
            &file.path,
            example_with("seen_within_seconds = 30", "seen_within_seconds = 45"),
        )
        .expect("edit the file");
        let restart_needed = reload(&file.path, &running).expect("reload");
        assert_eq!(restart_needed, ["worlds"]);
    }

    #[test]
    fn character_settings_changes_ask_for_a_restart() {
        let (file, running) = running_from("characters");
        let edited = example_with("retention_days = 30", "retention_days = 60");
        std::fs::write(&file.path, edited).expect("edit the file");
        assert_eq!(reload(&file.path, &running).expect("reload"), ["characters"]);
    }

    #[test]
    fn item_history_settings_changes_ask_for_a_restart() {
        let (file, running) = running_from("item-history");
        let edited = example_with("batch_rows = 1000", "batch_rows = 500");
        std::fs::write(&file.path, edited).expect("edit the file");
        assert_eq!(reload(&file.path, &running).expect("reload"), ["item_history"]);
    }

    #[test]
    fn a_changed_port_asks_for_a_restart() {
        let (file, running) = running_from("restart");
        std::fs::write(&file.path, example_with("44405", "44406")).expect("edit the file");
        let restart_needed = reload(&file.path, &running).expect("reload");
        assert_eq!(restart_needed, ["client.listen"]);
    }
}

//! Reading the configuration again while the server runs: what can change now and what waits for a restart.

use std::path::Path;

use crate::config::{self, Config, ConfigError, ConfigProblem};
use crate::directory::Directory;

/// The new list, and the settings that only a restart applies.
#[derive(Debug, Clone)]
pub struct Reload {
    pub directory: Directory,
    pub restart_needed: Vec<&'static str>,
}

/// Reads the file at `path`, checked against what `running` started with.
pub fn reload(path: &Path, running: &Config) -> Result<Reload, ConfigError> {
    let next = config::load(path)?;
    check_running_obfuscation(&next, running.client.obfuscation).map_err(|problem| problem.in_file(path))?;
    Ok(Reload {
        directory: next.directory(),
        restart_needed: restart_needed(running, &next),
    })
}

// The layer chosen at the start stays until a restart, whatever the new file says.
#[cfg(feature = "obfuscation")]
fn check_running_obfuscation(next: &Config, running: bool) -> Result<(), ConfigProblem> {
    if !running {
        return Ok(());
    }
    use protocol::WorldCode;
    let highest = obfuscation::HIGHEST_WORLD_CODE;
    match next.worlds.iter().find(|world| WorldCode::new(world.code) > highest) {
        Some(world) => Err(ConfigProblem::CodeTooHighForRunningObfuscation {
            code: world.code,
            highest: highest.number(),
        }),
        None => Ok(()),
    }
}

#[cfg(not(feature = "obfuscation"))]
fn check_running_obfuscation(_next: &Config, _running: bool) -> Result<(), ConfigProblem> {
    Ok(())
}

fn restart_needed(running: &Config, next: &Config) -> Vec<&'static str> {
    let mut names = Vec::new();
    if running.client.listen != next.client.listen {
        names.push("client.listen");
    }
    if running.client.obfuscation != next.client.obfuscation {
        names.push("client.obfuscation");
    }
    if running.client.launcher_version != next.client.launcher_version {
        names.push("client.launcher_version");
    }
    if running.limits != next.limits {
        names.push("limits");
    }
    if running.log != next.log {
        names.push("log");
    }
    if running.console != next.console {
        names.push("console");
    }
    if running.database != next.database {
        names.push("database");
    }
    names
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
    fn a_good_file_gives_the_new_list_and_needs_no_restart() {
        let (file, running) = running_from("good");
        std::fs::write(&file.path, example_with("state = \"open\"", "state = \"closed\"")).expect("edit the file");
        let reloaded = reload(&file.path, &running).expect("reload");
        assert_eq!(reloaded.directory.entries()[0].load, 128);
        assert!(reloaded.restart_needed.is_empty());
    }

    #[test]
    fn changed_limits_and_launcher_version_ask_for_a_restart() {
        let (file, running) = running_from("limits");
        let edited = example_with("idle_seconds = 180", "idle_seconds = 60").replace("0.97.02", "0.97.03");
        std::fs::write(&file.path, edited).expect("edit the file");
        let reloaded = reload(&file.path, &running).expect("reload");
        assert_eq!(reloaded.restart_needed, ["client.launcher_version", "limits"]);
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn a_reload_keeps_to_the_codes_the_running_obfuscation_can_send() {
        let (file, running) = running_from("running-layer");
        let edited = example_with("obfuscation = true", "obfuscation = false").replace("code = 0", "code = 25");
        std::fs::write(&file.path, edited).expect("edit the file");
        let message = reload(&file.path, &running)
            .expect_err("code 25 is refused")
            .to_string();
        assert!(message.contains("obfuscation stays on until a restart"), "{message}");
    }

    #[test]
    fn a_changed_log_asks_for_a_restart() {
        let (file, running) = running_from("log");
        std::fs::write(&file.path, example_with("level = \"info\"", "level = \"debug\"")).expect("edit the file");
        let reloaded = reload(&file.path, &running).expect("reload");
        assert_eq!(reloaded.restart_needed, ["log"]);
    }

    #[test]
    fn a_changed_port_asks_for_a_restart() {
        let (file, running) = running_from("restart");
        std::fs::write(&file.path, example_with("44405", "44406")).expect("edit the file");
        let reloaded = reload(&file.path, &running).expect("reload");
        assert_eq!(reloaded.restart_needed, ["client.listen"]);
    }
}

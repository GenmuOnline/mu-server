use std::path::{Path, PathBuf};

use super::PreparedWorld;
use crate::config::{self, Config};
use crate::luau_module::Scripts;

const POINTS: &str = "scripts/points.luau";
const EXPERIENCE: &str = "scripts/monster_experience.luau";

/// A copy of the bundled generation with its world file inside, so a test can replace rules.
struct World(PathBuf);

impl World {
    fn new(label: &str) -> Self {
        let root = std::env::temp_dir().join(format!("mu-world-preparation-{}-{label}", std::process::id()));
        let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        copy(&source.join("generations/season-1"), &root);
        let world = Self(root);
        world.write(POINTS, "MUna.on_stat_points(function() return 3 end)");
        let example = std::fs::read_to_string(source.join("config/mu-world.example.toml")).expect("the example");
        let example = example
            .replace("../generations/season-1", ".")
            .replace("obfuscation = true", "obfuscation = false");
        let points = format!(
            "\n[stat_points_module]\npath = '{POINTS}'\nsource_bytes = 65536\nmemory_bytes = 4194304\n\
             execution_milliseconds = 2000\npreparation_milliseconds = 60000\nmax_points = 100\n"
        );
        world.write("world.toml", &format!("{example}{points}"));
        world
    }

    fn config(&self) -> Config {
        let mut config = config::load(&self.0.join("world.toml")).expect("load the world");
        config.commands.movement = None;
        config.limits.monster_experience.execution_milliseconds = 2_000.try_into().expect("positive");
        config
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.0.join(file), text).expect("write");
    }

    fn replace(&self, file: &str, text: &str) {
        self.write("incoming", text);
        std::fs::rename(self.0.join("incoming"), self.0.join(file)).expect("rename");
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create the folder");
    for entry in std::fs::read_dir(from).expect("list the folder") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).expect("copy the file");
        }
    }
}

#[test]
fn the_generation_and_the_services_of_a_preparation_see_the_bytes_already_read() {
    let world = World::new("same-bytes");
    let config = world.config();
    let scripts = Scripts::of(&config.world.generation);
    for file in [POINTS, EXPERIENCE] {
        scripts.read(&world.0.join(file), 65_536).expect("first reading");
        world.replace(file, "error('replaced')");
    }

    let prepared = PreparedWorld::from_sources(&config, &scripts);

    assert!(prepared.is_ok(), "{:?}", prepared.err());
}

#[test]
fn the_next_preparation_reads_a_replaced_rule() {
    let world = World::new("next");
    let config = world.config();
    PreparedWorld::of(&config).expect("the first preparation");
    world.replace(EXPERIENCE, "error('replaced')");

    let error = PreparedWorld::of(&config)
        .map(drop)
        .expect_err("the new rule is broken");

    assert!(format!("{error:?}").contains("replaced"), "{error:?}");
}

mod support;

use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use content::load_for_database;
use support::TestDirectory;

const SEASON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
const SETTINGS: &str = concat!(
    "step_milliseconds = 400\n\n",
    "[muna]\napi = 1\nmodules = []\n\n",
    "[muna.limits]\nmodules = 8\nsource_bytes = 65536\nmemory_bytes = 4194304\n",
    "timeout_ms = 500\nadditions_per_class = 64\n",
);
const PROFILE: &str = "profiles/repack-1.02i.toml";

type Outcome = Result<(), Box<dyn Error>>;

struct World(TestDirectory);

impl World {
    fn new(settings: &str) -> Result<Self, Box<dyn Error>> {
        let root = TestDirectory::new()?;
        copy(Path::new(SEASON), root.path())?;
        fs::write(root.path().join("world.toml"), settings)?;
        Ok(Self(root))
    }

    fn files(&self) -> Result<BTreeMap<PathBuf, Vec<u8>>, Box<dyn Error>> {
        let settings = self.0.path().join("world.toml");
        let loaded = load_for_database(self.0.path(), "repack-1.02i", Some(&settings), None)?;
        Ok(loaded.files)
    }

    fn edit(&self, file: &str, from: &str, to: &str) -> Outcome {
        let path = self.0.path().join(file);
        let text = fs::read_to_string(&path)?;
        assert!(text.contains(from), "{file} lacks {from:?}");
        fs::write(path, text.replacen(from, to, 1))?;
        Ok(())
    }

    /// The files whose digest differs from `before`.
    fn changed(&self, before: &BTreeMap<PathBuf, Vec<u8>>) -> Result<Vec<String>, Box<dyn Error>> {
        let after = self.files()?;
        let mut paths: Vec<_> = before.keys().chain(after.keys()).collect();
        paths.sort();
        paths.dedup();
        Ok(paths
            .into_iter()
            .filter(|path| before.get(*path) != after.get(*path))
            .map(|path| path.strip_prefix(self.0.path()).unwrap_or(path).display().to_string())
            .collect())
    }
}

fn copy(from: &Path, to: &Path) -> Outcome {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
fn shops_and_terrain_are_digested_by_path() -> Outcome {
    let world = World::new(SETTINGS)?;
    let before = world.files()?;
    let terrain = world.0.path().join("content/maps");
    let file = terrain.join("noria.cells");
    let mut cells = fs::read_to_string(&file)?;
    cells.replace_range(..1, "0");
    fs::write(&file, cells)?;
    let name = file.strip_prefix(world.0.path())?.display().to_string();
    assert_eq!(world.changed(&before)?, [name]);
    Ok(())
}

#[test]
fn an_edited_skill_file_shows() -> Outcome {
    let world = World::new(SETTINGS)?;
    let before = world.files()?;
    world.edit(
        "content/skills.toml",
        "[skills.fire_ball]",
        "# tuned\n[skills.fire_ball]",
    )?;
    assert_eq!(world.changed(&before)?, ["content/skills.toml"]);
    Ok(())
}

#[test]
fn reward_rates_leave_no_trace_in_any_spelling() -> Outcome {
    let spellings = [
        "\n[rewards.experience]\nmonster_multiplier = 5.0\n",
        "\n[rewards.loot.monsters]\ncommon_chance_multiplier = 1.5\nzen_amount_multiplier = 2.0\n",
        "\n[rewards]\nexperience.monster_multiplier = 5.0\n",
        "\n[rewards]\nloot = { monsters = { zen_amount_multiplier = 2.0, common_chance_multiplier = 1.5 } }\n",
        "\n[rewards.loot]\nmonsters = { zen_amount_multiplier = 2.0 }\n",
    ];
    let world = World::new(SETTINGS)?;
    let before = world.files()?;
    for added in spellings {
        fs::write(world.0.path().join("world.toml"), format!("{SETTINGS}{added}"))?;
        assert_eq!(world.changed(&before)?, Vec::<String>::new(), "{added:?}");
    }
    let leading = format!("rewards.experience.monster_multiplier = 5.0\n{SETTINGS}");
    fs::write(world.0.path().join("world.toml"), leading)?;
    assert_eq!(world.changed(&before)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_changed_rate_in_a_profile_or_the_generation_leaves_no_trace() -> Outcome {
    let world = World::new(SETTINGS)?;
    let before = world.files()?;
    world.edit(PROFILE, "monster_multiplier = 1000.0", "monster_multiplier = 2.0")?;
    world.edit(
        "generation.toml",
        "zen_amount_multiplier = 1.0",
        "zen_amount_multiplier = 7.0",
    )?;
    assert_eq!(world.changed(&before)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn the_module_list_leaves_no_trace_but_its_budgets_do() -> Outcome {
    let world = World::new(SETTINGS)?;
    let before = world.files()?;
    world.edit("world.toml", "modules = []", "modules = [\n    \"welcome\",\n]")?;
    assert_eq!(world.changed(&before)?, Vec::<String>::new());
    world.edit("world.toml", "timeout_ms = 500", "timeout_ms = 900")?;
    assert_eq!(world.changed(&before)?, ["world.toml"]);
    Ok(())
}

#[test]
fn any_other_edit_of_a_mixed_file_shows() -> Outcome {
    for (file, from, to) in [
        ("world.toml", "step_milliseconds = 400", "step_milliseconds = 401"),
        (
            "world.toml",
            "step_milliseconds = 400",
            "step_milliseconds = 400 # tuned",
        ),
        ("world.toml", "\n\n[muna]", "\n\n\n[muna]"),
        (PROFILE, "[rewards.experience]", "# note\n[rewards.experience]"),
    ] {
        let world = World::new(SETTINGS)?;
        let before = world.files()?;
        world.edit(file, from, to)?;
        assert_eq!(world.changed(&before)?, [file], "{to:?}");
    }
    Ok(())
}

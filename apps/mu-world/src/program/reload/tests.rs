//! The order's state machine: losing its task, its world thread or its channel.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use content::FileDigests;
use game::KillRates;
use tokio::time::{sleep, timeout};

use super::*;
use crate::characters::classes::Classes;
use crate::config::{self, Config};
use crate::measurement::new_folder;
use crate::monster_experience::tests::season_one;
use crate::preparation::{PreparedWorld, Snapshot, death_script};
use crate::session::GameServices;
use crate::simulation::Simulation;
use crate::vault_fee::VaultFees;

type TestResult = Result<(), Box<dyn Error>>;

struct Running {
    reloads: Reloads,
    simulation: Option<Simulation>,
}

fn example() -> Result<Config, config::ConfigError> {
    config::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml"))
}

fn revision(number: u64, experience: f64) -> Result<GameRevision, &'static str> {
    Ok(GameRevision {
        number,
        rates: KillRates::new(experience, 1.0, 1.0).ok_or("finite rates")?,
        sources: Vec::new(),
        classes: Classes::from(&[][..]),
        moves: None,
        vault_fees: VaultFees::Default,
        experience: Arc::new(season_one()),
        progression: None,
    })
}

fn running() -> Result<Running, Box<dyn Error>> {
    let config = example()?;
    let PreparedWorld {
        mut generation,
        startup,
        rules,
    } = PreparedWorld::of(&config)?;
    let simulation = Simulation::start(&config, &mut generation, rules.experience_rule())?;
    let published = Published::new(revision(1, 1.0)?);
    Ok(Running {
        reloads: Reloads::new(startup, published, simulation.handle.clone()),
        simulation: Some(simulation),
    })
}

fn candidate(experience: f64) -> Result<Reading, String> {
    let candidate = revision(0, experience)?;
    Ok(Reading::Candidate(
        Box::new(candidate),
        Restart {
            names: Vec::new(),
            keeps_everything: false,
        },
    ))
}

async fn silent(reloads: &mut Reloads) -> bool {
    timeout(Duration::from_millis(200), reloads.answer()).await.is_err()
}

const DEATH_RULE: &str = "generation/scripts/death_zen_loss.luau";
const EXPERIENCE_RULE: &str = "generation/scripts/monster_experience.luau";

/// The example world over its own copy of the generation, with the death Zen rule asked for.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Result<Self, Box<dyn Error>> {
        let folder = Self(new_folder(&std::env::temp_dir(), name)?);
        let repository = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        copy(&repository.join("generations/season-1"), &folder.0.join("generation"))?;
        let example = fs::read_to_string(repository.join("config/mu-world.example.toml"))?;
        let death = format!(
            "\n[death_zen_module]\npath = \"{DEATH_RULE}\"\nmemory_bytes = 1048576\n\
             execution_milliseconds = 1000\nconcurrent_evaluations = 1\nwaiting_evaluations = 1\n"
        );
        let world = example.replace("../generations/season-1", "generation") + &death;
        fs::write(folder.0.join("world.toml"), world)?;
        Ok(folder)
    }

    fn config(&self) -> Result<Config, config::ConfigError> {
        config::load(&self.0.join("world.toml"))
    }

    fn read(&self, file: &str) -> std::io::Result<String> {
        fs::read_to_string(self.0.join(file))
    }

    fn write(&self, file: &str, text: &str) -> std::io::Result<()> {
        fs::write(self.0.join(file), text)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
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
fn a_death_rule_replaced_while_the_world_starts_still_asks_for_a_restart() -> TestResult {
    let folder = Folder::new("mu-reload-death")?;
    let config = folder.config()?;
    let prepared = folder.read(DEATH_RULE)?;
    let rules = GameServices::prepare_rules(&config, &config.database_content()?.generation)?;

    folder.write(DEATH_RULE, &format!("{prepared}-- replaced\n"))?;
    let start = Snapshot::of(config.clone(), FileDigests::default(), false, rules.death_script())?;
    let now = death_script(&config);
    let read = Snapshot::of(config, FileDigests::default(), false, now)?;

    assert_eq!(restart::compare(&start, &read).names, ["death_zen_module"]);
    Ok(())
}

#[test]
fn a_larger_experience_budget_waits_for_a_restart() -> TestResult {
    let folder = Folder::new("mu-reload-budget")?;
    let rule = folder.read(EXPERIENCE_RULE)?;
    let world = folder.read("world.toml")?;
    let started = rule.len() + 8;
    let tight = world.replace("source_bytes = 65536", &format!("source_bytes = {started}"));
    folder.write("world.toml", &tight)?;
    let PreparedWorld { startup, .. } = PreparedWorld::of(&folder.config()?)?;

    folder.write("world.toml", &world)?;
    folder.write(EXPERIENCE_RULE, &format!("{rule}-- longer than the budget allows\n"))?;

    let refused = read::read(&startup).err().ok_or("a refusal")?;
    assert!(refused.contains(&format!("{started}-byte budget")), "{refused}");
    Ok(())
}

#[test]
fn a_reload_prepares_the_points_table_again() -> TestResult {
    let folder = Folder::new("mu-reload-points")?;
    let world = folder.read("world.toml")?;
    let points = "\n[stat_points_module]\npath = \"generation/scripts/points.luau\"\nsource_bytes = 65536\n\
                  memory_bytes = 4194304\nexecution_milliseconds = 2000\npreparation_milliseconds = 60000\n\
                  max_points = 100\n";
    folder.write("world.toml", &(world.clone() + points))?;
    let rule = "generation/scripts/points.luau";
    folder.write(rule, "MUna.on_stat_points(function() return 3 end)")?;
    let PreparedWorld { startup, .. } = PreparedWorld::of(&folder.config()?)?;
    let knight = game::ClassKey("dark_knight".to_owned());
    let points_after_reading = || -> Result<Option<u16>, Box<dyn Error>> {
        let Reading::Candidate(candidate, _) = read::read(&startup)? else {
            return Err("a candidate".into());
        };
        Ok(candidate.progression.and_then(|rules| rules.points_at(&knight, 2)))
    };

    folder.write(rule, "MUna.on_stat_points(function() return 4 end)")?;
    assert_eq!(points_after_reading()?, Some(4));
    folder.write("world.toml", &world)?;
    assert_eq!(points_after_reading()?, Some(5));
    Ok(())
}

#[tokio::test]
async fn a_task_that_stops_without_replying_frees_the_order() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;

    assert_eq!(reloads.begin(|| std::panic::resume_unwind(Box::new(()))), None);
    assert_eq!(
        reloads.answer().await,
        "reload refused: the reload task stopped without replying"
    );
    assert!(!reloads.is_pending());
    Ok(())
}

#[tokio::test]
async fn a_publication_that_won_is_reported_even_when_the_world_is_closing() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;
    reloads.begin(|| candidate(5.0));
    // Sends the candidate and never waits for its channel.
    let Pending::Reading(task) = std::mem::replace(&mut reloads.pending, Pending::Idle) else {
        return Err("a read in progress".into());
    };
    let read = task.await?;
    assert_eq!(reloads.take_reading(read), None);
    while reloads.published.current().number != 2 {
        sleep(Duration::from_millis(10)).await;
    }

    let answer = reloads.close().ok_or("the result of the publication")?;

    assert!(answer.starts_with("reward rates applied previous_xp=1.0 "), "{answer}");
    assert!(answer.contains(" applied_xp=5.0 "), "{answer}");
    assert_eq!(reloads.close(), None);
    Ok(())
}

#[tokio::test]
async fn a_lost_world_thread_waits_for_the_supervisor_to_name_the_cause() -> TestResult {
    for panicked in [true, false] {
        let mut running = running()?;
        let simulation = running.simulation.take().ok_or("a world")?;
        assert!(simulation.stop().await);
        let reloads = &mut running.reloads;
        reloads.begin(|| candidate(5.0));

        assert!(silent(reloads).await);
        let answer = reloads.stop(panicked);

        let refused = "reload refused: the world thread stopped without replying".to_owned();
        assert_eq!(answer, panicked.then_some(refused));
        assert_eq!(reloads.published.current().number, 1);
    }
    Ok(())
}

#[tokio::test]
async fn an_accepted_countdown_cancels_a_read_and_refuses_the_next_order() -> TestResult {
    let mut running = running()?;
    let reloads = &mut running.reloads;
    reloads.begin(|| candidate(5.0));

    let refused = "reload refused: the world is shutting down";
    assert_eq!(reloads.close().as_deref(), Some(refused));
    assert_eq!(reloads.request().as_deref(), Some(refused));
    assert_eq!(reloads.published.current().number, 1);
    Ok(())
}

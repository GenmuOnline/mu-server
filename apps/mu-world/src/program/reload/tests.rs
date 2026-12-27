//! The order's state machine: losing its task, its world thread or its channel.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use content::FileDigests;
use game::KillRates;
use storage::Database;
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

const POINTS_RULE: &str = "generation/scripts/points.luau";
const POINTS_SECTION: &str = "\n[stat_points_module]\npath = \"generation/scripts/points.luau\"\n\
    source_bytes = 65536\nmemory_bytes = 4194304\nexecution_milliseconds = 2000\n\
    preparation_milliseconds = 60000\nmax_points = 100\n";

/// A Dark Knight's points at level 2 and the names of what waits for a restart.
type PointsRead = (Option<u16>, Vec<&'static str>);

/// What a new reading would publish.
fn points_read(startup: &Startup) -> Result<PointsRead, Box<dyn Error>> {
    let Reading::Candidate(candidate, restart) = read::read(startup)? else {
        return Err("a candidate".into());
    };
    let knight = game::ClassKey("dark_knight".to_owned());
    let points = candidate.progression.and_then(|rules| rules.points_at(&knight, 2));
    Ok((points, restart.names))
}

/// A world started with a points rule that gives three.
fn prepared_with_points(folder: &Folder) -> Result<PreparedWorld, Box<dyn Error>> {
    let world = folder.read("world.toml")?;
    folder.write("world.toml", &(world + POINTS_SECTION))?;
    folder.write(POINTS_RULE, "MUna.on_stat_points(function() return 3 end)")?;
    Ok(PreparedWorld::of(&folder.config()?)?)
}

fn started_with_points(folder: &Folder) -> Result<Startup, Box<dyn Error>> {
    Ok(prepared_with_points(folder)?.startup)
}

#[test]
fn a_reload_prepares_the_points_table_again() -> TestResult {
    let folder = Folder::new("mu-reload-points")?;
    let world = folder.read("world.toml")?;
    let startup = started_with_points(&folder)?;

    folder.write(POINTS_RULE, "MUna.on_stat_points(function() return 4 end)")?;
    assert_eq!(points_read(&startup)?, (Some(4), Vec::new()));
    folder.write("world.toml", &world)?;
    assert_eq!(points_read(&startup)?, (Some(5), Vec::new()));
    Ok(())
}

#[test]
fn a_points_module_added_while_running_keeps_everything_for_a_restart() -> TestResult {
    let folder = Folder::new("mu-reload-points-added")?;
    let PreparedWorld { startup, .. } = PreparedWorld::of(&folder.config()?)?;
    let world = folder.read("world.toml")?;
    folder.write("world.toml", &(world + POINTS_SECTION))?;
    folder.write(POINTS_RULE, "error('must not run')")?;
    let profile = "generation/profiles/repack-1.02i.toml";
    let rates = folder.read(profile)?;
    let raised = rates.replace("monster_multiplier = 1000.0", "monster_multiplier = 2000.0");
    assert_ne!(raised, rates);
    folder.write(profile, &raised)?;

    let Reading::Kept(restart) = read::read(&startup)? else {
        return Err("everything kept".into());
    };
    assert_eq!(restart.names, ["stat_points_module"]);
    Ok(())
}

#[test]
fn a_broken_points_rule_refuses_the_whole_reading() -> TestResult {
    let folder = Folder::new("mu-reload-points-broken")?;
    let startup = started_with_points(&folder)?;
    let last_level = "MUna.on_stat_points(function(level_up)
        if level_up.level == 400 then error('broken points') end
        return 3
    end)";
    folder.write(POINTS_RULE, last_level)?;

    let refused = read::read(&startup).err().ok_or("a refusal")?;
    assert!(refused.contains("level 400"), "{refused}");
    assert!(refused.contains("broken points"), "{refused}");
    Ok(())
}

#[test]
fn a_changed_points_budget_waits_for_a_restart_and_the_running_one_applies() -> TestResult {
    let folder = Folder::new("mu-reload-points-limit")?;
    let startup = started_with_points(&folder)?;
    let world = folder.read("world.toml")?;
    // The new limit would refuse the three points of the rule.
    let lowered = world.replace("max_points = 100", "max_points = 2");
    assert_ne!(lowered, world);
    folder.write("world.toml", &lowered)?;

    assert_eq!(points_read(&startup)?, (Some(3), vec!["stat_points_module"]));
    Ok(())
}

#[tokio::test]
async fn reloading_unedited_files_with_a_points_rule_changes_nothing() -> TestResult {
    let folder = Folder::new("mu-reload-unedited")?;
    let PreparedWorld {
        mut generation,
        rules,
        startup,
    } = prepared_with_points(&folder)?;
    let config = folder.config()?;
    let simulation = Simulation::start(&config, &mut generation, rules.experience_rule())?;
    // Only the services of a start build its first revision; nothing here reaches a database.
    let database = Database::connect_lazy("postgres://nobody@127.0.0.1:1/mu", (&config.database).into())?;
    let game = GameServices::new(&config, &generation, database, simulation.handle.clone(), rules)?;
    let mut reloads = Reloads::new(startup, game.published(), simulation.handle.clone());

    assert_eq!(reloads.request(), None);
    let answer = timeout(Duration::from_secs(30), reloads.answer()).await?;
    assert_eq!(answer, report::UNCHANGED);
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

type LimitEdit = (&'static str, &'static str, &'static str, &'static str);

const LIMIT_EDITS: [LimitEdit; 3] = [
    (
        "settings.toml",
        "birth_attempts = 100",
        "birth_attempts = 1",
        "generation",
    ),
    (
        "generation/content/wear.toml",
        "periodic_points = 1",
        "periodic_points = 565",
        "generation",
    ),
    (
        "world.toml",
        "receipt_resend_seconds = 43195",
        "receipt_resend_seconds = 240",
        "presence",
    ),
];

fn change_limit(folder: &Folder, (file, old, new, _): LimitEdit) -> Result<String, Box<dyn Error>> {
    let before = folder.read(file)?;
    let after = before.replacen(old, new, 1);
    assert_ne!(after, before, "{file} does not declare {old}");
    folder.write(file, &after)?;
    Ok(before)
}

fn limit_folder() -> Result<Folder, Box<dyn Error>> {
    let folder = Folder::new("mu-reload-combat-limits")?;
    let config = folder
        .read("world.toml")?
        .replace("[world]", "[world]\ncontent_settings = 'settings.toml'");
    let config = config
        .replace("# receipt_resend_seconds = 43195", "receipt_resend_seconds = 43195")
        .replace("receipt_resend_seconds = 43200", "receipt_resend_seconds = 43195");
    folder.write("world.toml", &config)?;
    folder.write("settings.toml", "[monsters]\nbirth_attempts = 100\n")?;
    Ok(folder)
}

struct LimitWorld {
    reloads: Reloads,
    simulation: Simulation,
    config: Config,
    generation: content::Generation,
}

fn start_limits(folder: &Folder) -> Result<LimitWorld, Box<dyn Error>> {
    let config = folder.config()?;
    let PreparedWorld {
        generation,
        startup,
        rules,
    } = PreparedWorld::of(&config)?;
    let mut live_copy = generation.clone();
    let simulation = Simulation::start(&config, &mut live_copy, rules.experience_rule())?;
    let database = Database::connect_lazy("postgres://nobody@127.0.0.1:1/mu", (&config.database).into())?;
    let game = GameServices::new(&config, &live_copy, database, simulation.handle.clone(), rules)?;
    let reloads = Reloads::new(startup, game.published(), simulation.handle.clone());
    Ok(LimitWorld {
        reloads,
        simulation,
        config,
        generation,
    })
}

fn observed_birth(config: &Config, generation: &mut content::Generation) -> Result<usize, Box<dyn Error>> {
    use game::{Arrival, Cell, ClassKey, Direction, MapNumber, Spawn, SpawnFacing, Terrain};

    let number = MapNumber(0);
    let blocked = Cell { x: 100, y: 100 };
    let open = Cell { x: 101, y: 100 };
    let mut terrain = Box::new([0; 65_536]);
    terrain[100 * 256 + 100] = 4;
    let map = generation.maps.get_mut(&number).ok_or("no Lorencia")?;
    map.terrain = Terrain::new(terrain);
    generation.npcs.clear();
    let kind = crate::test_monsters::bull_fighter();
    generation.spawns = vec![Spawn {
        id: None,
        monster: kind.key.clone(),
        map: number,
        start: blocked,
        end: open,
        distance: 5,
        facing: SpawnFacing::from(0),
        count: std::num::NonZeroU16::MIN,
        life: None,
        respawn: None,
    }];
    generation.monsters = vec![kind];
    let mut dice = crate::dice::SystemDice::from_system()?;
    dice.script([(2, 0), (1, 0), (2, 1), (1, 0)]);
    let mut world = crate::simulation::populated_world(config, generation, &mut dice)?;
    let arrival = Arrival {
        name: "Observer".into(),
        class: ClassKey("dark_knight".into()),
        map: number,
        cell: open,
        facing: Direction::South,
    };
    let player = world
        .enter(arrival, &mut Vec::new())
        .map_err(|error| error.to_string())?;
    Ok(world.monster_sightings(player).len())
}

fn observed_limits(config: &Config, mut generation: content::Generation) -> Result<(usize, u8, u64), Box<dyn Error>> {
    let mut durability = 22;
    let mut ledger = crate::wear::Ledger::default();
    let wear = &generation.wear.as_ref().ok_or("no wear rules")?.wear;
    ledger.wear_periodically(wear, 7_u8, &mut durability);
    let resend = crate::presence::PresenceLimits::from(config).receipt_resend.as_secs();
    Ok((observed_birth(config, &mut generation)?, durability, resend))
}

#[tokio::test]
async fn each_combat_limit_edit_is_reported_and_takes_effect_after_restart() -> TestResult {
    let folder = limit_folder()?;
    let LimitWorld {
        mut reloads,
        simulation: running,
        config,
        generation,
    } = start_limits(&folder)?;
    assert_eq!(observed_limits(&config, generation)?, (1, 22, 43_195));
    for edit @ (file, _, _, section) in LIMIT_EDITS {
        let before = change_limit(&folder, edit)?;
        assert_eq!(reloads.request(), None);
        let answer = timeout(Duration::from_secs(30), reloads.answer()).await?;
        assert_eq!(answer, format!("{}\nrestart to apply: {section}", report::UNCHANGED));
        folder.write(file, &before)?;
    }

    for edit in LIMIT_EDITS {
        change_limit(&folder, edit)?;
    }
    assert!(running.stop().await);
    let LimitWorld {
        simulation: restarted,
        config,
        generation,
        ..
    } = start_limits(&folder)?;

    assert_eq!(observed_limits(&config, generation)?, (0, 21, 240));
    assert!(restarted.stop().await);
    Ok(())
}

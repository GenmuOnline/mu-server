//! The experience adapter as the benchmarks call it; no part of the server's interface.

use std::collections::BTreeMap;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Contribution, Dice, Direction, Fact, Kill, MapNumber, MapRules, MonsterKind,
    PlayerId, ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
};

use crate::config::MonsterExperienceLimits;
use crate::monster_experience::{ExperienceRequest, MonsterExperienceRule, Participant};

/// The class keys of the repository's generation.
const CLASSES: [&str; 5] = [
    "dark_wizard",
    "dark_knight",
    "fairy_elf",
    "magic_gladiator",
    "dark_lord",
];
const HOME: Cell = Cell { x: 100, y: 100 };
const LIFE: u32 = 120;

/// Every raw draw is the lowest one, so that runs repeat.
struct Lowest;

impl Dice for Lowest {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

/// A folder that did not exist before this call, so that removing it takes nothing else.
pub fn new_folder(root: &Path, name: &str) -> std::io::Result<PathBuf> {
    for attempt in 0..100 {
        let folder = root.join(format!("{name}-{}-{attempt}", std::process::id()));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// A compiled and validated rule.
pub struct Rule(MonsterExperienceRule);

/// The facts of one death, ready to be lent.
pub struct Death(ExperienceRequest);

impl Rule {
    /// Reads, compiles and validates the rule of a generation, as the world does at startup.
    pub fn load(generation: &Path, budget: &MonsterExperienceLimits) -> Result<Self, String> {
        let classes = CLASSES.map(String::from).into();
        MonsterExperienceRule::load(generation, budget, classes)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    /// One evaluation in a fresh VM; returns how many shares it proposed.
    pub fn evaluate(&self, death: &Death) -> Result<usize, String> {
        self.0
            .evaluate(&death.0, &mut Lowest)
            .map(|proposal| proposal.shares.len())
            .map_err(|error| error.to_string())
    }
}

impl Death {
    /// A death by `contributors` players, the first `members` of whom form the party.
    pub fn new(contributors: usize, members: Option<usize>) -> Result<Self, String> {
        let (mut kill, players) = confirmed_death(contributors)?;
        kill.mode = members.map_or(ShareMode::Individual, |_| ShareMode::Party);
        let damage = LIFE / u32::try_from(contributors).map_err(|error| error.to_string())?;
        kill.contributions = players.iter().map(|&player| Contribution { player, damage }).collect();
        let people: Vec<_> = players.iter().zip(0..).map(participant).collect();
        let party = players.get(..members.unwrap_or(0)).ok_or("more members than players")?;
        ExperienceRequest::new(&kill, &people, party)
            .map(Self)
            .map_err(|error| error.to_string())
    }

    /// Bytes of the data a queued job carries, not counting the shared rule.
    pub fn lent_bytes(&self) -> usize {
        self.0.lent_bytes()
    }
}

/// The smallest VM memory budget with which the rule both loads and evaluates this death.
pub fn minimum_memory(generation: &Path, budget: &MonsterExperienceLimits, death: &Death) -> Result<usize, String> {
    let fits = |bytes: usize| {
        let Some(memory_bytes) = std::num::NonZeroUsize::new(bytes) else {
            return false;
        };
        let narrow = MonsterExperienceLimits {
            memory_bytes,
            ..budget.clone()
        };
        Rule::load(generation, &narrow).is_ok_and(|rule| rule.evaluate(death).is_ok())
    };
    let (mut too_small, mut enough) = (0, budget.memory_bytes.get());
    if !fits(enough) {
        return Err("the rule does not fit its own budget".to_owned());
    }
    while enough - too_small > 1_024 {
        let middle = too_small.midpoint(enough);
        if fits(middle) {
            enough = middle;
        } else {
            too_small = middle;
        }
    }
    Ok(enough)
}

fn participant((&player, ordinal): (&PlayerId, u16)) -> Participant {
    // Levels and the three classes of a trio, repeated, so that the rule walks every branch.
    let class = ["dark_wizard", "dark_knight", "fairy_elf"][usize::from(ordinal % 3)];
    Participant {
        player,
        level: NonZeroU16::MIN.saturating_add(ordinal % 30),
        class: ClassKey(class.into()),
    }
}

/// A real death in a world with one monster, struck down by the first of `players`.
fn confirmed_death(players: usize) -> Result<(Kill, Vec<PlayerId>), String> {
    let mut world = one_monster()?;
    let mut facts = Vec::new();
    let players = (0..players)
        .map(|_| world.enter(hero(), &mut facts).map_err(|error| format!("{error:?}")))
        .collect::<Result<Vec<_>, _>>()?;
    let first = *players.first().ok_or("a death needs a player")?;
    let index = world
        .monster_sightings(first)
        .first()
        .ok_or("no monster in view")?
        .index;
    let target = world.monster_at(first, index).ok_or("the monster is gone")?;
    let strike = Strike {
        attacker: first,
        level: 1,
        mode: ShareMode::Individual,
        damage: LIFE,
    };
    world
        .strike_monster(target, strike, Duration::ZERO, &mut facts)
        .map_err(|error| format!("{error:?}"))?;
    let kill = facts.into_iter().find_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill),
        _ => None,
    });
    Ok((kill.ok_or("the blow did not kill")?, players))
}

fn hero() -> Arrival {
    Arrival {
        name: "Hero".into(),
        class: ClassKey("dark_knight".into()),
        map: MapNumber(0),
        cell: HOME,
        facing: Direction::South,
    }
}

fn one_monster() -> Result<World, String> {
    let rules = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(
        BTreeMap::from([(MapNumber(0), rules)]),
        game::HitRules {
            lucky_hit_percent: 0,
            lucky_damage_percent: 0,
            excellent_extra_percent: 0,
        },
        measure_engagement(),
    );
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MapNumber(0),
        start: HOME,
        end: HOME,
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    world
        .set_monsters(&[bull_fighter()], &[spawn], &mut Lowest, measurement_limits())
        .map_err(|error| format!("{error:?}"))?;
    Ok(world)
}

fn bull_fighter() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN.saturating_add(LIFE - 1),
        min_damage: 19,
        max_damage: 26,
        defense: 6,
        magic_defense: 0,
        accuracy: 30,
        evasion: 6,
        move_range: 3,
        attack_type: 0,
        attack_range: NonZeroU8::MIN.get(),
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(10),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 5,
        skill: 0,
        resistances: [0; 4],
    }
}

fn measurement_limits() -> game::MonsterLimits {
    game::MonsterLimits {
        birth_attempts: std::num::NonZeroU16::MIN,
        pending_messages: NonZeroU8::MIN,
    }
}

#[cfg(test)]
mod tests {
    use super::new_folder;

    #[test]
    fn a_folder_left_behind_is_never_reused() {
        let root = std::env::temp_dir();
        let left = new_folder(&root, "mu-measurement-test").expect("a folder");
        std::fs::write(left.join("witness"), "kept").expect("a file");

        let next = new_folder(&root, "mu-measurement-test").expect("another folder");

        assert_ne!(next, left);
        std::fs::remove_dir_all(&next).expect("remove its own");
        assert_eq!(
            std::fs::read_to_string(left.join("witness")).expect("still there"),
            "kept"
        );
        std::fs::remove_dir_all(&left).expect("clean up");
    }
}

fn measure_engagement() -> game::engagement::EngagementRules {
    game::engagement::EngagementRules {
        noticed_turns: std::num::NonZeroU8::MIN,
        hit_turns: std::num::NonZeroU8::MIN,
        blocked_turns: std::num::NonZeroU8::MIN,
        flee_turns: std::num::NonZeroU8::MIN,
        interrupted_turns: std::num::NonZeroU8::MIN,
        rest_one_in: std::num::NonZeroU32::MIN,
        summon_neighbor_one_in: std::num::NonZeroU32::MIN,
        interrupt_min_damage: std::num::NonZeroU32::MIN,
        interrupt_one_in: std::num::NonZeroU32::MIN,
    }
}

use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroU32, NonZeroUsize};
use std::time::Duration;

use game::{
    Arrival, Cell, ClassKey, Direction, ExperienceAnswer, ExperienceWaiting, Fact, Kill, KillRates, MapNumber,
    MapRules, PlayerId, Progress, Recipient, ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
};

use super::{Config, Scratch, example_config, within_outer_timeout};
use crate::monster_experience::{ExperienceRequest, Participant};
use crate::preparation::PreparedWorld;

const RULE_PATH: &str = "scripts/monster_experience.luau";

/// One share for each recipient of either division, as the contract asks.
const VALID_PROPOSAL: &str = "local party = kill.mode == 'party'
    local shares = {}
    for _, member in if party then kill.party_members else kill.contributions do
        shares[#shares + 1] = { recipient = member.recipient, base_experience = 1 }
    end
    return { shares = shares, party_total = if party then 1 else nil }";

fn world_with_rule(name: &str, source: &str) -> (Scratch, Config) {
    let scratch = Scratch::with_scripts(name);
    scratch.write(RULE_PATH, source);
    let mut config = example_config();
    config.world.generation = scratch.0.clone();
    config.commands.movement = None;
    config.limits.monster_experience.execution_milliseconds = 2_000.try_into().unwrap();
    (scratch, config)
}

fn startup_error(config: &Config) -> Option<String> {
    let generation = config.load_generation().expect("valid generation");
    crate::session::GameServices::prepare_rules(config, &generation).err()
}

/// A rule that does `first` and then answers properly.
fn rule(first: &str) -> String {
    format!("MUna.on_monster_experience(function(kill, classes)\n{first}\n{VALID_PROPOSAL}\nend)\n")
}

fn assert_names(error: &str, details: &[&str]) {
    for detail in details {
        assert!(error.contains(detail), "missing {detail:?} in {error}");
    }
}

#[test]
fn the_startup_samples_are_a_bull_fighter_felled_alone_and_by_a_pair() {
    let source = rule(
        "assert(kill.monster_level == 6 and kill.monster_max_life == 120)
        if kill.mode == 'individual' then
            local hero = kill.contributions[1]
            assert(#kill.contributions == 1 and #kill.party_members == 0)
            assert(hero.level == 1 and hero.damage == 120 and kill.finisher_level == 1)
            assert(kill:roll_for(hero.recipient) == 0)
        else
            assert(#kill.contributions == 2 and #kill.party_members == 2)
            local damage = 0
            for _, hero in kill.contributions do damage += hero.damage end
            assert(damage == 120 and kill.finisher_level == 10)
            for _, member in kill.party_members do assert(member.level == 10) end
            assert(kill:party_roll() == 0)
        end",
    );
    let (_scratch, config) = world_with_rule("experience-samples", &source);
    assert_eq!(startup_error(&config), None);
}

#[test]
fn a_formula_that_fails_only_the_individual_sample_keeps_the_world_closed() {
    let source = rule("if kill.mode == 'individual' then error('no solo today') end");
    let (_scratch, config) = world_with_rule("experience-solo-fails", &source);
    let error = startup_error(&config).expect("the individual sample fails");
    assert_names(
        &error,
        &[
            "monster experience: profile repack-1.02i: ",
            "individual sample: ",
            "call: ",
            "monster_experience.luau:2:",
            "no solo today",
        ],
    );
}

#[test]
fn a_formula_that_fails_only_the_party_sample_keeps_the_world_closed() {
    let source = rule("if kill.mode == 'party' then error('no party today') end");
    let (_scratch, config) = world_with_rule("experience-party-fails", &source);
    let error = startup_error(&config).expect("the party sample fails");
    assert_names(&error, &["party sample: ", "call: ", "no party today"]);
}

#[test]
fn a_sample_without_a_share_for_its_player_keeps_the_world_closed() {
    let source = rule("if kill.mode == 'individual' then return { shares = {} } end");
    let (_scratch, config) = world_with_rule("experience-no-share", &source);
    let error = startup_error(&config).expect("a player has no share");
    assert_names(&error, &["individual sample: ", "decode: "]);
}

#[test]
fn a_party_sample_without_its_total_keeps_the_world_closed() {
    let source = rule(
        "if kill.mode == 'party' then
            return { shares = { { recipient = 1, base_experience = 1 }, { recipient = 2, base_experience = 1 } } }
        end",
    );
    let (_scratch, config) = world_with_rule("experience-no-total", &source);
    let error = startup_error(&config).expect("the party has no total");
    assert_names(&error, &["party sample: ", "decode: ", "party_total"]);
}

#[test]
fn an_endless_individual_call_names_the_time_limit() {
    let source = rule("if kill.mode == 'individual' then while true do end end");
    let (_scratch, config) = world_with_rule("experience-loops", &source);
    let error = within_outer_timeout(move || startup_error(&config)).expect("the sample never ends");
    assert_names(
        &error,
        &[
            "monster_experience.luau",
            "individual sample: ",
            "call: ",
            "(limits.monster_experience.execution_milliseconds = 2000)",
        ],
    );
}

#[test]
fn a_party_call_out_of_memory_names_the_memory_limit() {
    let source = rule("if kill.mode == 'party' then local text = 'x' for _ = 1, 40 do text = text .. text end end");
    let (_scratch, mut config) = world_with_rule("experience-memory", &source);
    config.limits.monster_experience.memory_bytes = 1_048_576.try_into().unwrap();
    let error = startup_error(&config).expect("the sample outgrows its memory");
    assert_names(
        &error,
        &[
            "monster_experience.luau",
            "party sample: ",
            "call: ",
            "(limits.monster_experience.memory_bytes = 1048576)",
        ],
    );
}

#[test]
fn an_endless_registration_names_the_time_limit() {
    let (_scratch, config) = world_with_rule("experience-load-loops", "while true do end");
    let error = within_outer_timeout(move || startup_error(&config)).expect("the module never registers");
    assert_names(
        &error,
        &[
            "profile repack-1.02i: ",
            "load: ",
            "(limits.monster_experience.execution_milliseconds = 2000)",
        ],
    );
}

#[test]
fn a_syntax_error_names_the_profile_and_the_line() {
    let (_scratch, config) = world_with_rule("experience-syntax", "-- one\n-- two\nlocal =");
    let error = startup_error(&config).expect("the module does not compile");
    assert_names(
        &error,
        &["profile repack-1.02i: ", "monster_experience.luau:3:", "(compile): "],
    );
}

#[test]
fn a_formula_over_its_source_budget_names_that_limit() {
    let (_scratch, mut config) = world_with_rule("experience-oversized", &rule(""));
    config.limits.monster_experience.source_bytes = 16.try_into().unwrap();
    let error = startup_error(&config).expect("the source does not fit");
    assert_names(
        &error,
        &[
            "monster_experience.luau",
            "(limits.monster_experience.source_bytes = 16)",
        ],
    );
}

/// Every draw is zero, so the expected experience is the base of the formula.
struct ZeroDraw;

impl game::Dice for ZeroDraw {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

/// A level 1 knight fells a Bull Fighter alone, in a world with nothing but that monster.
fn felled_bull_fighter(world: &mut World) -> (Kill, PlayerId) {
    let home = Cell { x: 100, y: 100 };
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MapNumber(0),
        start: home,
        end: home,
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    // The database generation leaves monsters to the database, so the files supply this one.
    let monsters = example_config().load_generation().expect("season 1").monsters;
    let Ok(_) = world.set_monsters(
        &monsters,
        &[spawn],
        &mut ZeroDraw,
        crate::test_monsters::monster_limits(),
    ) else {
        panic!("invalid spawn");
    };
    let mut facts = Vec::new();
    let arrival = Arrival {
        name: "Hero".into(),
        class: ClassKey("dark_knight".into()),
        map: MapNumber(0),
        cell: home,
        facing: Direction::South,
    };
    let player = world.enter(arrival, &mut facts).expect("room for the player");
    let progress = Progress {
        level: 1,
        experience: 0,
        unspent_stat_points: 0,
    };
    assert!(world.set_progress(player, progress));
    let index = world.monster_sightings(player)[0].index;
    let strike = Strike {
        attacker: player,
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    let target = world.monster_at(player, index).expect("alive");
    world
        .strike_monster(target, strike, Duration::ZERO, &mut facts)
        .expect("a lethal blow");
    let kill = facts.into_iter().find_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill),
        _ => None,
    });
    (kill.expect("a death"), player)
}

/// An empty map with the reward rates and progression of the prepared world.
fn field_of(prepared: &PreparedWorld) -> World {
    let rules = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(
        BTreeMap::from([(MapNumber(0), rules)]),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    let rules = prepared.generation.game_rules();
    let rates = KillRates::new(
        rules.rewards.monster_experience_multiplier.get(),
        rules.rewards.common_chance_multiplier.get(),
        rules.rewards.zen_amount_multiplier.get(),
    )
    .expect("valid rates");
    world.set_kill_rates(rates);
    let waiting = ExperienceWaiting {
        capacity: NonZeroUsize::MIN,
        wait: Duration::from_secs(1),
    };
    world.set_progression_rules(rules.progression.clone().expect("progression"), waiting);
    world
}

fn experience_for_a_bull_fighter(config: &Config) -> u64 {
    let prepared = PreparedWorld::of(config).expect("the world opens");
    let mut world = field_of(&prepared);
    let (kill, player) = felled_bull_fighter(&mut world);
    assert!((kill.rates.monster_experience_multiplier() - 1.0).abs() < f64::EPSILON);
    let hero = Participant {
        player,
        level: NonZeroU16::MIN,
        class: ClassKey("dark_knight".into()),
    };
    let request = ExperienceRequest::new(&kill, &[hero], &[]).expect("a known player");
    let proposal = prepared
        .rules
        .experience_rule()
        .evaluate(&request, &mut ZeroDraw)
        .expect("a proposal");
    let answer = ExperienceAnswer {
        party: &[],
        proposal: &proposal,
        recipients: &[Recipient {
            player,
            level: 1,
            vip_bonus_percent: 0,
        }],
    };
    world
        .apply_experience(&kill, answer, Duration::ZERO, &mut Vec::new())
        .expect("the experience is granted");
    world.progress(player).expect("in the world").experience
}

#[test]
fn a_bull_fighter_is_worth_what_the_formula_read_at_startup_says() {
    let bundled = example_config().world.generation.join(RULE_PATH);
    let real = std::fs::read_to_string(bundled).expect("read the bundled formula");
    let term = "(monster + 10) * monster // 4";
    assert!(real.contains(term), "the formula is written another way");
    let edited = real.replace(term, "(monster + 14) * monster // 4");

    for (name, source, experience) in [("experience-real", real, 24), ("experience-edited", edited, 30)] {
        let (scratch, mut config) = world_with_rule(name, &source);
        // The copied profile multiplies experience by 1000; the world sets it back, with no kits.
        scratch.write("world-settings.toml", "rewards.experience.monster_multiplier = 1.0");
        config.world.content_settings = Some(scratch.0.join("world-settings.toml"));

        assert_eq!(experience_for_a_bull_fighter(&config), experience, "{name}");
    }
}

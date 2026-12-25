use super::{Config, Scratch, example_config};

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
    let (_scratch, mut config) = world_with_rule("experience-loops", &source);
    config.limits.monster_experience.execution_milliseconds = 200.try_into().unwrap();
    let error = startup_error(&config).expect("the sample never ends");
    assert_names(
        &error,
        &[
            "monster_experience.luau",
            "individual sample: ",
            "call: ",
            "(limits.monster_experience.execution_milliseconds = 200)",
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
    let (_scratch, mut config) = world_with_rule("experience-load-loops", "while true do end");
    config.limits.monster_experience.execution_milliseconds = 200.try_into().unwrap();
    let error = startup_error(&config).expect("the module never registers");
    assert_names(
        &error,
        &[
            "profile repack-1.02i: ",
            "load: ",
            "(limits.monster_experience.execution_milliseconds = 200)",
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

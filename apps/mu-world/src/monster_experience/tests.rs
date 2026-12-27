use std::collections::{BTreeMap, VecDeque};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::{Path, PathBuf};
use std::time::Duration;

use game::{
    Arrival, Attribute, Cell, ClassKey, Contribution, Dice, Direction, ExperienceProposal, ExperienceShare, Fact,
    Finisher, Kill, MapNumber, MapRules, MonsterKind, PlayerId, ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
};

use super::request::{Participant, RequestError};
use super::{EvaluationError, ExperienceRequest, MonsterExperienceRule, answer};
use crate::config::MonsterExperienceLimits;
use crate::measurement::new_folder;
use muna::{ExperienceRecipient, MonsterExperienceProposal};

/// Raw draws in the order the rule must ask for them.
struct Scripted(VecDeque<u32>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = u32>) -> Self {
        Self(rolls.into_iter().collect())
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        assert_eq!(sides.get(), 32_768, "sides of the draw");
        self.0.pop_front().expect("a draw the test did not expect")
    }
}

fn budget() -> MonsterExperienceLimits {
    MonsterExperienceLimits {
        execution_milliseconds: NonZeroU64::new(5_000).expect("positive"),
        ..MonsterExperienceLimits::default()
    }
}

pub(crate) fn season_one() -> MonsterExperienceRule {
    let generation = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    MonsterExperienceRule::load(&generation, &budget(), classes()).expect("the rule of the repository")
}

fn classes() -> Vec<String> {
    ["dark_wizard", "dark_knight", "fairy_elf"].map(String::from).into()
}

/// A generation folder holding one rule of the test's own.
struct Generation(PathBuf);

impl Generation {
    fn new(name: &str, source: &str) -> Self {
        let root = std::env::temp_dir();
        let folder = new_folder(&root, &format!("mu-experience-{name}")).expect("scratch folder");
        std::fs::create_dir(folder.join("scripts")).expect("scripts folder");
        std::fs::write(folder.join("scripts/monster_experience.luau"), source).expect("scratch rule");
        Self(folder)
    }
}

impl Drop for Generation {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn custom(
    name: &str,
    body: &str,
    budget: &MonsterExperienceLimits,
) -> Result<MonsterExperienceRule, String> {
    let source = format!("MUna.on_monster_experience(function(kill, classes)\n{body}\nend)\n");
    let generation = Generation::new(name, &source);
    MonsterExperienceRule::load(&generation.0, budget, classes()).map_err(|error| error.to_string())
}

/// A rule that never ends: it registers with the patient budget and only evaluations get a short one.
pub(crate) fn endless(name: &str) -> MonsterExperienceRule {
    let mut rule = custom(name, "while true do end", &budget()).expect("registration ends");
    rule.budget.execution_milliseconds = NonZeroU64::new(200).expect("positive");
    rule
}

#[test]
fn a_scratch_generation_leaves_an_earlier_folder_alone() {
    let name = format!("mu-experience-kept-{}-0", std::process::id());
    let earlier = std::env::temp_dir().join(name);
    std::fs::create_dir(&earlier).expect("an earlier folder");
    std::fs::write(earlier.join("witness"), "kept").expect("its file");

    drop(Generation::new("kept", "return"));

    let witness = std::fs::read_to_string(earlier.join("witness"));
    std::fs::remove_dir_all(&earlier).expect("cleanup");
    assert_eq!(witness.expect("the earlier file survives"), "kept");
}

fn field_of(monster: MonsterKind) -> World {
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
    let spawn = Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MapNumber(0),
        start: Cell { x: 100, y: 100 },
        end: Cell { x: 100, y: 100 },
        distance: 5,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::MIN,
        life: None,
        respawn: None,
    };
    let Ok(_) = world.set_monsters(
        &[monster],
        &[spawn],
        &mut Scripted::new([]),
        crate::test_monsters::monster_limits(),
    ) else {
        panic!("invalid spawn");
    };
    world
}

fn arrival(cell: Cell) -> Arrival {
    Arrival {
        name: "Hero".into(),
        class: ClassKey("dark_knight".into()),
        map: MapNumber(0),
        cell,
        facing: Direction::South,
    }
}

/// A confirmed death by one player, with as many others in the world.
fn confirmed_death(players: usize) -> (Kill, Vec<PlayerId>) {
    let home = Cell { x: 100, y: 100 };
    let mut world = field_of(bull_fighter());
    let mut facts = Vec::new();
    let players: Vec<_> = (0..players)
        .map(|_| world.enter(arrival(home), &mut facts).expect("room for the player"))
        .collect();
    let index = world.monster_sightings(players[0])[0].index;
    let target = world.monster_at(players[0], index).expect("alive");
    let strike = Strike {
        attacker: players[0],
        level: 1,
        mode: ShareMode::Individual,
        damage: 120,
    };
    world
        .strike_monster(target, strike, Duration::ZERO, &mut facts)
        .expect("a lethal blow");
    let kill = facts.into_iter().find_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill),
        _ => None,
    });
    (kill.expect("a death"), players)
}

fn bull_fighter() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::new(120).expect("positive"),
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

/// A player of the fixture: level, class and damage done.
#[derive(Clone, Copy)]
struct Hero {
    level: u16,
    class: &'static str,
    damage: u32,
}

fn knight(level: u16, damage: u32) -> Hero {
    Hero {
        level,
        class: "dark_knight",
        damage,
    }
}

struct Death {
    monster_level: u16,
    max_life: u32,
    finisher_level: u16,
}

const BULL_FIGHTER: Death = Death {
    monster_level: 6,
    max_life: 120,
    finisher_level: 1,
};

/// Everyone who did damage contributes; `party` names the positions of the eligible members.
fn request(death: &Death, heroes: &[Hero], party: Option<&[usize]>) -> (ExperienceRequest, Vec<PlayerId>) {
    // The last player is the finisher and takes no part unless the test lists them.
    let (mut kill, players) = confirmed_death(heroes.len() + 1);
    kill.monster_level = death.monster_level;
    kill.max_life = NonZeroU32::new(death.max_life).expect("positive life");
    kill.finisher = Finisher {
        player: players[heroes.len()],
        level: death.finisher_level,
        summoned: false,
        zen_bonus_percent: 0,
    };
    kill.mode = party.map_or(ShareMode::Individual, |_| ShareMode::Party);
    kill.contributions = players
        .iter()
        .zip(heroes)
        .filter(|(_, hero)| hero.damage > 0)
        .map(|(&player, hero)| Contribution {
            player,
            damage: hero.damage,
        })
        .collect();
    let people: Vec<_> = players
        .iter()
        .zip(heroes)
        .map(|(&player, hero)| Participant {
            player,
            level: NonZeroU16::new(hero.level).expect("positive level"),
            class: ClassKey(hero.class.into()),
        })
        .collect();
    let members: Vec<_> = party.unwrap_or_default().iter().map(|&at| players[at]).collect();
    let request = ExperienceRequest::new(&kill, &people, &members).expect("complete facts");
    (request, players)
}

fn propose(
    rule: &MonsterExperienceRule,
    request: &ExperienceRequest,
    rolls: impl IntoIterator<Item = u32>,
) -> Result<ExperienceProposal, String> {
    let mut dice = Scripted::new(rolls);
    let proposal = rule.evaluate(request, &mut dice).map_err(|error| error.to_string());
    assert!(proposal.is_err() || dice.0.is_empty(), "draws left over: {:?}", dice.0);
    proposal
}

fn bases(proposal: &ExperienceProposal) -> Vec<u64> {
    proposal.shares.iter().map(|share| share.base_experience).collect()
}

fn solo(death: &Death, heroes: &[Hero], rolls: impl IntoIterator<Item = u32>) -> Vec<u64> {
    let (request, players) = request(death, heroes, None);
    let proposal = propose(&season_one(), &request, rolls).expect("a proposal");
    let recipients: Vec<_> = proposal.shares.iter().map(|share| share.recipient).collect();
    assert_eq!(recipients, players[..heroes.len()]);
    assert_eq!(proposal.party_total, None);
    bases(&proposal)
}

fn party(death: &Death, heroes: &[Hero], rolls: impl IntoIterator<Item = u32>) -> (Option<u64>, Vec<u64>) {
    let members: Vec<_> = (0..heroes.len()).collect();
    let (request, _) = request(death, heroes, Some(&members));
    let proposal = propose(&season_one(), &request, rolls).expect("a proposal");
    (proposal.party_total, bases(&proposal))
}

#[test]
fn solo_shares_follow_damage_level_and_independent_rolls() {
    assert_eq!(solo(&BULL_FIGHTER, &[knight(1, 120)], [0]), [24]);
    assert_eq!(solo(&BULL_FIGHTER, &[knight(1, 120)], [11]), [35]);
    assert_eq!(solo(&BULL_FIGHTER, &[knight(30, 120)], [0]), [12]);
    assert_eq!(solo(&BULL_FIGHTER, &[knight(1, 60)], [0]), [12]);
    assert_eq!(solo(&BULL_FIGHTER, &[knight(1, 60), knight(1, 60)], [0, 11]), [12, 17]);
    let spider = Death {
        monster_level: 2,
        max_life: 40,
        finisher_level: 1,
    };
    assert_eq!(solo(&spider, &[knight(1, 40)], [0]), [6]);
}

#[test]
fn the_share_is_divided_by_the_life_of_that_appearance() {
    let tougher = Death {
        max_life: 240,
        ..BULL_FIGHTER
    };
    assert_eq!(solo(&tougher, &[knight(1, 120)], [0]), [12]);
}

#[test]
fn a_share_stays_exact_when_damage_times_total_passes_two_to_the_fifty_third() {
    // Total 1,249,325,000; the exact quotient falls one part short of the next whole number.
    let giant = Death {
        monster_level: 50_000,
        max_life: 4_294_967_293,
        finisher_level: 1,
    };
    assert_eq!(solo(&giant, &[knight(1, 836_235_562)], [0]), [243_245_156]);
}

#[test]
fn experience_rolls_only_when_the_half_base_is_positive() {
    let weakest = Death {
        monster_level: 1,
        ..BULL_FIGHTER
    };
    assert_eq!(solo(&weakest, &[knight(100, 120)], []), [0]);
    assert_eq!(solo(&weakest, &[knight(1, 120)], [32_767]), [2]);
    for (monster_level, base) in [(64, 1_184), (65, 1_234)] {
        let death = Death {
            monster_level,
            ..BULL_FIGHTER
        };
        assert_eq!(solo(&death, &[knight(10, 120)], [0]), [base], "monster {monster_level}");
    }
}

#[test]
fn a_party_uses_the_finisher_level_even_without_a_share() {
    let pair = [knight(10, 60), knight(10, 60)];
    for (finisher_level, total, part) in [(10, 1_416, 849), (20, 1_414, 848)] {
        let death = Death {
            monster_level: 65,
            finisher_level,
            ..BULL_FIGHTER
        };
        assert_eq!(party(&death, &pair, [0]), (Some(total), vec![part, part]));
    }
}

#[test]
fn a_party_of_one_keeps_the_individual_extra() {
    let death = Death {
        monster_level: 65,
        finisher_level: 20,
        ..BULL_FIGHTER
    };
    assert_eq!(party(&death, &[knight(10, 120)], [0]), (Some(1_234), vec![1_234]));
}

#[test]
fn a_party_divides_one_total_by_size_level_and_the_three_classes() {
    let pair = [knight(10, 60), knight(10, 60)];
    assert_eq!(party(&BULL_FIGHTER, &pair, [0]), (Some(24), vec![14, 14]));
    let trio = [
        Hero {
            class: "dark_wizard",
            ..knight(10, 40)
        },
        knight(10, 40),
        Hero {
            class: "fairy_elf",
            ..knight(10, 40)
        },
    ];
    assert_eq!(party(&BULL_FIGHTER, &trio, [0]), (Some(24), vec![16, 16, 16]));
    assert_eq!(party(&BULL_FIGHTER, &[knight(10, 120)], [0]), (Some(24), vec![24]));
}

#[test]
fn a_party_with_no_eligible_member_gets_an_empty_proposal_without_rolling() {
    let (request, _) = request(&BULL_FIGHTER, &[knight(10, 120)], Some(&[]));
    let proposal = propose(&season_one(), &request, []).expect("a proposal");
    assert_eq!((proposal.party_total, bases(&proposal)), (Some(0), vec![]));
}

#[test]
fn one_player_keeps_one_ordinal_in_both_lists() {
    let rule = custom(
        "ordinals",
        "local first, second = kill.contributions[1].recipient, kill.contributions[2].recipient
         local member = kill.party_members[1].recipient
         return { shares = { { recipient = member, base_experience = first * 10 + second } }, party_total = member }",
        &budget(),
    )
    .expect("a valid rule");
    let (request, players) = request(&BULL_FIGHTER, &[knight(1, 60), knight(1, 60)], Some(&[1]));

    let proposal = propose(&rule, &request, []).expect("a proposal");

    assert_eq!(
        proposal.shares,
        [ExperienceShare {
            recipient: players[1],
            base_experience: 12
        }]
    );
    assert_eq!(proposal.party_total, Some(2));
}

#[test]
fn parts_and_group_totals_require_exact_unsigned_values() {
    let (request, _) = request(&BULL_FIGHTER, &[knight(1, 120)], Some(&[0]));
    let evaluate = |name: &str, part: &str, total: &str| {
        let body =
            format!("return {{ shares = {{ {{ recipient = 1, base_experience = {part} }} }}, party_total = {total} }}");
        let rule = custom(name, &body, &budget()).expect("a valid rule");
        propose(&rule, &request, [])
    };
    let accepted = [("0", 0), ("2^62", 1 << 62), ("2^53 + 2", 9_007_199_254_740_994)];
    for (at, (written, value)) in accepted.into_iter().enumerate() {
        let part = evaluate(&format!("part-{at}"), written, "1").expect(written);
        assert_eq!(bases(&part), [value], "part {written}");
        let total = evaluate(&format!("total-{at}"), "1", written).expect(written);
        assert_eq!(total.party_total, Some(value), "total {written}");
    }
    for (at, written) in ["-1", "0.5", "\"3\"", "0/0", "1/0", "2^64"].into_iter().enumerate() {
        assert!(
            evaluate(&format!("bad-part-{at}"), written, "1").is_err(),
            "part {written}"
        );
        assert!(
            evaluate(&format!("bad-total-{at}"), "1", written).is_err(),
            "total {written}"
        );
    }
}

#[test]
fn a_rule_that_never_ends_supplies_no_proposal() {
    let rule = endless("endless");
    let (request, _) = request(&BULL_FIGHTER, &[knight(1, 120)], None);

    let failure = propose(&rule, &request, []).expect_err("no proposal");

    assert!(
        failure.contains("call: runtime error: time limit exceeded"),
        "{failure}"
    );
}

#[test]
fn a_rule_over_the_source_budget_is_refused_by_name() {
    let tiny = MonsterExperienceLimits {
        source_bytes: NonZeroUsize::new(16).expect("positive"),
        ..budget()
    };
    let failure = custom("oversized", "return {}", &tiny).err().expect("refused");
    assert!(failure.contains("monster_experience.luau"), "{failure}");
    assert!(failure.contains("16-byte"), "{failure}");
}

#[test]
fn a_death_with_an_unknown_recipient_is_not_lent_to_the_rule() {
    let (kill, _) = confirmed_death(1);
    let refused = ExperienceRequest::new(&kill, &[], &[]).err();
    assert_eq!(refused, Some(RequestError::UnknownParticipant));
}

#[test]
fn a_module_without_the_registration_is_refused() {
    let generation = Generation::new("unregistered", "local nothing = 1");
    let failure = MonsterExperienceRule::load(&generation.0, &budget(), classes())
        .err()
        .expect("refused");
    assert!(
        failure.to_string().contains("missing on_monster_experience"),
        "{failure}"
    );
}

#[test]
fn the_rule_compares_classes_with_the_catalog_of_the_generation() {
    let rule = custom(
        "catalog",
        "local knight = kill.contributions[1].class == classes.dark_knight
         return { shares = { { recipient = 1, base_experience = if knight then 1 else 0 } } }",
        &budget(),
    )
    .expect("a valid rule");
    for (class, part) in [("dark_knight", 1), ("fairy_elf", 0)] {
        let hero = Hero {
            class,
            ..knight(1, 120)
        };
        let (request, _) = request(&BULL_FIGHTER, &[hero], None);
        assert_eq!(bases(&propose(&rule, &request, []).expect(class)), [part], "{class}");
    }

    let stranger = Hero {
        class: "dark_lord",
        ..knight(1, 120)
    };
    let (request, _) = request(&BULL_FIGHTER, &[stranger], None);
    let failure = propose(&rule, &request, []).expect_err("no proposal");
    assert!(failure.contains("validation: "), "{failure}");
    assert!(failure.contains("dark_lord"), "{failure}");
}

fn lent_shares(shares: &[(u16, u64)], party_total: Option<u64>) -> MonsterExperienceProposal {
    let shares = shares
        .iter()
        .map(|&(ordinal, base_experience)| muna::ExperienceShare {
            recipient: ExperienceRecipient(NonZeroU16::new(ordinal).expect("positive ordinal")),
            base_experience,
        })
        .collect();
    MonsterExperienceProposal { shares, party_total }
}

#[test]
fn each_share_goes_to_its_recipient_whatever_its_position() {
    let (request, players) = request(&BULL_FIGHTER, &[knight(1, 60), knight(1, 60)], None);

    let proposal = answer(&request, lent_shares(&[(2, 20), (1, 10)], None)).expect("a proposal");

    let paid: Vec<_> = proposal
        .shares
        .iter()
        .map(|share| (share.recipient, share.base_experience))
        .collect();
    assert_eq!(paid, [(players[1], 20), (players[0], 10)]);
}

#[test]
fn a_total_without_recipients_is_refused() {
    let (request, _) = request(&BULL_FIGHTER, &[knight(1, 120)], Some(&[]));

    let refused = answer(&request, lent_shares(&[], Some(1)));

    assert!(matches!(refused, Err(EvaluationError::TotalWithoutRecipients)));
    let empty = answer(&request, lent_shares(&[], Some(0))).expect("nothing to share");
    assert_eq!(empty.party_total, Some(0));
}

#[test]
fn one_player_is_lent_once_with_the_same_level_and_class_in_both_lists() {
    let heroes = [knight(7, 60), knight(9, 60)];
    let (request, players) = request(&BULL_FIGHTER, &heroes, Some(&[1, 0]));

    let contributors = request.contributions().expect("contributors");
    let members = request.members().expect("members");

    for member in &members {
        let same = contributors
            .iter()
            .find(|contribution| contribution.member.recipient == member.recipient)
            .expect("the same ordinal in both lists");
        assert_eq!((same.member.level, same.member.class), (member.level, member.class));
    }
    let lent: Vec<_> = members.iter().map(|member| request.player(member.recipient)).collect();
    assert_eq!(lent, [Some(players[1]), Some(players[0])]);
    assert_ne!(contributors[0].member.recipient, contributors[1].member.recipient);
}

/// Forty players spend every contribution slot, and another one strikes the last blow from ten cells away.
fn death_finished_from_outside() -> (Kill, Vec<PlayerId>) {
    let near = Cell { x: 100, y: 100 };
    let far = Cell { x: 110, y: 100 };
    let mut world = field_of(MonsterKind {
        life: NonZeroU32::new(41).expect("positive"),
        ..bull_fighter()
    });
    let mut facts = Vec::new();
    let players: Vec<_> = (0..41)
        .map(|at| {
            let cell = if at == 40 { far } else { near };
            world.enter(arrival(cell), &mut facts).expect("room for the player")
        })
        .collect();
    let seen = world.monster_sightings(players[0]);
    assert_eq!(seen[0].cell, near, "the monster stands where it was born");
    let target = world.monster_at(players[0], seen[0].index).expect("alive");
    for &attacker in &players {
        let strike = Strike {
            attacker,
            level: 1,
            mode: ShareMode::Party,
            damage: 1,
        };
        world
            .strike_monster(target, strike, Duration::ZERO, &mut facts)
            .expect("a blow");
    }
    let kill = facts.into_iter().find_map(|fact| match fact {
        Fact::MonsterKilled(kill) => Some(kill),
        _ => None,
    });
    (kill.expect("the last blow kills"), players)
}

#[test]
fn a_finisher_ten_cells_away_and_outside_both_lists_still_sets_the_party_total() {
    let (mut kill, players) = death_finished_from_outside();
    let finisher = players[40];
    assert_eq!(kill.finisher.player, finisher);
    assert_eq!(kill.contributions.len(), 40);
    assert!(kill.contributions.iter().all(|share| share.player != finisher));
    kill.monster_level = 65;
    let people: Vec<_> = players[..40]
        .iter()
        .map(|&player| Participant {
            player,
            level: NonZeroU16::new(10).expect("positive level"),
            class: ClassKey("dark_knight".into()),
        })
        .collect();
    let eligible = [players[0], players[1]];

    for (finisher_level, total, part) in [(10, 1_416, 849), (20, 1_414, 848)] {
        kill.finisher.level = finisher_level;
        let request = ExperienceRequest::new(&kill, &people, &eligible).expect("complete facts");
        let proposal = propose(&season_one(), &request, [0]).expect("a proposal");

        let recipients: Vec<_> = proposal.shares.iter().map(|share| share.recipient).collect();
        assert_eq!(recipients, eligible);
        assert_eq!(
            (proposal.party_total, bases(&proposal)),
            (Some(total), vec![part, part])
        );
    }
}

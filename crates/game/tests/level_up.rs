//! What a player notices when a granted share reaches their character.

mod experience_support;

use std::collections::BTreeMap;

use experience_support::{arena, at_level, kill, proposal};
use game::experience::{ExperienceError, ExperienceGrant, MAXIMUM_EXPERIENCE, Progress, Recipient, grant};
use game::recovery::{Maxima, Pool, Vitals};
use game::{
    ClassKey, ExperienceProposal, Fact, Kill, LevelPoints, PlayerId, PointTier, ProgressionRules, ShareMode, World,
};

const INDIVIDUAL: ShareMode = ShareMode::Individual;

fn rules() -> ProgressionRules {
    let table = |tiers: &[(u16, u16)]| {
        let tiers = tiers
            .iter()
            .map(|&(from_level, points)| PointTier { from_level, points });
        LevelPoints::new(tiers.collect()).unwrap_or_else(|| panic!("invalid tiers"))
    };
    ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: BTreeMap::from([
            (ClassKey("dark_knight".into()), table(&[(2, 5), (221, 6)])),
            (ClassKey("magic_gladiator".into()), table(&[(2, 7)])),
        ]),
    }
}

fn levelling(classes: &[&str], level: u16, experience: u64) -> (World, Vec<PlayerId>) {
    let (mut world, players) = arena(10, classes);
    world.set_progression_rules(rules());
    for &player in &players {
        assert!(world.set_progress(player, progress(level, experience, 0)));
    }
    (world, players)
}

fn progress(level: u16, experience: u64, unspent_stat_points: u16) -> Progress {
    Progress {
        level,
        experience,
        unspent_stat_points,
    }
}

fn priced(death: &Kill, party: &[PlayerId], answer: &ExperienceProposal, known: &[Recipient]) -> ExperienceGrant {
    grant(death, party, answer, known).unwrap_or_else(|reason| panic!("refused: {reason}"))
}

/// One death of the first player alone, and its share of `base`.
fn solo(world: &mut World, player: PlayerId, rate: f64, base: u64) -> (Kill, ExperienceGrant) {
    let death = kill(world, rate, INDIVIDUAL, &[(player, 10)]);
    let Some(Progress { level, .. }) = world.progress(player) else {
        panic!("untracked player");
    };
    let answer = proposal(&death, &[(player, base)]);
    let priced = priced(&death, &[], &answer, &at_level(&[player], level));
    (death, priced)
}

fn apply(world: &mut World, priced: ExperienceGrant) -> Result<Vec<Fact>, ExperienceError> {
    let mut facts = Vec::new();
    world.apply_experience(priced, &mut facts)?;
    Ok(facts)
}

#[test]
fn a_level_up_drops_the_excess_and_earns_the_points_of_the_class() {
    for (class, points) in [("dark_knight", 5), ("magic_gladiator", 7)] {
        let (mut world, players) = levelling(&[class], 1, 0);
        let (death, priced) = solo(&mut world, players[0], 2500.0, 6);
        let facts = apply(&mut world, priced).expect("granted");
        assert_eq!(world.progress(players[0]), Some(progress(2, 100, points)), "{class}");
        let gained = Fact::ExperienceGained {
            to: players[0],
            kill: death.id,
            monster: death.object_index,
            experience: 15_000,
            finishing_damage: 10,
        };
        let levelled = Fact::LeveledUp {
            to: players[0],
            level: 2,
            unspent_stat_points: points,
        };
        assert_eq!(facts, [gained, levelled], "{class}");
    }
}

#[test]
fn the_level_up_waits_for_the_threshold() {
    for (base, expected) in [(1, progress(2, 100, 5)), (0, progress(1, 99, 0))] {
        let (mut world, players) = levelling(&["dark_knight"], 1, 99);
        let (_, priced) = solo(&mut world, players[0], 1.0, base);
        apply(&mut world, priced).expect("granted");
        assert_eq!(world.progress(players[0]), Some(expected), "base {base}");
    }
}

#[test]
fn reaching_level_221_earns_six_points() {
    let (mut world, players) = levelling(&["dark_knight"], 220, 110_835_999);
    let (_, priced) = solo(&mut world, players[0], 1.0, 1);
    apply(&mut world, priced).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(221, 110_836_000, 6)));
}

#[test]
fn the_top_level_keeps_earning_without_levelling() {
    let (mut world, players) = levelling(&["dark_knight"], 400, 1_000_000_000);
    let (_, priced) = solo(&mut world, players[0], 1.0, 5);
    let facts = apply(&mut world, priced).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(400, 1_000_000_005, 0)));
    assert!(!facts.iter().any(|fact| matches!(fact, Fact::LeveledUp { .. })));
}

#[test]
fn a_death_pays_only_once() {
    let (mut world, players) = levelling(&["dark_knight"], 10, 0);
    let (death, priced) = solo(&mut world, players[0], 1.0, 5);
    apply(&mut world, priced.clone()).expect("granted");
    assert_eq!(apply(&mut world, priced), Err(ExperienceError::NotAwaited(death.id)));
    assert_eq!(world.progress(players[0]), Some(progress(10, 5, 0)));
}

#[test]
fn a_death_closed_without_a_proposal_pays_nothing_later() {
    let (mut world, players) = levelling(&["dark_knight"], 10, 0);
    let (death, priced) = solo(&mut world, players[0], 1.0, 5);
    assert!(world.close_experience(death.id));
    assert!(!world.close_experience(death.id));
    assert_eq!(apply(&mut world, priced), Err(ExperienceError::NotAwaited(death.id)));
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
}

/// Two players share a death; the second one is in `doomed` state.
fn pair(doomed: Progress) -> (World, Vec<PlayerId>, Result<Vec<Fact>, ExperienceError>) {
    let (mut world, players) = levelling(&["dark_knight", "dark_knight"], 1, 0);
    assert!(world.set_progress(players[1], doomed));
    let death = kill(&mut world, 150.0, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let answer = proposal(&death, &[(players[0], 100), (players[1], 100)]);
    let mut recipients = at_level(&players, 1);
    recipients[1].level = doomed.level;
    let outcome = apply(&mut world, priced(&death, &[], &answer, &recipients));
    (world, players, outcome)
}

#[test]
fn a_balance_that_overflows_pays_nobody() {
    let full = progress(400, MAXIMUM_EXPERIENCE - 10, 0);
    let (world, players, outcome) = pair(full);
    assert_eq!(outcome, Err(ExperienceError::ExperienceOverflow(players[1])));
    assert_eq!(world.progress(players[0]), Some(progress(1, 0, 0)));
    assert_eq!(world.progress(players[1]), Some(full));
}

#[test]
fn points_that_do_not_fit_pay_nobody() {
    let (world, players, outcome) = pair(progress(1, 0, 65_534));
    assert_eq!(outcome, Err(ExperienceError::PointsOverflow(players[1])));
    assert_eq!(world.progress(players[0]), Some(progress(1, 0, 0)));
}

#[test]
fn a_recipient_who_left_does_not_stop_the_others() {
    let (mut world, players) = levelling(&["dark_knight", "dark_knight"], 10, 0);
    let death = kill(&mut world, 1.0, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let answer = proposal(&death, &[(players[0], 7), (players[1], 7)]);
    let priced = priced(&death, &[], &answer, &at_level(&players, 10));
    world.leave(players[1], &mut Vec::new());
    apply(&mut world, priced).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(10, 7, 0)));
}

#[test]
fn an_individual_share_of_nothing_is_silent_and_a_party_one_is_told() {
    for (mode, told) in [(INDIVIDUAL, 0), (ShareMode::Party, 1)] {
        let (mut world, players) = levelling(&["dark_knight"], 10, 0);
        let death = kill(&mut world, 0.0, mode, &[(players[0], 10)]);
        let mut answer = proposal(&death, &[(players[0], 5)]);
        answer.party_total = (mode == ShareMode::Party).then_some(5);
        let priced = priced(&death, &players, &answer, &at_level(&players, 10));
        let facts = apply(&mut world, priced).expect("granted");
        assert_eq!(facts.len(), told, "{mode:?}: {facts:?}");
    }
}

#[test]
fn a_level_up_refills_life_and_mana_to_the_base_maxima() {
    let maxima = Maxima {
        life: Pool::whole(112, 30),
        mana: Pool::whole(20, 4),
        ag: Pool::whole(50, 0),
    };
    let hurt = Vitals::new(3, 1, 9);
    assert_eq!(hurt.refilled_by_level_up(maxima), Vitals::new(112, 20, 9));
}

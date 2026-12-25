//! What a player notices when a granted share reaches their character.

mod experience_support;

use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroUsize};
use std::time::Duration;

use experience_support::{arena, at_level, kill, kill_at, proposal};
use game::experience::{ExperienceError, GrantError, MAXIMUM_EXPERIENCE, Progress, Recipient};
use game::recovery::{Maxima, Pool, Vitals};
use game::{
    ClassKey, Dice, ExperienceAnswer, ExperienceProposal, ExperienceWaiting, Fact, Kill, LevelPoints, PlayerId,
    PointTier, ProgressionRules, Settlement, ShareMode, Stat, StatRefusal, Stats, World, experience_to_leave,
};

// Every roll lands on the first face.
struct Still;

impl Dice for Still {
    fn roll(&mut self, _: NonZeroU32) -> u32 {
        0
    }
}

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

fn leveling(classes: &[&str], level: u16, experience: u64) -> (World, Vec<PlayerId>) {
    let (mut world, players) = arena(10, classes);
    world.set_progression_rules(rules(), waiting(8));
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

const STRUCK: Duration = Duration::from_secs(1);
const SOON: Duration = Duration::from_millis(1050);

fn waiting(capacity: usize) -> ExperienceWaiting {
    ExperienceWaiting {
        capacity: NonZeroUsize::new(capacity).unwrap_or(NonZeroUsize::MIN),
        wait: Duration::from_millis(200),
    }
}

/// What the host answers about one death.
struct Reply {
    death: Kill,
    party: Vec<PlayerId>,
    proposal: ExperienceProposal,
    known: Vec<Recipient>,
}

impl Reply {
    fn new(death: Kill, shares: &[(PlayerId, u64)], level: u16) -> Self {
        let proposal = proposal(&death, shares);
        let players: Vec<_> = shares.iter().map(|&(player, _)| player).collect();
        Self {
            party: Vec::new(),
            known: at_level(&players, level),
            proposal,
            death,
        }
    }
}

/// One death of the first player alone, and its share of `base`.
fn solo(world: &mut World, player: PlayerId, rate: f64, base: u64) -> Reply {
    let death = kill(world, rate, INDIVIDUAL, &[(player, 10)]);
    let Some(Progress { level, .. }) = world.progress(player) else {
        panic!("untracked player");
    };
    Reply::new(death, &[(player, base)], level)
}

fn apply_at(world: &mut World, reply: &Reply, now: Duration) -> Result<(Settlement, Vec<Fact>), ExperienceError> {
    let mut facts = Vec::new();
    let answer = ExperienceAnswer {
        party: &reply.party,
        proposal: &reply.proposal,
        recipients: &reply.known,
    };
    let settled = world.apply_experience(&reply.death, answer, now, &mut facts)?;
    Ok((settled, facts))
}

fn apply(world: &mut World, reply: &Reply) -> Result<Vec<Fact>, ExperienceError> {
    apply_at(world, reply, SOON).map(|(_, facts)| facts)
}

fn gained(to: PlayerId, death: &Kill, experience: u64, finishing_damage: u32) -> Fact {
    Fact::ExperienceGained {
        to,
        kill: death.id,
        monster: death.object_index,
        experience,
        finishing_damage,
    }
}

#[test]
fn a_level_up_drops_the_excess_and_earns_the_points_of_the_class() {
    for (class, points) in [("dark_knight", 5), ("magic_gladiator", 7)] {
        let (mut world, players) = leveling(&[class], 1, 0);
        let reply = solo(&mut world, players[0], 2500.0, 6);
        let facts = apply(&mut world, &reply).expect("granted");
        assert_eq!(world.progress(players[0]), Some(progress(2, 100, points)), "{class}");
        let gained = gained(players[0], &reply.death, 15_000, 10);
        let leveled = Fact::LeveledUp {
            to: players[0],
            level: 2,
            unspent_stat_points: points,
        };
        assert_eq!(facts, [gained, leveled], "{class}");
    }
}

#[test]
fn the_level_up_waits_for_the_threshold() {
    for (base, expected) in [(1, progress(2, 100, 5)), (0, progress(1, 99, 0))] {
        let (mut world, players) = leveling(&["dark_knight"], 1, 99);
        let reply = solo(&mut world, players[0], 1.0, base);
        apply(&mut world, &reply).expect("granted");
        assert_eq!(world.progress(players[0]), Some(expected), "base {base}");
    }
}

#[test]
fn reaching_level_221_earns_six_points() {
    let (mut world, players) = leveling(&["dark_knight"], 220, 110_835_999);
    let reply = solo(&mut world, players[0], 1.0, 1);
    apply(&mut world, &reply).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(221, 110_836_000, 6)));
}

#[test]
fn the_top_level_keeps_earning_without_leveling() {
    let (mut world, players) = leveling(&["dark_knight"], 400, 1_000_000_000);
    let reply = solo(&mut world, players[0], 1.0, 5);
    let facts = apply(&mut world, &reply).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(400, 1_000_000_005, 0)));
    assert!(!facts.iter().any(|fact| matches!(fact, Fact::LeveledUp { .. })));
}

#[test]
fn a_death_pays_only_once() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    apply(&mut world, &reply).expect("granted");
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::NotAwaited(reply.death.id))
    );
    assert_eq!(world.progress(players[0]), Some(progress(10, 5, 0)));
}

#[test]
fn a_death_closed_without_a_proposal_pays_nothing_later() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    assert!(world.close_experience(reply.death.id));
    assert!(!world.close_experience(reply.death.id));
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::NotAwaited(reply.death.id))
    );
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
}

#[test]
fn a_refused_proposal_closes_the_death() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let mut reply = solo(&mut world, players[0], 1.0, 5);
    let known = std::mem::take(&mut reply.known);
    let refused = GrantError::UnknownRecipient(players[0]);
    assert_eq!(apply(&mut world, &reply), Err(ExperienceError::Refused(refused)));
    reply.known = known;
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::NotAwaited(reply.death.id))
    );
    assert_eq!(world.awaiting_experience_count(), 0);
}

#[test]
fn a_death_waits_only_until_its_deadline() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    let last = STRUCK + Duration::from_millis(199);
    assert!(apply_at(&mut world, &reply, last).is_ok());
    let reply = solo(&mut world, players[0], 1.0, 5);
    let late = STRUCK + Duration::from_millis(200);
    assert_eq!(
        apply_at(&mut world, &reply, late).map(|_| ()),
        Err(ExperienceError::Expired(reply.death.id))
    );
    assert_eq!(world.progress(players[0]), Some(progress(10, 5, 0)));
}

#[test]
fn the_pulse_closes_the_deaths_nobody_answered() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    let expired = |world: &mut World, millis: u64| {
        let mut facts = Vec::new();
        world.advance(STRUCK + Duration::from_millis(millis), &mut Still, &mut facts);
        facts.contains(&Fact::ExperienceExpired(reply.death.id))
    };
    assert!(!expired(&mut world, 199));
    assert!(expired(&mut world, 200));
    assert_eq!(world.awaiting_experience_count(), 0);
}

#[test]
fn a_full_list_leaves_the_next_death_without_experience() {
    let (mut world, players) = arena(10, &["dark_knight"]);
    world.set_progression_rules(rules(), waiting(1));
    assert!(world.set_progress(players[0], progress(10, 0, 0)));
    let first = solo(&mut world, players[0], 1.0, 3);
    let second = solo(&mut world, players[0], 1.0, 4);
    assert!(world.awaits_experience(first.death.id));
    assert!(!world.awaits_experience(second.death.id));
    assert_eq!(
        apply(&mut world, &second),
        Err(ExperienceError::NotAwaited(second.death.id))
    );
    apply(&mut world, &first).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(10, 3, 0)));
}

#[test]
fn each_death_adds_its_own_share() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    for base in [3, 4] {
        let reply = solo(&mut world, players[0], 1.0, base);
        apply(&mut world, &reply).expect("granted");
    }
    assert_eq!(world.progress(players[0]), Some(progress(10, 7, 0)));
}

#[test]
fn a_reloaded_stat_maximum_applies_to_the_next_point() {
    let (mut world, players) = leveling(&["dark_knight"], 1, 0);
    assert!(world.set_progress(players[0], progress(1, 0, 1)));
    let stats = Stats {
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: None,
    };
    assert!(world.set_stats(players[0], stats));
    let mut lower = rules();
    lower.maximum_stat_value = 28;
    world.replace_progression_rules(lower);
    let refused = world.add_stat_point(players[0], Stat::Strength);
    assert_eq!(refused, Err(StatRefusal::Maximum));
}

#[test]
fn a_death_keeps_the_points_rule_it_was_confirmed_with() {
    let (mut world, players) = leveling(&["dark_knight"], 220, 110_835_999);
    let reply = solo(&mut world, players[0], 1.0, 1);
    let mut richer = rules();
    let table = LevelPoints::new(vec![PointTier {
        from_level: 2,
        points: 9,
    }]);
    richer
        .stat_points
        .insert(ClassKey("dark_knight".into()), table.expect("valid"));
    world.set_progression_rules(richer, waiting(8));
    apply(&mut world, &reply).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(221, 110_836_000, 6)));
}

#[test]
fn a_share_keeps_the_cap_of_the_level_held_at_the_death() {
    let (mut world, players) = leveling(&["dark_knight"], 1, 0);
    let first = solo(&mut world, players[0], 1.0, 440);
    let second = solo(&mut world, players[0], 1.0, 440);
    apply(&mut world, &second).expect("granted");
    apply(&mut world, &first).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(2, 200, 5)));
}

#[test]
fn points_add_to_the_balance_up_to_its_largest_value() {
    for (balance, expected) in [(12, 17), (65_530, u16::MAX)] {
        let (mut world, players) = leveling(&["dark_knight"], 1, 99);
        assert!(world.set_progress(players[0], progress(1, 99, balance)));
        let reply = solo(&mut world, players[0], 1.0, 1);
        apply(&mut world, &reply).expect("granted");
        assert_eq!(world.progress(players[0]), Some(progress(2, 100, expected)));
    }
}

#[test]
fn a_world_without_rules_awaits_nothing() {
    let (mut world, players) = arena(10, &["dark_knight"]);
    assert!(world.set_progress(players[0], progress(10, 0, 0)));
    let reply = solo(&mut world, players[0], 1.0, 5);
    assert!(!world.awaits_experience(reply.death.id));
    world.set_progression_rules(rules(), waiting(8));
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::NotAwaited(reply.death.id))
    );
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
}

#[test]
fn a_party_without_eligible_members_gets_nothing_and_closes_the_death() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let death = kill(&mut world, 1.0, ShareMode::Party, &[(players[0], 10)]);
    let mut reply = Reply::new(death, &[], 10);
    reply.proposal.party_total = Some(0);
    assert_eq!(apply(&mut world, &reply), Ok(Vec::new()));
    assert!(!world.awaits_experience(reply.death.id));
}

#[test]
fn a_recipient_who_left_is_named_and_does_not_stop_the_others() {
    let (mut world, players) = leveling(&["dark_knight", "dark_knight"], 10, 0);
    let death = kill(&mut world, 1.0, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let reply = Reply::new(death, &[(players[0], 7), (players[1], 7)], 10);
    world.leave(players[1], &mut Vec::new());
    let (settled, _) = apply_at(&mut world, &reply, SOON).expect("granted");
    assert_eq!(settled.left, [players[1]]);
    assert_eq!(world.progress(players[0]), Some(progress(10, 7, 0)));
}

#[test]
fn a_death_whose_recipients_all_left_is_settled_and_closed() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    world.leave(players[0], &mut Vec::new());
    let (settled, facts) = apply_at(&mut world, &reply, SOON).expect("granted");
    assert_eq!((settled.left, facts), (vec![players[0]], Vec::new()));
    assert!(!world.awaits_experience(reply.death.id));
}

#[test]
fn a_share_that_does_not_fit_refuses_the_death_even_for_one_who_left() {
    let (mut world, players) = leveling(&["dark_knight", "dark_knight"], 10, 0);
    let death = kill(&mut world, 1e17, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let reply = Reply::new(death, &[(players[0], 1), (players[1], 93)], 10);
    world.leave(players[1], &mut Vec::new());
    let refused = GrantError::Overflow(players[1]);
    assert_eq!(apply(&mut world, &reply), Err(ExperienceError::Refused(refused)));
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
}

#[test]
fn a_present_recipient_without_recorded_progress_pays_nobody() {
    let (mut world, players) = arena(10, &["dark_knight", "dark_knight"]);
    world.set_progression_rules(rules(), waiting(8));
    assert!(world.set_progress(players[0], progress(10, 0, 0)));
    let death = kill(&mut world, 1.0, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let reply = Reply::new(death, &[(players[0], 7), (players[1], 7)], 10);
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::MissingProgress(players[1]))
    );
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
    assert!(!world.awaits_experience(reply.death.id));
}

#[test]
fn a_class_without_a_table_refuses_the_level_up() {
    let (mut world, players) = leveling(&["fairy_elf"], 1, 0);
    let reply = solo(&mut world, players[0], 1.0, 100);
    let elf = ClassKey("fairy_elf".into());
    assert_eq!(apply(&mut world, &reply), Err(ExperienceError::NoStatPoints(elf)));
    assert_eq!(world.progress(players[0]), Some(progress(1, 0, 0)));
}

/// Two players share a death; the second one is in `doomed` state.
fn pair(doomed: Progress) -> (World, Vec<PlayerId>, Result<Vec<Fact>, ExperienceError>) {
    let (mut world, players) = leveling(&["dark_knight", "dark_knight"], 1, 0);
    assert!(world.set_progress(players[1], doomed));
    let death = kill(&mut world, 150.0, INDIVIDUAL, &[(players[0], 5), (players[1], 5)]);
    let mut reply = Reply::new(death, &[(players[0], 100), (players[1], 100)], 1);
    reply.known[1].level = doomed.level;
    let outcome = apply(&mut world, &reply);
    assert!(!world.awaits_experience(reply.death.id));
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
    let overflow = ExperienceError::PointsOverflow {
        player: players[1],
        level: 2,
        balance: 65_534,
        points: 5,
    };
    assert_eq!(outcome, Err(overflow));
    assert_eq!(world.progress(players[0]), Some(progress(1, 0, 0)));
}

#[test]
fn only_the_finisher_hears_the_damage_alone_and_every_member_in_a_party() {
    for (mode, other_hears) in [(INDIVIDUAL, 0), (ShareMode::Party, 5)] {
        let (mut world, players) = leveling(&["dark_knight", "dark_knight"], 10, 0);
        let death = kill(&mut world, 1.0, mode, &[(players[0], 5), (players[1], 5)]);
        let mut reply = Reply::new(death, &[(players[0], 14), (players[1], 14)], 10);
        reply.party = players.clone();
        reply.proposal.party_total = (mode == ShareMode::Party).then_some(24);
        let facts = apply(&mut world, &reply).expect("granted");
        let expected = [
            gained(players[0], &reply.death, 14, other_hears),
            gained(players[1], &reply.death, 14, 5),
        ];
        assert_eq!(facts, expected, "{mode:?}");
    }
}

#[test]
fn an_individual_share_of_nothing_is_silent_and_a_party_one_is_told() {
    for (mode, told) in [(INDIVIDUAL, 0), (ShareMode::Party, 1)] {
        let (mut world, players) = leveling(&["dark_knight"], 10, 0);
        let death = kill(&mut world, 0.0, mode, &[(players[0], 10)]);
        let mut reply = Reply::new(death, &[(players[0], 5)], 10);
        reply.party = players.clone();
        reply.proposal.party_total = (mode == ShareMode::Party).then_some(5);
        let facts = apply(&mut world, &reply).expect("granted");
        let expected = vec![gained(players[0], &reply.death, 0, 10); told];
        assert_eq!(facts, expected, "{mode:?}");
    }
}

#[test]
fn a_level_up_refills_life_and_mana_to_the_base_maxima() {
    let maxima = Maxima {
        life: Pool::whole(112, 30),
        mana: Pool::whole(20, 4),
        ag: Pool::whole(50, 0),
    };
    for before in [Vitals::new(3, 1, 9), Vitals::new(142, 24, 9)] {
        assert_eq!(before.refilled_by_level_up(maxima), Vitals::new(112, 20, 9));
    }
}

#[test]
fn a_level_up_does_not_revive_the_fallen() {
    let maxima = Maxima {
        life: Pool::whole(112, 30),
        mana: Pool::whole(20, 4),
        ag: Pool::whole(50, 0),
    };
    let fallen = Vitals::new(0, 1, 9);
    assert_eq!(fallen.refilled_by_level_up(maxima), fallen);
}

/// Facts of one pulse `millis` after the deaths struck by `kill`.
fn pulse(world: &mut World, millis: u64) -> Vec<Fact> {
    let mut facts = Vec::new();
    world.advance(STRUCK + Duration::from_millis(millis), &mut Still, &mut facts);
    facts
}

#[test]
fn a_death_already_overdue_does_not_take_the_place_of_the_next_one() {
    for (millis, admitted) in [(199, false), (200, true), (201, true)] {
        let (mut world, players) = arena(10, &["dark_knight"]);
        world.set_progression_rules(rules(), waiting(1));
        assert!(world.set_progress(players[0], progress(10, 0, 0)));
        let first = solo(&mut world, players[0], 1.0, 3).death;
        let at = STRUCK + Duration::from_millis(millis);
        let (second, facts) = kill_at(&mut world, 1.0, INDIVIDUAL, &[(players[0], 10)], at);
        assert_eq!(world.awaits_experience(second.id), admitted, "{millis}");
        assert_eq!(facts.contains(&Fact::ExperienceExpired(first.id)), admitted, "{millis}");
    }
}

#[test]
fn a_late_answer_reports_the_expiry_once_and_pays_nothing() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let reply = solo(&mut world, players[0], 1.0, 5);
    let answer = ExperienceAnswer {
        party: &reply.party,
        proposal: &reply.proposal,
        recipients: &reply.known,
    };
    let mut facts = Vec::new();
    let late = STRUCK + Duration::from_millis(200);
    let settled = world.apply_experience(&reply.death, answer, late, &mut facts);
    assert_eq!(settled, Err(ExperienceError::Expired(reply.death.id)));
    assert_eq!(facts, [Fact::ExperienceExpired(reply.death.id)]);
    assert!(!pulse(&mut world, 200).contains(&Fact::ExperienceExpired(reply.death.id)));
    assert_eq!(world.awaiting_experience_count(), 0);
    assert_eq!(world.progress(players[0]), Some(progress(10, 0, 0)));
    assert_eq!(
        apply(&mut world, &reply),
        Err(ExperienceError::NotAwaited(reply.death.id))
    );
}

#[test]
fn a_death_keeps_its_deadline_when_the_wait_changes() {
    let (mut world, players) = leveling(&["dark_knight"], 10, 0);
    let old = solo(&mut world, players[0], 1.0, 5).death;
    let longer = ExperienceWaiting {
        wait: Duration::from_secs(10),
        ..waiting(8)
    };
    world.set_progression_rules(rules(), longer);
    let new = solo(&mut world, players[0], 1.0, 5).death;
    let facts = pulse(&mut world, 200);
    assert!(facts.contains(&Fact::ExperienceExpired(old.id)));
    assert!(world.awaits_experience(new.id));
}

#[test]
fn a_death_keeps_the_top_level_it_was_confirmed_with() {
    let (mut world, players) = leveling(&["dark_knight"], 10, experience_to_leave(10) - 1);
    let reply = solo(&mut world, players[0], 1.0, 1);
    let lower = ProgressionRules {
        maximum_level: 10,
        ..rules()
    };
    world.set_progression_rules(lower, waiting(8));
    apply(&mut world, &reply).expect("granted");
    assert_eq!(world.progress(players[0]).map(|grown| grown.level), Some(11));
}

#[test]
fn a_fallen_character_levels_and_keeps_experience_and_points() {
    let (mut world, players) = leveling(&["dark_knight"], 1, 99);
    let reply = solo(&mut world, players[0], 1.0, 1);
    world.set_fallen(players[0], true);
    let facts = apply(&mut world, &reply).expect("granted");
    assert_eq!(world.progress(players[0]), Some(progress(2, 100, 5)));
    let leveled = Fact::LeveledUp {
        to: players[0],
        level: 2,
        unspent_stat_points: 5,
    };
    assert_eq!(facts.last(), Some(&leveled));
}

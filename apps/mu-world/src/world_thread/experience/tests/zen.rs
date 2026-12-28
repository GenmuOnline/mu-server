//! The Zen a death leaves on the floor once its experience is known.

use std::num::{NonZeroU8, NonZeroU32};
use std::path::Path;

use game::loot::{
    AdditionalTier, DropDurability, ExtraZenRules, LevelDrops, LootCandidate, MonsterDropNumbers, MonsterDropRules,
    MonsterDropTables, OptionOdds,
};
use game::{ExactDecimal, KillRates};

use super::*;
use crate::world_thread::MonsterLoot;

fn generation() -> content::Generation {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("season 1")
        .generation
}

/// The numbers of the repack, with the extra piles certain or impossible.
fn numbers(extra_piles: bool) -> MonsterDropNumbers {
    let odds = |skill_below, luck_below| OptionOdds {
        skill_below,
        luck_below,
    };
    MonsterDropNumbers {
        common_threshold: 70,
        excellent_one_in: NonZeroU32::new(60),
        zen_threshold: 10,
        zen_extra: ExactDecimal::from(7),
        extra_zen: extra_piles.then_some(ExtraZenRules {
            one_in: NonZeroU32::MIN,
            remainder: 0,
            offset_from: -2,
            offset_count: NonZeroU8::MIN,
        }),
        common_options: odds(6, 4),
        excellent_options: odds(100, 1),
        excellent_mask_below: [100, 32, 32, 0, 0, 0],
        additional: [(4, 3), (8, 2), (12, 1)].map(|(below, grade)| AdditionalTier { below, grade }),
    }
}

pub(super) fn drop_loot(arena: &mut Arena, extra_piles: bool) {
    drop_loot_with_capacity(arena, extra_piles, MonsterExperienceLimits::default().pending_capacity);
}

fn drop_loot_with_capacity(arena: &mut Arena, extra_piles: bool, capacity: NonZeroUsize) {
    let rules = MonsterDropRules::new(numbers(extra_piles)).expect("valid numbers");
    let generation = generation();
    let zen = generation.game_rules().loot.for_zen();
    arena.sim.monster_loot = Some(MonsterLoot::new(rules, zen, generation.vip.clone(), capacity));
    let rates = KillRates::new(1.0, 1.0, 1.0).expect("finite rates");
    arena.sim.world.set_kill_rates(rates);
}

fn dropping(experience: u32, extra_piles: bool) -> (Arena, Worker) {
    let (mut arena, worker) = held(paying("zen", experience), 2);
    drop_loot(&mut arena, extra_piles);
    (arena, worker)
}

/// The delay the bundled profile puts between a death and the turn its Zen can appear in.
const ZEN_DELAY: u64 = 800;

/// Lets the world reach the first turn in which the Zen of a death at `killed_at` has appeared.
pub(super) fn wait_for_zen(arena: &mut Arena, killed_at: u64) {
    arena.turn(killed_at + ZEN_DELAY);
}

/// The piles on the floor, in the order they appeared.
pub(super) fn piles(arena: &Arena) -> Vec<u32> {
    let floor = arena.sim.loot.values();
    floor
        .filter_map(|loot| match &loot.goods {
            LootGoods::Zen(amount) => Some(amount.get()),
            LootGoods::Item { .. } => None,
        })
        .collect()
}

fn answer_at(arena: &mut Arena, worker: &mut Worker, milliseconds: u64) {
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(milliseconds);
}

pub(super) fn losses(arena: &Arena) -> (u64, u64) {
    let stats = arena.handle.experience();
    (stats.zen_unpaid, stats.drops_lost)
}

#[test]
fn a_death_announces_zen_only_after_the_profiles_delay() {
    let (mut arena, mut worker) = dropping(24, true);

    arena.kill(1, 1_000);
    assert_eq!(piles(&arena), Vec::<u32>::new());
    answer_at(&mut arena, &mut worker, 1_050);
    assert_eq!(experience_of(&arena, arena.hero), Some(24));
    assert!(piles(&arena).is_empty(), "Zen is still waiting after XP was paid");
    arena.turn(1_799);
    assert!(piles(&arena).is_empty(), "Zen must wait until 800 ms after the kill");
    arena.turn(1_800);

    assert_eq!(piles(&arena), [31, 24, 24, 24, 24]);
    arena.turn(1_850);
    assert_eq!(piles(&arena), [31, 24, 24, 24, 24]);
    assert_eq!(losses(&arena), (0, 0));
}

#[test]
fn an_unplaced_item_is_counted_and_warned_once_without_replacing_it_with_zen() {
    let (warnings, _guard) = capture("mu_world::world_thread::loot");
    let (mut arena, mut worker) = held(paying("item", 24), 2);
    let generation = generation();
    let mut numbers = numbers(true);
    numbers.excellent_one_in = None;
    let rules = MonsterDropRules::new(numbers).expect("valid numbers");
    let zen = generation.game_rules().loot.for_zen();
    let mut loot = MonsterLoot::new(rules, zen, generation.vip.clone(), NonZeroUsize::MIN);
    let drops = LevelDrops {
        common: vec![LootCandidate {
            definition: ItemKey("apple".into()),
            level: 0,
            weight: NonZeroU32::MIN,
            durability: DropDurability::Units(NonZeroU8::MIN),
            evolves: false,
        }],
        excellent: Vec::new(),
    };
    let tables = MonsterDropTables::new(&BTreeMap::from([(6, drops)]), generation.items()).expect("valid apple");
    loot.set_tables(tables);
    arena.sim.monster_loot = Some(loot);
    arena
        .sim
        .world
        .set_kill_rates(KillRates::new(1.0, 1.0, 1.0).expect("finite rates"));

    arena.kill(1, 1_000);
    assert_eq!(losses(&arena), (0, 1), "the item loss is recorded at the draw");
    answer_at(&mut arena, &mut worker, 1_050);
    wait_for_zen(&mut arena, 1_000);
    arena.turn(1_850);

    assert_eq!(experience_of(&arena, arena.hero), Some(24));
    assert_eq!(
        piles(&arena),
        [24, 24, 24, 24],
        "only the independent extra piles appear"
    );
    assert_eq!(arena.sim.loot.len(), 4);
    assert_eq!(losses(&arena), (0, 1));
    let warnings = warnings.lock().expect("warnings");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    for value in ["kill=", "apple", "cannot be placed"] {
        assert!(warnings[0].contains(value), "missing {value:?} in {}", warnings[0]);
    }
}

#[test]
fn a_pile_lasts_its_configured_life_from_the_turn_it_appears() {
    let (mut arena, mut worker) = dropping(24, false);
    arena.kill(1, 1_000);
    answer_at(&mut arena, &mut worker, 1_150);
    arena.turn(1_800);

    arena.turn(31_799);
    assert_eq!(piles(&arena), [31]);
    arena.turn(31_800);

    assert_eq!(piles(&arena), Vec::<u32>::new());
}

#[test]
fn a_death_closed_without_a_proposal_loses_its_zen_once() {
    let (mut arena, mut worker) = dropping(24, true);
    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    arena.turn(1_200);

    worker.answer(reply);
    arena.turn(1_250);
    arena.turn(1_800);

    assert_eq!(piles(&arena), Vec::<u32>::new());
    assert_eq!(losses(&arena), (1, 0));
}

#[test]
fn a_full_zen_queue_loses_the_new_piles_but_still_grants_experience() {
    let (mut arena, mut worker) = held(paying("zen", 24), 2);
    drop_loot_with_capacity(&mut arena, false, NonZeroUsize::MIN);
    arena.kill(1, 1_000);
    answer_at(&mut arena, &mut worker, 1_050);
    arena.kill(2, 1_100);
    answer_at(&mut arena, &mut worker, 1_150);
    arena.turn(1_900);

    assert_eq!(experience_of(&arena, arena.hero), Some(48));
    assert_eq!(piles(&arena), [31]);
    assert_eq!(losses(&arena), (0, 1));
}

#[test]
fn a_death_the_queue_cannot_take_loses_its_zen_once() {
    let (mut arena, _worker) = held(paying("full", 24), 1);
    drop_loot(&mut arena, true);

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);

    assert_eq!(losses(&arena), (1, 0));
}

#[test]
fn a_rejected_proposal_loses_the_zen() {
    let rule = custom("nobody", "return { shares = {} }", &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);
    drop_loot(&mut arena, false);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);

    assert_eq!(losses(&arena), (1, 0));

    wait_for_zen(&mut arena, 1_000);
    assert_eq!(piles(&arena), Vec::<u32>::new());
}

#[test]
fn a_world_that_grants_no_experience_loses_the_zen() {
    let (mut arena, _worker) = held(paying("none", 24), 1);
    drop_loot(&mut arena, false);
    arena.sim.experience = None;

    arena.kill(1, 1_000);
    arena.turn(1_050);

    assert_eq!(losses(&arena), (1, 0));

    wait_for_zen(&mut arena, 1_000);
    assert_eq!(piles(&arena), Vec::<u32>::new());
}

fn stop_leveling_at(arena: &mut Arena, level: u16) {
    let points = LevelPoints::new(vec![PointTier {
        from_level: 2,
        points: 5,
    }]);
    let rules = ProgressionRules {
        maximum_level: level,
        maximum_stat_value: 64_000,
        stat_points: [(ClassKey("dark_knight".into()), points.expect("covers the first level"))].into(),
    };
    let waiting = ExperienceWaiting {
        capacity: NonZeroUsize::MIN,
        wait: Duration::from_millis(200),
    };
    arena.sim.world.set_progression_rules(rules, waiting);
}

#[test]
fn zen_follows_the_raw_share_even_when_the_experience_is_capped() {
    let (mut arena, mut worker) = dropping(100_000, false);
    // At the last level no level up trims the balance, so only the cap of the share can.
    stop_leveling_at(&mut arena, 7);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_800);

    assert_eq!(piles(&arena), [100_007]);
    assert_eq!(experience_of(&arena, arena.hero), Some(7_840));
}

#[test]
fn zen_uses_the_rate_in_force_at_the_death() {
    let (mut arena, mut worker) = dropping(3, false);
    arena.kill(1, 1_000);
    let later = KillRates::new(1.0, 1.0, 2_500.0).expect("finite rates");
    arena.sim.world.set_kill_rates(later);

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_800);

    assert_eq!(piles(&arena), [10]);
}

#[test]
fn a_zero_zen_rate_leaves_nothing_and_counts_no_loss() {
    let (mut arena, mut worker) = dropping(24, true);
    let none = KillRates::new(1.0, 1.0, 0.0).expect("finite rates");
    arena.sim.world.set_kill_rates(none);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);

    assert_eq!(losses(&arena), (0, 0));

    wait_for_zen(&mut arena, 1_000);
    assert_eq!(piles(&arena), Vec::<u32>::new());
}

#[test]
fn a_pile_above_what_a_character_carries_is_lost_alone() {
    let (mut arena, mut worker) = dropping(1_999_999_994, true);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_800);

    assert_eq!(piles(&arena), [1_999_999_994; 4]);
    assert_eq!(losses(&arena), (0, 1));
}

#[test]
fn every_pile_the_floor_has_no_room_for_is_counted() {
    let (mut arena, mut worker) = dropping(24, true);
    assert!(arena.sim.world.set_ground_capacity(1));
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_800);

    assert_eq!(piles(&arena), [31]);
    assert_eq!(losses(&arena), (0, 4));
}

#[test]
fn the_bundled_profile_declares_the_drop_numbers_of_the_repack() {
    let rules = generation().game_rules().loot.for_monsters();

    assert_eq!(
        rules,
        MonsterDropRules::new(MonsterDropNumbers {
            extra_zen: Some(ExtraZenRules {
                one_in: NonZeroU32::new(400).expect("positive"),
                remainder: 1,
                offset_from: -2,
                offset_count: NonZeroU8::new(3).expect("positive"),
            }),
            ..numbers(false)
        })
        .ok()
    );
}

#[test]
fn an_unpayable_pile_is_reported_with_its_death_and_values() {
    let (warnings, _guard) = capture("mu_world::world_thread::loot");
    let (mut arena, mut worker) = dropping(1_999_999_994, false);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);

    let warnings = warnings.lock().expect("warnings");
    let told = warnings.join("\n");
    for value in [
        "KillId(1)",
        "2000000001",
        "shares [1999999994]",
        "Zen rate 1",
        "finisher percent 0",
    ] {
        assert!(told.contains(value), "missing {value:?} in {told}");
    }
}

fn dress(arena: &mut Arena, attributes: CombatAttributes) {
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(PlayerCombat::entering(attributes, 110.0, 20.0).with_experience(0));
}

#[test]
fn zen_adds_the_bonus_the_finisher_had_at_the_death() {
    let (mut arena, mut worker) = dropping(24, false);
    let worn = |percent| CombatAttributes {
        zen_bonus_percent: percent,
        ..knight()
    };
    dress(&mut arena, worn(40));
    arena.kill(1, 1_000);
    dress(&mut arena, worn(0));

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_800);

    assert_eq!(piles(&arena), [40]);
}

/// A dies under XP ×1.5, B in the turn that publishes XP ×5; both proposals arrive after it.
fn die_around_a_publication(zen_before: f64, zen_after: f64) -> Arena {
    let rates = |experience, zen| KillRates::new(experience, 1.0, zen).expect("finite rates");
    let (mut arena, mut worker) = held(paying("rates-before", 3), 2);
    drop_loot(&mut arena, false);
    let mut initial = revision(1, 1.0, paying("rates-first", 3));
    initial.rates = rates(1.5, zen_before);
    arena.sim.world.set_kill_rates(initial.rates);
    let mut candidate = revision(2, 1.0, paying("rates-after", 3));
    candidate.rates = rates(5.0, zen_after);
    arena.kill(1, 1_000);

    arena.sim.publication = Some(Publication {
        base: 1,
        candidate: Arc::new(candidate),
        published: Published::new(initial),
        decision: Arc::default(),
        done: oneshot::channel().0,
    });
    arena.kill(2, 1_050);
    answer_at(&mut arena, &mut worker, 1_100);
    assert_eq!(experience_of(&arena, arena.hero), Some(4));
    answer_at(&mut arena, &mut worker, 1_150);
    assert_eq!(experience_of(&arena, arena.hero), Some(4 + 15));
    arena.turn(1_850);
    arena
}

#[test]
fn a_publication_leaves_each_death_its_own_experience_and_zen_rates() {
    let arena = die_around_a_publication(1.0, 2_500.0);

    assert_eq!(piles(&arena), [10, 7_507]);
    assert_eq!(losses(&arena), (0, 0));
}

#[test]
fn a_publication_of_the_experience_rate_alone_leaves_the_zen_as_it_was() {
    let arena = die_around_a_publication(2_500.0, 2_500.0);

    assert_eq!(piles(&arena), [7_507, 7_507]);
    assert_eq!(losses(&arena), (0, 0));
}

#[test]
fn a_death_whose_rule_fails_loses_its_zen_once() {
    let rule = custom("zen-failing", "error('broken rule')", &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);
    drop_loot(&mut arena, true);
    arena.kill(1, 1_000);

    answer_at(&mut arena, &mut worker, 1_050);
    arena.turn(1_500);

    assert_eq!(counts(&arena), (0, 1, 0));
    assert_eq!(losses(&arena), (1, 0));

    wait_for_zen(&mut arena, 1_000);
    assert_eq!(piles(&arena), Vec::<u32>::new());
}

#[test]
fn a_death_without_a_worker_counts_as_one_without_experience() {
    let (mut arena, _worker) = held(paying("none", 24), 1);
    drop_loot(&mut arena, false);
    arena.sim.experience = None;

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);
    arena.turn(1_100);

    assert_eq!(arena.handle.experience().without_experience, 2);
    assert_eq!(losses(&arena), (2, 0));
}

#[test]
fn a_death_without_a_worker_counts_even_when_nothing_was_drawn() {
    let (mut arena, _worker) = held(paying("none", 24), 1);
    arena.sim.experience = None;
    arena.sim.monster_loot = None;

    arena.kill(1, 1_000);
    arena.turn(1_050);

    assert_eq!(arena.handle.experience().without_experience, 1);
    assert_eq!(losses(&arena), (0, 0));
}

/// The warnings and the lost drops of one death paid `experience` under this Zen rate.
fn warnings_of_a_death(experience: u32, zen_rate: f64) -> (Vec<String>, u64) {
    let (warnings, _guard) = capture("mu_world::world_thread::loot");
    let (mut arena, mut worker) = dropping(experience, true);
    let rates = KillRates::new(1.0, 1.0, zen_rate).expect("finite rates");
    arena.sim.world.set_kill_rates(rates);
    arena.kill(1, 1_000);
    answer_at(&mut arena, &mut worker, 1_050);
    let told = warnings.lock().expect("warnings").clone();
    (told, losses(&arena).1)
}

#[test]
fn a_pile_above_the_cap_tells_which_pile_it_was_and_what_made_it() {
    let (warnings, drops_lost) = warnings_of_a_death(1_000_000, 2_500.0);
    assert_eq!(drops_lost, 5);

    let (ordinary, extra): (Vec<_>, Vec<_>) = warnings.iter().partition(|told| told.contains("ordinary pile:"));
    assert_eq!((ordinary.len(), extra.len()), (1, 4), "{warnings:?}");
    for value in ["2500000007", "Zen rate 2500.0", "finisher percent 0", "fixed extra 7.0"] {
        assert!(ordinary[0].contains(value), "missing {value:?} in {}", ordinary[0]);
    }
    for told in extra {
        for value in ["extra pile:", "2500000000", "shares [1000000]", "Zen rate 2500.0"] {
            assert!(told.contains(value), "missing {value:?} in {told}");
        }
        assert!(!told.contains("fixed extra"), "{told}");
    }
}

#[test]
fn a_fault_of_the_whole_death_is_told_once_as_such() {
    let (warnings, drops_lost) = warnings_of_a_death(24, 1e20);
    assert_eq!(drops_lost, 1);

    assert_eq!(warnings.len(), 1, "{warnings:?}");
    for value in [
        "whole death:",
        "base 24",
        "shares [24]",
        "Zen rate 100000000000000000000.0",
    ] {
        assert!(warnings[0].contains(value), "missing {value:?} in {}", warnings[0]);
    }
}

#[test]
fn without_a_worker_unpaid_zen_is_counted_without_a_warning_for_each_death() {
    let (warnings, _guard) = capture("mu_world::world_thread::loot");
    let (mut arena, _worker) = held(paying("none", 24), 1);
    drop_loot(&mut arena, false);
    arena.sim.experience = None;

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);

    assert_eq!(arena.handle.experience().without_experience, 2);
    assert_eq!(losses(&arena), (2, 0));
    let warnings = warnings.lock().expect("warnings");
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn zen_lost_with_a_worker_at_work_is_still_warned() {
    let (warnings, _guard) = capture("mu_world::world_thread::loot");
    let (mut arena, _worker) = held(paying("full", 24), 1);
    drop_loot(&mut arena, false);

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);

    assert_eq!(losses(&arena), (1, 0));
    let warnings = warnings.lock().expect("warnings");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("KillId(2)"), "{warnings:?}");
}

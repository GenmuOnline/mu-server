//! Behavior of dying: penalties, the dropped item, respawning and settling the Zen loss.

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use game::{
    Cell, CharacterSlot, DeathRules, Dice, ExperienceBand, ItemDrop, LevelTier, LevelTiers, MapNumber, PenaltyReply,
    PenaltySettlement, RankPenalty, Reputation, RespawnArea, Terrain,
};

struct Scripted(Vec<(u32, u32)>);

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        assert!(!self.0.is_empty(), "unexpected roll of {sides}");
        let (expected_sides, value) = self.0.remove(0);
        assert_eq!(sides.get(), expected_sides);
        value
    }
}

fn tiers(table: &[(u16, u8)]) -> LevelTiers {
    let table = table
        .iter()
        .map(|&(from_level, percent)| LevelTier { from_level, percent });
    LevelTiers::new(table.collect()).unwrap_or_else(|| panic!("invalid level tiers"))
}

fn drop_one_in(one_in: u32, equipment_attempts: u8) -> Option<ItemDrop> {
    Some(ItemDrop {
        one_in: NonZeroU32::new(one_in).unwrap_or_else(|| panic!("drop denominator must be positive")),
        equipment_attempts,
        backpack_attempts: 64,
    })
}

// The repack's hero numbers, which its profile also gives the common character.
fn hero() -> RankPenalty {
    RankPenalty {
        experience: tiers(&[(6, 2), (221, 1)]),
        zen: tiers(&[(1, 1), (100, 2), (200, 0), (201, 3)]),
        main_vault_zen: LevelTiers::default(),
        item_drop: drop_one_in(32, 0),
    }
}

fn nothing() -> RankPenalty {
    RankPenalty {
        experience: LevelTiers::default(),
        zen: LevelTiers::default(),
        main_vault_zen: LevelTiers::default(),
        item_drop: None,
    }
}

// Level 50 band of the experience table.
const FLOOR: u64 = 1_392_580;
const CEILING: u64 = 1_475_000;
const LEVEL_50: ExperienceBand = ExperienceBand {
    floor: FLOOR,
    ceiling: CEILING,
};

fn band(floor: u64, ceiling: u64) -> ExperienceBand {
    ExperienceBand { floor, ceiling }
}

#[test]
fn a_level_50_character_halfway_through_the_band_loses_two_percent_of_the_band() {
    let halfway = FLOOR + (CEILING - FLOOR) / 2;
    assert_eq!(hero().experience_after_death(50, halfway, LEVEL_50), halfway - 1_648);
}

#[test]
fn a_level_5_character_loses_no_experience_and_level_6_does() {
    assert_eq!(hero().experience_after_death(5, 5_000, band(1_000, 101_000)), 5_000);
    assert_eq!(hero().experience_after_death(6, 5_000, band(1_000, 101_000)), 3_000);
}

#[test]
fn the_experience_loss_stops_at_the_floor_of_the_level() {
    assert_eq!(hero().experience_after_death(50, FLOOR + 100, LEVEL_50), FLOOR);
    assert_eq!(hero().experience_after_death(50, FLOOR, LEVEL_50), FLOOR);
}

#[test]
fn the_loss_halves_after_level_220() {
    assert_eq!(hero().experience_after_death(220, 5_000, band(0, 100_000)), 3_000);
    assert_eq!(hero().experience_after_death(221, 5_000, band(0, 100_000)), 4_000);
}

#[test]
fn zen_is_lost_from_the_backpack_by_level() {
    for (level, left) in [
        (50, 9_900),
        (99, 9_900),
        (100, 9_800),
        (150, 9_800),
        (199, 9_800),
        (200, 10_000),
        (201, 9_700),
        (250, 9_700),
    ] {
        assert_eq!(hero().carried_zen_after_death(level, 10_000), left, "level {level}");
    }
}

#[test]
fn a_balance_under_one_hundred_loses_nothing_and_the_rest_is_truncated() {
    assert_eq!(hero().carried_zen_after_death(201, 99), 99);
    assert_eq!(hero().carried_zen_after_death(201, 199), 196);
    assert_eq!(hero().carried_zen_after_death(201, 0), 0);
}

#[test]
fn no_main_vault_zen_is_lost_unless_the_rank_asks_for_it() {
    assert_eq!(hero().main_vault_zen_after_death(250, 50_000), 50_000);
}

#[test]
fn main_vault_zen_follows_its_own_tiers_and_not_the_backpack_ones() {
    let rank = RankPenalty {
        main_vault_zen: tiers(&[(50, 10), (200, 0)]),
        ..hero()
    };
    for (level, left) in [(49, 10_000), (50, 9_000), (199, 9_000), (200, 10_000)] {
        assert_eq!(rank.main_vault_zen_after_death(level, 10_000), left, "level {level}");
    }
    assert_eq!(rank.carried_zen_after_death(50, 10_000), 9_900);
}

#[test]
fn the_main_vault_loss_truncates_before_multiplying_and_never_overflows() {
    let rank = RankPenalty {
        main_vault_zen: tiers(&[(1, 100)]),
        ..nothing()
    };
    assert_eq!(rank.main_vault_zen_after_death(50, 199), 99);
    assert_eq!(rank.main_vault_zen_after_death(50, u64::MAX), u64::MAX % 100);
}

#[test]
fn every_number_at_zero_means_no_penalty_and_no_roll() {
    let rules = nothing();
    assert_eq!(rules.experience_after_death(250, 5_000, band(0, 100_000)), 5_000);
    assert_eq!(rules.carried_zen_after_death(250, 10_000), 10_000);
    assert_eq!(rules.roll_dropped_item(&[0], &[3], &mut Scripted(vec![])), None);
}

#[test]
fn a_zero_over_32_drops_the_item_of_the_rolled_backpack_cell() {
    let mut dice = Scripted(vec![(32, 0), (64, 7), (64, 3)]);
    assert_eq!(
        hero().roll_dropped_item(&[0], &[3], &mut dice),
        Some(CharacterSlot::Backpack(3))
    );
}

#[test]
fn any_other_value_over_32_drops_nothing() {
    let mut dice = Scripted(vec![(32, 31)]);
    assert_eq!(hero().roll_dropped_item(&[0], &[3], &mut dice), None);
}

#[test]
fn missing_every_backpack_attempt_drops_nothing() {
    let mut rolls = vec![(32, 0)];
    rolls.extend([(64, 1); 64]);
    let mut dice = Scripted(rolls);
    assert_eq!(hero().roll_dropped_item(&[], &[3], &mut dice), None);
    assert!(dice.0.is_empty());
}

#[test]
fn an_empty_character_drops_nothing() {
    let mut dice = Scripted(vec![(32, 0)]);
    assert_eq!(hero().roll_dropped_item(&[], &[], &mut dice), None);
}

#[test]
fn a_rank_that_loses_equipment_tries_it_before_the_backpack() {
    let rules = RankPenalty {
        item_drop: drop_one_in(8, 24),
        ..hero()
    };
    let mut dice = Scripted(vec![(8, 0), (12, 4)]);
    assert_eq!(
        rules.roll_dropped_item(&[4], &[3], &mut dice),
        Some(CharacterSlot::Equipment(4))
    );

    let mut rolls = vec![(8, 0)];
    rolls.extend([(12, 4); 24]);
    rolls.push((64, 3));
    let mut dice = Scripted(rolls);
    assert_eq!(
        rules.roll_dropped_item(&[7], &[3], &mut dice),
        Some(CharacterSlot::Backpack(3))
    );
}

#[test]
fn tiers_reject_levels_out_of_order_and_percentages_over_one_hundred() {
    let tier = |from_level, percent| LevelTier { from_level, percent };
    assert!(LevelTiers::new(vec![tier(6, 2), tier(6, 1)]).is_none());
    assert!(LevelTiers::new(vec![tier(221, 1), tier(6, 2)]).is_none());
    assert!(LevelTiers::new(vec![tier(1, 101)]).is_none());
}

fn lorencia() -> RespawnArea {
    RespawnArea::new(Cell { x: 130, y: 116 }, Cell { x: 150, y: 136 })
        .unwrap_or_else(|| panic!("invalid test respawn area"))
}

fn rules() -> DeathRules {
    DeathRules {
        respawn_after: Duration::from_secs(5),
        respawn_pulse_milliseconds: NonZeroU32::MIN.saturating_add(999),
        hero_system: true,
        pvp_item_drop: None,
        respawn_attempts: 50,
        respawn_areas: BTreeMap::from([(MapNumber(0), lorencia())]),
        ranks: std::array::from_fn(|index| if index == 2 { hero() } else { nothing() }),
    }
}

#[test]
fn the_penalty_of_the_rank_held_at_death_applies() {
    let rules = rules();
    assert_eq!(
        rules.penalty(Reputation::Commoner).carried_zen_after_death(50, 10_000),
        9_900
    );
    assert_eq!(
        rules.penalty(Reputation::Hero).carried_zen_after_death(50, 10_000),
        10_000
    );
    assert_eq!(
        rules.penalty(Reputation::Murderer).carried_zen_after_death(50, 10_000),
        10_000
    );
}

#[test]
fn a_character_respawns_on_the_first_state_pulse_after_five_seconds() {
    let rules = rules();
    let at = Duration::from_millis;
    for (died_at, due) in [(0, 6_000), (1, 6_000), (999, 6_000), (1_000, 7_000), (100_500, 106_000)] {
        assert_eq!(rules.respawn_at(at(died_at)), at(due), "died at {died_at}");
        assert!(!rules.may_respawn(at(died_at), at(due - 1)));
        assert!(rules.may_respawn(at(died_at), at(due)));
    }
}

#[test]
fn a_death_between_milliseconds_still_waits_more_than_five_seconds() {
    let died_at = Duration::from_micros(999_500);
    assert_eq!(rules().respawn_at(died_at), Duration::from_secs(6));
}

#[test]
fn loading_raises_the_three_best_ranks_to_hero_only_under_the_hero_system() {
    let ranks = [
        Reputation::GreatHero,
        Reputation::Hero,
        Reputation::Commoner,
        Reputation::Warned,
        Reputation::Outlaw,
        Reputation::Murderer,
    ];
    let on = rules();
    let off = DeathRules {
        hero_system: false,
        pvp_item_drop: None,
        ..rules()
    };
    for (index, rank) in ranks.into_iter().enumerate() {
        let loaded = if index < 3 { Reputation::Hero } else { rank };
        assert_eq!(on.rank_on_load(rank), loaded, "{rank:?}");
        assert_eq!(off.rank_on_load(rank), rank, "{rank:?}");
    }
}

#[test]
fn a_rank_reached_during_the_session_is_not_normalized_at_death() {
    assert_eq!(rules().penalty(Reputation::Commoner), &hero());
    assert_eq!(rules().penalty(Reputation::Hero), &nothing());
}

fn walled_except(open: Cell) -> Terrain {
    let mut cells = Box::new([0x04_u8; 65_536]);
    cells[usize::from(open.y) * 256 + usize::from(open.x)] = 0;
    Terrain::new(cells)
}

const FELL: Cell = Cell { x: 7, y: 9 };

#[test]
fn respawning_draws_again_until_the_cell_can_be_walked() {
    let terrain = walled_except(Cell { x: 149, y: 135 });
    let mut dice = Scripted(vec![(20, 0), (20, 0), (20, 19), (20, 19)]);
    let cell = rules().respawn_cell(MapNumber(0), &terrain, FELL, &mut dice);
    assert_eq!(cell, Cell { x: 149, y: 135 });
}

#[test]
fn a_character_comes_back_where_it_fell_after_the_configured_draws_fail() {
    let terrain = walled_except(Cell { x: 1, y: 1 });
    let mut dice = Scripted([(20, 0); 100].to_vec());
    assert_eq!(rules().respawn_cell(MapNumber(0), &terrain, FELL, &mut dice), FELL);
    assert!(dice.0.is_empty());
}

#[test]
fn a_map_without_a_respawn_area_keeps_the_character_in_place() {
    let terrain = walled_except(Cell { x: 1, y: 1 });
    let cell = rules().respawn_cell(MapNumber(9), &terrain, FELL, &mut Scripted(vec![]));
    assert_eq!(cell, FELL);
}

#[test]
fn an_area_needs_at_least_one_cell() {
    let cell = Cell { x: 10, y: 10 };
    assert!(RespawnArea::new(cell, cell).is_none());
}

// The command stands for the storage one: its identifier and the balance planned with it.
type Command = (u32, u64);
const FIRST: Command = (1, 10_000);
const SECOND: Command = (2, 500);

fn sent_first() -> PenaltySettlement<Command> {
    let mut settlement = PenaltySettlement::default();
    assert_eq!(settlement.next_command(false, || FIRST), Some(FIRST));
    settlement
}

#[test]
fn a_death_waits_while_an_operation_of_the_character_is_reserved() {
    let mut settlement = PenaltySettlement::<Command>::default();
    assert_eq!(settlement.next_command(true, || FIRST), None);
    assert_eq!(settlement.next_command(false, || SECOND), Some(SECOND));
}

#[test]
fn a_command_in_flight_is_not_sent_twice() {
    let mut settlement = sent_first();
    assert_eq!(settlement.next_command(false, || SECOND), None);
}

#[test]
fn an_unknown_outcome_resends_the_same_command_once_nothing_is_reserved() {
    let mut settlement = sent_first();
    settlement.resolve(&FIRST, PenaltyReply::Unknown);
    assert_eq!(settlement.next_command(true, || SECOND), None);
    assert_eq!(settlement.next_command(false, || SECOND), Some(FIRST));
    assert!(!settlement.is_settled());
}

#[test]
fn a_balance_that_changed_before_the_commit_plans_a_new_command() {
    let mut settlement = sent_first();
    settlement.resolve(&FIRST, PenaltyReply::Stale);
    assert_eq!(settlement.next_command(false, || SECOND), Some(SECOND));
}

#[test]
fn a_late_answer_to_a_replaced_command_does_not_touch_the_new_one() {
    for late in [
        PenaltyReply::Stale,
        PenaltyReply::Unknown,
        PenaltyReply::Refused,
        PenaltyReply::Committed,
    ] {
        let mut settlement = sent_first();
        settlement.resolve(&FIRST, PenaltyReply::Stale);
        settlement.next_command(false, || SECOND);
        settlement.resolve(&FIRST, late);
        assert!(!settlement.is_settled(), "{late:?}");
        assert_eq!(settlement.next_command(false, || (3, 1)), None, "{late:?}");
    }
}

#[test]
fn an_answer_arriving_after_the_timeout_still_counts() {
    let mut settlement = sent_first();
    settlement.resolve(&FIRST, PenaltyReply::Unknown);
    settlement.resolve(&FIRST, PenaltyReply::Committed);
    assert!(settlement.is_settled());
}

#[test]
fn a_committed_or_refused_penalty_is_never_charged_again() {
    for reply in [PenaltyReply::Committed, PenaltyReply::Refused] {
        let mut settlement = sent_first();
        settlement.resolve(&FIRST, reply);
        assert!(settlement.is_settled());
        settlement.resolve(&FIRST, PenaltyReply::Stale);
        assert_eq!(settlement.next_command(false, || SECOND), None);
    }
}

#[test]
fn a_reply_before_anything_was_sent_changes_nothing() {
    let mut settlement = PenaltySettlement::<Command>::default();
    settlement.resolve(&FIRST, PenaltyReply::Committed);
    assert!(!settlement.is_settled());
}

#[test]
fn a_full_percentage_takes_at_most_what_is_there() {
    let rules = RankPenalty {
        experience: tiers(&[(1, 100)]),
        zen: tiers(&[(1, 100)]),
        ..nothing()
    };
    assert!(
        LevelTiers::new(vec![LevelTier {
            from_level: 1,
            percent: 101
        }])
        .is_none()
    );
    assert_eq!(rules.experience_after_death(50, FLOOR + 7, LEVEL_50), FLOOR);
    assert_eq!(rules.carried_zen_after_death(50, 10_000), 0);
    assert_eq!(rules.carried_zen_after_death(50, 199), 99);
}

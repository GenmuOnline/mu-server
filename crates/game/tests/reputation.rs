use game::Reputation::*;
use game::{Reputation, ReputationState};

fn state(rank: Reputation, murders: i32, progress: u32) -> ReputationState {
    ReputationState {
        rank,
        murders,
        progress,
    }
}

#[test]
fn innocent_kills_start_the_count_then_climb_to_murderer_and_stop_at_one_hundred() {
    for (before, after) in [
        (state(Hero, -2, 14), state(Warned, 1, 0)),
        (state(Warned, 1, 1), state(Outlaw, 2, 0)),
        (state(Outlaw, 2, 1), state(Murderer, 3, 0)),
        (state(Murderer, 99, 1), state(Murderer, 100, 0)),
    ] {
        assert_eq!(before.after_kill(Warned, 20), Some(after));
    }
    assert_eq!(state(Murderer, 100, 0).after_kill(Commoner, 20), None);
}

#[test]
fn a_murderer_over_twenty_reduces_only_an_innocent_killers_count() {
    let start = state(Commoner, 0, 50);
    assert_eq!(start.after_kill(Murderer, 20), None);
    assert_eq!(start.after_kill(Outlaw, 50), None);
    assert_eq!(state(Warned, 1, 0).after_kill(Murderer, 21), None);
    assert_eq!(start.after_kill(Murderer, 21), Some(state(Commoner, -1, 50)));
    assert_eq!(state(Hero, -1, 50).after_kill(Murderer, 21), Some(state(Hero, -2, 50)));
    assert_eq!(
        state(Hero, -2, 50).after_kill(Murderer, 21),
        Some(state(GreatHero, -3, 0))
    );
}

#[test]
fn the_floor_preserves_grade_three_but_recomputes_grade_two() {
    assert_eq!(state(Commoner, -3, 50).after_kill(Murderer, 21), None);
    assert_eq!(
        state(Hero, -3, 50).after_kill(Murderer, 21),
        Some(state(GreatHero, -3, 0))
    );
}

#[test]
fn recovery_spends_whole_steps_toward_neutral_and_keeps_the_remainder() {
    let cost = std::num::NonZeroU32::new(11).unwrap();
    assert_eq!(
        state(Murderer, 37, 4).recover(7, cost).collect::<Vec<_>>(),
        vec![state(Outlaw, 2, 0)]
    );
    assert_eq!(
        state(GreatHero, -3, 0).recover(30, cost).collect::<Vec<_>>(),
        vec![state(Hero, -1, 19), state(Commoner, 0, 0)]
    );
    assert_eq!(state(Commoner, 0, 0).recover(70, cost).next(), None);
}

#[test]
fn recovery_spends_the_full_award_before_limiting_the_stored_balance() {
    let cost = std::num::NonZeroU32::new(1_500_000_000).unwrap();
    assert_eq!(
        state(Outlaw, 2, 0).recover(3_000_000_000, cost).collect::<Vec<_>>(),
        [state(Warned, 1, 1_500_000_000), state(Commoner, 0, 0)]
    );
    assert_eq!(
        state(Murderer, 9, 0).recover(6_000_000_000, cost).collect::<Vec<_>>(),
        [
            state(Outlaw, 2, 2_147_483_647),
            state(Warned, 1, 2_147_483_647),
            state(Commoner, 0, 0),
        ]
    );
}

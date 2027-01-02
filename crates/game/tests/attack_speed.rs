use std::num::NonZeroU8;
use std::time::Duration;

use game::{AttackBudget, AttackSpeedError, AttackSpeedMode, AttackSpeedRules, AttackVerdict};

/// Speed 51 gives 528 ms with the 1.02i V values.
const KRIS: u32 = 51;

fn ms(milliseconds: u64) -> Duration {
    Duration::from_millis(milliseconds)
}

fn saving(credits: u8, mode: AttackSpeedMode) -> Result<AttackSpeedRules, AttackSpeedError> {
    let credits = NonZeroU8::MIN.saturating_add(credits - 1);
    AttackSpeedRules::new(mode, credits, ms(800), Duration::from_micros(5_330), ms(200))
}

fn rules(mode: AttackSpeedMode) -> AttackSpeedRules {
    let Ok(rules) = saving(2, mode) else {
        unreachable!("the 1.02i values are usable");
    };
    rules
}

fn limit() -> AttackSpeedRules {
    rules(AttackSpeedMode::Limit)
}

/// A budget that has just used its two saved swings at time zero.
fn spent() -> AttackBudget {
    let mut budget = AttackBudget::default();
    for _ in 0..2 {
        assert_eq!(budget.swing(&limit(), KRIS, ms(0)), AttackVerdict::Paid);
    }
    budget
}

#[test]
fn the_interval_follows_the_1_02i_speed_formula() {
    let cases = [
        (0, 800),
        (51, 528),
        (58, 490),
        (60, 480),
        (67, 442),
        (100, 267),
        (112, 203),
    ];
    for (speed, interval) in cases {
        assert_eq!(limit().interval(speed), ms(interval), "speed {speed}");
    }
}

#[test]
fn no_speed_goes_below_the_minimum_interval() {
    for speed in [113, 150, 1_000, u32::MAX] {
        assert_eq!(limit().interval(speed), ms(200), "speed {speed}");
    }
}

#[test]
fn two_swings_land_at_once_and_a_third_does_not() {
    let mut budget = spent();
    assert_eq!(budget.swing(&limit(), KRIS, ms(0)), AttackVerdict::Refused);
}

#[test]
fn a_swing_is_earned_exactly_when_the_interval_ends() {
    let mut budget = spent();
    let early = ms(528) - Duration::from_nanos(1);
    assert_eq!(budget.swing(&limit(), KRIS, early), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), KRIS, ms(528)), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, ms(528)), AttackVerdict::Refused);
}

#[test]
fn refused_swings_do_not_postpone_the_next_one() {
    let mut budget = spent();
    for at in (1..528).step_by(7) {
        assert_eq!(budget.swing(&limit(), KRIS, ms(at)), AttackVerdict::Refused, "at {at}");
    }
    assert_eq!(budget.swing(&limit(), KRIS, ms(528)), AttackVerdict::Paid);
}

#[test]
fn the_part_of_a_swing_already_earned_is_kept() {
    let mut budget = spent();
    assert_eq!(budget.swing(&limit(), KRIS, ms(800)), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, ms(1_056)), AttackVerdict::Paid);
}

#[test]
fn a_long_rest_saves_no_more_than_two_swings() {
    let mut budget = spent();
    let later = Duration::from_secs(3_600);
    assert_eq!(budget.swing(&limit(), KRIS, later), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, later), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, later), AttackVerdict::Refused);
}

#[test]
fn the_client_frame_rate_does_not_change_how_many_swings_land() {
    for frames_per_second in [25, 60, 144] {
        let mut budget = AttackBudget::default();
        let landed = (0..=10 * frames_per_second)
            .map(|frame| Duration::from_secs(1) * frame / frames_per_second)
            .filter(|&now| budget.swing(&limit(), KRIS, now).lands())
            .count();
        // Two saved swings and one for each of the 18 whole intervals in ten seconds.
        assert_eq!(landed, 20, "{frames_per_second} FPS");
    }
}

#[test]
fn a_clock_that_goes_back_earns_nothing() {
    let mut budget = AttackBudget::default();
    assert_eq!(budget.swing(&limit(), KRIS, ms(10_000)), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, ms(0)), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, ms(5_000)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), KRIS, ms(10_527)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), KRIS, ms(10_528)), AttackVerdict::Paid);
}

#[test]
fn an_enormous_time_fills_the_budget_without_overflowing() {
    let mut budget = spent();
    assert_eq!(budget.swing(&limit(), KRIS, Duration::MAX), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, Duration::MAX), AttackVerdict::Paid);
    assert_eq!(budget.swing(&limit(), KRIS, Duration::MAX), AttackVerdict::Refused);
}

#[test]
fn changing_to_a_faster_weapon_gives_no_swing() {
    let mut budget = spent();
    budget.retime(&limit(), 150, ms(0));
    assert_eq!(budget.swing(&limit(), 150, ms(0)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), 150, ms(199)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), 150, ms(200)), AttackVerdict::Paid);
}

#[test]
fn changing_weapon_keeps_the_part_of_a_swing_already_earned() {
    let mut budget = spent();
    // Half of 528 ms is earned, so half of 800 ms is left.
    budget.retime(&limit(), 0, ms(264));
    assert_eq!(budget.swing(&limit(), 0, ms(663)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), 0, ms(664)), AttackVerdict::Paid);
}

#[test]
fn time_already_waited_counts_at_the_speed_it_was_waited_with() {
    let mut budget = spent();
    assert_eq!(budget.swing(&limit(), 150, ms(264)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), 150, ms(363)), AttackVerdict::Refused);
    assert_eq!(budget.swing(&limit(), 150, ms(364)), AttackVerdict::Paid);
}

#[test]
fn observing_lands_the_excess_swing_and_reports_it() {
    let observe = rules(AttackSpeedMode::Observe);
    let mut budget = spent();
    let verdict = budget.swing(&observe, KRIS, ms(1));
    assert_eq!(verdict, AttackVerdict::ExcessAllowed);
    assert!(verdict.lands());
    assert!(!AttackVerdict::Refused.lands());
}

#[test]
fn both_modes_spend_and_earn_the_same() {
    let observe = rules(AttackSpeedMode::Observe);
    let mut watched = AttackBudget::default();
    let mut limited = AttackBudget::default();
    for at in (0..5_000).step_by(90) {
        let seen = watched.swing(&observe, KRIS, ms(at));
        let enforced = limited.swing(&limit(), KRIS, ms(at));
        assert_eq!(seen == AttackVerdict::Paid, enforced == AttackVerdict::Paid, "at {at}");
    }
    assert_eq!(watched, limited);
}

#[test]
fn a_profile_with_fewer_saved_swings_takes_the_extra_one_away() {
    let one = saving(1, AttackSpeedMode::Limit).expect("one saved swing");
    let mut budget = AttackBudget::default();
    assert_eq!(budget.swing(&limit(), KRIS, ms(0)), AttackVerdict::Paid);
    budget.retime(&one, KRIS, ms(528));
    assert_eq!(budget.swing(&one, KRIS, ms(528)), AttackVerdict::Paid);
    assert_eq!(budget.swing(&one, KRIS, ms(528)), AttackVerdict::Refused);
}

#[test]
fn rules_that_cannot_work_are_refused() {
    let build = |credits: u8, base, minimum| {
        let credits = NonZeroU8::new(credits).expect("credits");
        AttackSpeedRules::new(AttackSpeedMode::Observe, credits, base, ms(5), minimum)
    };
    assert_eq!(build(3, ms(800), ms(200)), Err(AttackSpeedError::TooManyCredits(3)));
    assert_eq!(build(2, ms(800), ms(0)), Err(AttackSpeedError::ZeroMinimum));
    assert_eq!(
        build(2, ms(199), ms(200)),
        Err(AttackSpeedError::MinimumAboveBase {
            minimum: ms(200),
            base: ms(199)
        })
    );
    assert_eq!(
        build(2, Duration::MAX, ms(200)),
        Err(AttackSpeedError::BaseTooLong(Duration::MAX))
    );
}

#[test]
fn five_minutes_at_the_allowed_rate_tolerate_variable_arrival_delay() {
    let mut budget = AttackBudget::default();
    let delays = [65, 28, 51, 92, 39, 72, 44, 56];
    for (index, sent) in (0..300_000).step_by(528).enumerate() {
        let arrival = sent + delays[index % delays.len()];
        assert_eq!(
            budget.swing(&limit(), KRIS, ms(arrival)),
            AttackVerdict::Paid,
            "arrival {arrival}"
        );
    }
}

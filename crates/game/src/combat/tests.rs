use std::collections::VecDeque;
use std::num::NonZeroU32;

use super::*;
use crate::{Dice, ShareMode};

const REPACK: HitRules = HitRules {
    lucky_hit_percent: 3,
    lucky_damage_percent: 20,
    excellent_extra_percent: 20,
};

/// Rolls in order, each with the number of sides the game is expected to ask for.
struct Scripted(VecDeque<(u32, u32)>);

impl Scripted {
    fn new(rolls: impl IntoIterator<Item = (u32, u32)>) -> Self {
        Self(rolls.into_iter().collect())
    }

    fn spent(&self) {
        assert!(self.0.is_empty(), "unused rolls: {:?}", self.0);
    }
}

impl Dice for Scripted {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        let Some((expected, value)) = self.0.pop_front() else {
            panic!("unexpected roll with {sides} sides");
        };
        assert_eq!(sides.get(), expected, "sides of the roll");
        value
    }
}

const BULL_FIGHTER_EVASION: u32 = 6;
const BULL_FIGHTER_DEFENSE: u32 = 6;

fn range(min: u32, max: u32) -> DamageRange {
    DamageRange { min, max }
}

/// A level 1 Dark Knight with empty hands.
fn unarmed() -> PhysicalDamage {
    PhysicalDamage {
        right: range(4, 7),
        left: range(4, 7),
        counted: CountedHands::Left,
        bonus: 0,
        boosts: Vec::new(),
        ignore_defense_rate: 0,
        critical_rate: 0,
        excellent_rate: 0,
    }
}

/// The right hand holding the excellent Kris of the worked example.
fn kris() -> PhysicalDamage {
    PhysicalDamage {
        right: range(44, 55),
        counted: CountedHands::Right,
        ..unarmed()
    }
}

fn attacker(level: u16, attack_rating: u32, damage: PhysicalDamage) -> Attacker {
    Attacker {
        alive: true,
        life: 100.0,
        level,
        attack_rating,
        reach: 18,
        share: ShareMode::Individual,
        damage,
        spellcasting: None,
        substitutions: Substitutions::default(),
        zen_bonus_percent: 0,
    }
}

fn defender(evasion: u32, defense: u32) -> Defender {
    Defender {
        evasion,
        defense,
        resistances: Resistances::default(),
        running: Ailments::default(),
    }
}

fn engagement_rules() -> EngagementRules {
    EngagementRules {
        noticed_turns: std::num::NonZeroU8::MIN.saturating_add(29),
        hit_turns: std::num::NonZeroU8::MIN.saturating_add(9),
        blocked_turns: std::num::NonZeroU8::MIN.saturating_add(9),
        flee_turns: std::num::NonZeroU8::MIN.saturating_add(1),
        interrupted_turns: std::num::NonZeroU8::MIN,
        rest_one_in: NonZeroU32::MIN.saturating_add(1),
        summon_neighbor_one_in: NonZeroU32::MIN.saturating_add(2),
        interrupt_min_damage: NonZeroU32::MIN.saturating_add(4),
        interrupt_one_in: NonZeroU32::MIN.saturating_add(25),
    }
}

fn swing(attacker: &Attacker, defender: Defender, dice: &mut Scripted) -> AttackOutcome {
    resolve_hit(attacker, defender, (REPACK, engagement_rules()), dice).expect("the damage is valid")
}

fn strike(attacker: &Attacker, evasion: u32, defense: u32, dice: &mut Scripted) -> Hit {
    swing(attacker, defender(evasion, defense), dice).hit
}

fn damaged(amount: u32) -> Hit {
    Hit::Damaged {
        amount,
        critical: false,
        excellent: false,
        ignored_defense: false,
    }
}

#[test]
fn a_lucky_excellent_hit_uses_the_selected_odds_and_both_damage_percentages() {
    let rules = HitRules {
        lucky_hit_percent: 17,
        lucky_damage_percent: 35,
        excellent_extra_percent: 40,
    };
    let damage = PhysicalDamage {
        excellent_rate: 10,
        ..kris()
    };
    let attacker = attacker(1, 5, damage);
    let defender = defender(BULL_FIGHTER_EVASION, BULL_FIGHTER_DEFENSE);

    let mut dice = Scripted::new([(100, 16), (100, 0), (12, 0), (4, 0), (26, 1)]);
    let result =
        resolve_hit(&attacker, defender, (rules, engagement_rules()), &mut dice).expect("a lucky Excellent hit");
    assert_eq!(
        result.hit,
        Hit::Damaged {
            amount: 24,
            critical: false,
            excellent: true,
            ignored_defense: false,
        }
    );
    dice.spent();

    let mut dice = Scripted::new([(100, 17)]);
    let result =
        resolve_hit(&attacker, defender, (rules, engagement_rules()), &mut dice).expect("a miss at the threshold");
    assert_eq!(result.hit, Hit::Missed);
}

#[test]
fn an_interruption_obeys_the_damage_threshold_and_die() {
    let rules = EngagementRules {
        interrupt_one_in: NonZeroU32::MIN.saturating_add(6),
        interrupt_min_damage: NonZeroU32::MIN.saturating_add(9),
        ..engagement_rules()
    };
    let mut dice = Scripted::new([(7, 1), (7, 0)]);
    assert!(!provokes(damaged(9), rules, &mut dice));
    assert!(!provokes(damaged(10), rules, &mut dice));
    assert!(provokes(damaged(10), rules, &mut dice));
    dice.spent();
}

#[test]
fn accuracy_above_evasion_compares_twice_the_roll() {
    for (roll, expected) in [
        (2, Accuracy::Miss),
        (3, Accuracy::Full),
        (5, Accuracy::Full),
        (6, Accuracy::Full),
    ] {
        let mut dice = Scripted::new([(42, roll)]);
        assert_eq!(
            roll_accuracy(42, BULL_FIGHTER_EVASION, REPACK, &mut dice),
            expected,
            "roll {roll}"
        );
    }
}

#[test]
fn accuracy_that_wraps_around_twice_the_rating_can_miss_again() {
    let mut dice = Scripted::new([(42, 22)]);
    assert_eq!(
        roll_accuracy(42, BULL_FIGHTER_EVASION, REPACK, &mut dice),
        Accuracy::Miss
    );
}

#[test]
fn accuracy_below_evasion_hits_three_times_in_a_hundred() {
    for (roll, expected) in [(2, Accuracy::Reduced), (3, Accuracy::Miss)] {
        let mut dice = Scripted::new([(100, roll)]);
        assert_eq!(
            roll_accuracy(5, BULL_FIGHTER_EVASION, REPACK, &mut dice),
            expected,
            "roll {roll}"
        );
    }
}

#[test]
fn no_accuracy_against_no_evasion_misses_without_rolling() {
    assert_eq!(roll_accuracy(0, 0, REPACK, &mut Scripted::new([])), Accuracy::Miss);
}

#[test]
fn a_miss_rolls_no_damage() {
    let mut dice = Scripted::new([(42, 2)]);
    let hit = strike(&attacker(1, 42, unarmed()), BULL_FIGHTER_EVASION, 0, &mut dice);
    assert_eq!(hit, Hit::Missed);
    dice.spent();
}

#[test]
fn a_hit_takes_defense_from_the_roll_of_the_counted_hand() {
    let mut dice = Scripted::new([(42, 3), (4, 0), (4, 3)]);
    let hit = strike(
        &attacker(1, 42, unarmed()),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(1));
    dice.spent();
}

#[test]
fn a_reduced_hit_keeps_a_fifth_of_the_damage() {
    let mut dice = Scripted::new([(100, 2), (12, 11), (4, 0)]);
    let hit = strike(&attacker(1, 5, kris()), BULL_FIGHTER_EVASION, 45, &mut dice);
    assert_eq!(hit, damaged(2));
}

#[test]
fn an_exact_zero_stays_below_a_level_ten_floor() {
    let mut dice = Scripted::new([(42, 3), (4, 0), (4, 2)]);
    let hit = strike(
        &attacker(1, 42, unarmed()),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(0));
}

#[test]
fn negative_damage_rises_to_one() {
    let mut dice = Scripted::new([(42, 3), (4, 0), (4, 0)]);
    let hit = strike(
        &attacker(1, 42, unarmed()),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(1));
}

#[test]
fn damage_never_drops_below_a_tenth_of_the_level() {
    let mut dice = Scripted::new([(135, 3), (4, 0), (4, 0)]);
    let hit = strike(
        &attacker(20, 135, unarmed()),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(2));
}

#[test]
fn a_critical_hit_uses_the_top_of_the_range() {
    let damage = PhysicalDamage {
        critical_rate: 4,
        ..kris()
    };
    let mut dice = Scripted::new([(42, 3), (100, 3), (12, 0), (4, 0), (26, 1)]);
    let hit = strike(
        &attacker(1, 42, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    let expected = Hit::Damaged {
        amount: 49,
        critical: true,
        excellent: false,
        ignored_defense: false,
    };
    assert_eq!(hit, expected);
    dice.spent();
}

#[test]
fn an_excellent_hit_adds_a_fifth_and_replaces_the_critical_one() {
    let damage = PhysicalDamage {
        critical_rate: 4,
        excellent_rate: 10,
        ..kris()
    };
    let mut dice = Scripted::new([(42, 3), (100, 0), (100, 9), (12, 0), (4, 0), (26, 1)]);
    let hit = strike(
        &attacker(1, 42, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    let expected = Hit::Damaged {
        amount: 60,
        critical: false,
        excellent: true,
        ignored_defense: false,
    };
    assert_eq!(hit, expected);
    dice.spent();
}

#[test]
fn a_roll_equal_to_the_rate_is_an_ordinary_hit() {
    let damage = PhysicalDamage {
        critical_rate: 4,
        excellent_rate: 10,
        ..kris()
    };
    let mut dice = Scripted::new([(42, 3), (100, 4), (100, 10), (12, 0), (4, 0), (26, 1)]);
    let hit = strike(
        &attacker(1, 42, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(38));
}

#[test]
fn two_weapons_add_up_and_pay_defense_once() {
    let damage = PhysicalDamage {
        right: range(10, 18),
        left: range(5, 13),
        counted: CountedHands::Both,
        ..unarmed()
    };
    let mut dice = Scripted::new([(42, 3), (9, 8), (9, 8), (26, 1)]);
    let hit = strike(
        &attacker(1, 42, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(25));
}

#[test]
fn wings_ignore_defense_up_to_their_rate_inclusive() {
    for (roll, amount, ignored_defense) in [(3, 44, true), (4, 38, false)] {
        let damage = PhysicalDamage {
            ignore_defense_rate: 3,
            ..kris()
        };
        let mut dice = Scripted::new([(42, 3), (100, roll), (12, 0), (4, 0), (26, 1)]);
        let hit = strike(
            &attacker(1, 42, damage),
            BULL_FIGHTER_EVASION,
            BULL_FIGHTER_DEFENSE,
            &mut dice,
        );
        let expected = Hit::Damaged {
            amount,
            critical: false,
            excellent: false,
            ignored_defense,
        };
        assert_eq!(hit, expected, "roll {roll}");
    }
}

#[test]
fn pets_and_wings_scale_the_damage_after_the_floor() {
    let damage = PhysicalDamage {
        boosts: vec![boost(130, 0), boost(115, 0)],
        ..unarmed()
    };
    let mut dice = Scripted::new([(135, 3), (4, 0), (4, 0), (26, 1)]);
    let hit = strike(
        &attacker(100, 135, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(14));
}

#[test]
fn a_flat_bonus_is_added_after_defense() {
    let damage = PhysicalDamage { bonus: 15, ..unarmed() };
    let mut dice = Scripted::new([(42, 3), (4, 0), (4, 0), (26, 1)]);
    let hit = strike(
        &attacker(1, 42, damage),
        BULL_FIGHTER_EVASION,
        BULL_FIGHTER_DEFENSE,
        &mut dice,
    );
    assert_eq!(hit, damaged(13));
}

fn boost(percent: u32, life_cost: u8) -> Boost {
    Boost {
        percent,
        life_cost,
        plain_swing_only: false,
    }
}

/// A hit of one hundred damage against no defense.
fn hundred() -> PhysicalDamage {
    PhysicalDamage {
        right: range(100, 100),
        counted: CountedHands::Right,
        ..unarmed()
    }
}

#[test]
fn pet_and_wing_costs_are_paid_one_after_the_other_from_current_life() {
    for (life, amount, life_left) in [(2.0, 100, 0.0), (4.0, 130, 0.0), (6.0, 171, 0.0), (10.0, 171, 4.0)] {
        let damage = PhysicalDamage {
            boosts: vec![boost(130, 3), boost(132, 3)],
            ..hundred()
        };
        let wearer = Attacker {
            life,
            ..attacker(1, 42, damage)
        };
        let mut dice = Scripted::new([(42, 3), (1, 0), (4, 0), (26, 1)]);
        let outcome = swing(&wearer, defender(6, 0), &mut dice);
        assert_eq!(outcome.hit, damaged(amount), "life {life}");
        assert_eq!(outcome.life_left, life_left, "life {life}");
    }
}

#[test]
fn a_miss_costs_no_life() {
    let damage = PhysicalDamage {
        boosts: vec![boost(130, 3)],
        ..unarmed()
    };
    let outcome = swing(&attacker(1, 42, damage), defender(6, 0), &mut Scripted::new([(42, 2)]));
    assert_eq!(outcome.life_left, 100.0);
}

#[test]
fn a_dinorant_adds_its_second_share_only_to_a_plain_swing() {
    let second = Boost {
        percent: 130,
        life_cost: 0,
        plain_swing_only: true,
    };
    let damage = PhysicalDamage {
        boosts: vec![boost(115, 1), second],
        ..hundred()
    };
    let plain = attacker(1, 42, damage);
    let mut dice = Scripted::new([(42, 3), (1, 0), (4, 0), (26, 1)]);
    assert_eq!(swing(&plain, defender(6, 0), &mut dice).hit, damaged(149));

    let ringed = Attacker {
        substitutions: transformed(false),
        ..plain
    };
    let mut dice = Scripted::new([(42, 3), (1, 0), (4, 0), (26, 1)]);
    assert_eq!(swing(&ringed, defender(6, 0), &mut dice).hit, damaged(115));
}

#[test]
fn damage_of_five_or_more_rolls_once_for_the_monsters_reaction() {
    let axe = PhysicalDamage {
        right: range(5, 13),
        counted: CountedHands::Right,
        ..unarmed()
    };
    let wielder = attacker(1, 42, axe);

    let mut dice = Scripted::new([(42, 3), (9, 5), (4, 0)]);
    let four = swing(&wielder, defender(6, 6), &mut dice);
    assert_eq!((four.hit, four.provokes), (damaged(4), false));
    dice.spent();

    for (roll, provokes) in [(0, true), (1, false)] {
        let mut dice = Scripted::new([(42, 3), (9, 6), (4, 0), (26, roll)]);
        let five = swing(&wielder, defender(6, 6), &mut dice);
        assert_eq!((five.hit, five.provokes), (damaged(5), provokes));
        dice.spent();
    }
}

fn transformed(crystal_sword: bool) -> Substitutions {
    Substitutions {
        transformation_eight: true,
        crystal_sword,
    }
}

fn substituted(substitutions: Substitutions) -> Attacker {
    Attacker {
        substitutions,
        ..attacker(1, 42, unarmed())
    }
}

#[test]
fn the_substitutions_are_rolled_before_accuracy_and_outlive_a_miss() {
    for (roll, spell, ailment) in [(0, Spell::Ice, Ailment::Ice), (1, Spell::Poison, Ailment::Poison)] {
        let mut dice = Scripted::new([(20, roll), (42, 2)]);
        let outcome = swing(&substituted(transformed(true)), defender(6, 0), &mut dice);
        assert_eq!(outcome.hit, Hit::Missed);
        assert_eq!(
            (outcome.spell, outcome.ailment),
            (Some(spell), Some(ailment)),
            "roll {roll}"
        );
        dice.spent();
    }
}

#[test]
fn a_resisted_ice_keeps_the_ice_skill_and_never_falls_back_to_poison() {
    let frosty = Defender {
        resistances: Resistances { ice: 3, poison: 0 },
        ..defender(6, 0)
    };
    for (roll, ailment) in [(0, Some(Ailment::Ice)), (1, None)] {
        let mut dice = Scripted::new([(20, 0), (4, roll), (42, 2)]);
        let outcome = swing(&substituted(transformed(true)), frosty, &mut dice);
        assert_eq!((outcome.spell, outcome.ailment), (Some(Spell::Ice), ailment));
        dice.spent();
    }
}

#[test]
fn a_crystal_sword_alone_leaves_the_swing_plain_unless_it_rolls_zero() {
    let sword = Substitutions {
        transformation_eight: false,
        crystal_sword: true,
    };
    let mut dice = Scripted::new([(20, 1), (42, 2)]);
    let outcome = swing(&substituted(sword), defender(6, 0), &mut dice);
    assert_eq!((outcome.spell, outcome.ailment), (None, None));
    dice.spent();
}

#[test]
fn a_running_ailment_is_not_applied_or_resisted_again() {
    let poisoned = Defender {
        resistances: Resistances { ice: 0, poison: 3 },
        running: Ailments {
            poison: true,
            ice: false,
        },
        ..defender(6, 0)
    };
    let mut dice = Scripted::new([(42, 2)]);
    let outcome = swing(&substituted(transformed(false)), poisoned, &mut dice);
    assert_eq!((outcome.spell, outcome.ailment), (Some(Spell::Poison), None));
}

#[test]
fn a_spellcaster_deals_magic_damage_with_a_substituted_skill() {
    let wizard = Attacker {
        spellcasting: Some(Spellcasting {
            poison: range(20, 30),
            ice: range(40, 60),
            bonus: 10,
        }),
        ..substituted(transformed(false))
    };
    // The spell takes a one sided die and then its range.
    let mut dice = Scripted::new([(42, 3), (1, 0), (11, 4), (26, 1)]);
    assert_eq!(swing(&wizard, defender(6, 6), &mut dice).hit, damaged(28));
    dice.spent();

    let excellent = Attacker {
        damage: PhysicalDamage {
            excellent_rate: 10,
            ..unarmed()
        },
        ..wizard
    };
    let mut dice = Scripted::new([(42, 3), (1, 0), (11, 4), (100, 0), (26, 1)]);
    let expected = Hit::Damaged {
        amount: 40,
        critical: false,
        excellent: true,
        ignored_defense: false,
    };
    assert_eq!(swing(&excellent, defender(6, 6), &mut dice).hit, expected);
    dice.spent();
}

fn refused_without_rolling(attacker: &Attacker) -> DamageError {
    resolve_hit(
        attacker,
        defender(6, 0),
        (REPACK, engagement_rules()),
        &mut Scripted::new([]),
    )
    .expect_err("the damage is invalid")
}

#[test]
fn damage_that_could_overflow_is_refused_before_any_roll() {
    let damage = PhysicalDamage {
        bonus: u32::MAX,
        ..unarmed()
    };
    assert_eq!(refused_without_rolling(&attacker(1, 42, damage)), DamageError::Overflow);
}

#[test]
fn an_inverted_range_names_its_hand() {
    let damage = PhysicalDamage {
        left: range(7, 4),
        ..unarmed()
    };
    let expected = DamageError::InvertedRange {
        hand: DamageSource::LeftHand,
        min: 7,
        max: 4,
    };
    assert_eq!(refused_without_rolling(&attacker(1, 42, damage)), expected);
}

#[test]
fn a_range_wider_than_the_dice_names_its_hand() {
    let damage = PhysicalDamage {
        right: range(0, u32::MAX),
        ..unarmed()
    };
    let expected = DamageError::RangeTooWide {
        hand: DamageSource::RightHand,
        min: 0,
        max: u32::MAX,
    };
    assert_eq!(refused_without_rolling(&attacker(1, 42, damage)), expected);
}

#[test]
fn a_blow_only_the_floor_saves_has_no_base_damage() {
    let mut dice = Scripted::new([(42, 3), (4, 0), (4, 0)]);
    let outcome = swing(
        &attacker(1, 42, unarmed()),
        defender(BULL_FIGHTER_EVASION, BULL_FIGHTER_DEFENSE),
        &mut dice,
    );
    assert_eq!((outcome.hit, outcome.base_damaged), (damaged(1), false));
}

#[test]
fn a_blow_reduced_to_nothing_keeps_its_base_damage() {
    // A lucky hit with one point over the defense, of which a fifth is nothing.
    let mut dice = Scripted::new([(100, 2), (4, 0), (4, 3)]);
    let outcome = swing(
        &attacker(1, 5, unarmed()),
        defender(BULL_FIGHTER_EVASION, BULL_FIGHTER_DEFENSE),
        &mut dice,
    );
    assert_eq!((outcome.hit, outcome.base_damaged), (damaged(0), true));
}

#[test]
fn an_excellent_bonus_can_put_a_valid_hand_over_the_damage_limit() {
    let damage = PhysicalDamage {
        right: range(3_000_000_000, 3_000_000_000),
        excellent_rate: 1,
        ..kris()
    };
    let attacker = attacker(1, 42, damage);
    let higher = HitRules {
        excellent_extra_percent: 50,
        ..REPACK
    };
    let magic = range(3_000_000_000, 3_000_000_000);
    assert_eq!(attacker.check_damage(higher), Err(DamageError::Overflow));
    assert_eq!(attacker.check_damage(REPACK), Ok(()));
    assert_eq!(attacker.check_magic(magic, 0, higher), Err(DamageError::Overflow));
    assert_eq!(attacker.check_magic(magic, 0, REPACK), Ok(()));
}

fn dual_wielding_excellent_weapons() -> Attacker {
    let hand = range(1_600_000_000, 1_600_000_000);
    attacker(
        1,
        42,
        PhysicalDamage {
            right: hand,
            left: hand,
            counted: CountedHands::Both,
            excellent_rate: 1,
            ..unarmed()
        },
    )
}

#[test]
fn an_excellent_bonus_can_put_two_valid_hands_over_the_damage_limit() {
    let attacker = dual_wielding_excellent_weapons();
    let higher = HitRules {
        excellent_extra_percent: 50,
        ..REPACK
    };
    assert_eq!(attacker.check_damage(higher), Err(DamageError::Overflow));
    assert_eq!(attacker.check_damage(REPACK), Ok(()));
}

#[test]
fn a_weapon_skill_checks_the_excellent_damage_of_both_hands() {
    let attacker = dual_wielding_excellent_weapons();
    let hands = SkillForce::Hands { percent: 100 };
    let higher = HitRules {
        excellent_extra_percent: 50,
        ..REPACK
    };
    assert_eq!(attacker.check_skill(hands, higher), Err(DamageError::Overflow));
    assert_eq!(attacker.check_skill(hands, REPACK), Ok(()));
}

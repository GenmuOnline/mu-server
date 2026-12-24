#![allow(clippy::expect_used, reason = "fixture helpers of a test crate")]
//! What a player notices when spending a free point on an attribute.

// The support builds monster deaths too, which spending points does not need.
#[allow(dead_code, reason = "shared fixtures")]
mod experience_support;

use std::num::NonZeroU16;

use experience_support::arena;
use game::experience::Progress;
use game::items::{DurabilityRules, Requirements};
use game::{ClassCombat, CombatAttributes, CombatRules, PlayerId, Stat, StatRefusal, Stats, World};

const CAP: u16 = 64_000;

fn divisor(value: u16) -> NonZeroU16 {
    NonZeroU16::new(value).expect("divisors are not zero")
}

// Dark Knight coefficients of F14.
fn knight() -> ClassCombat {
    ClassCombat {
        rules: CombatRules {
            damage_uses_agility: false,
            damage_divisors: [divisor(7), divisor(4)],
            defense_agility_divisor: divisor(3),
            dodge_agility_divisor: divisor(3),
            attack_speed_agility_divisor: divisor(15),
            magic_speed_agility_divisor: divisor(20),
            interval_uses_magic_speed: false,
            dual_wield_percent: Some(55),
            set_first_slot: 2,
            set_numbers: Vec::new(),
        },
        initial_vitality: 25,
        initial_energy: 10,
        health: 110.0,
        mana: 20.0,
        health_per_level: 2.0,
        mana_per_level: 0.5,
        health_per_vitality: 3.0,
        mana_per_energy: 1.0,
        bp_weights: [15, 20, 30, 100, 0],
    }
}

fn attributes(stats: Stats) -> CombatAttributes {
    let stats = Requirements {
        level: 1,
        strength: stats.strength,
        agility: stats.agility,
        vitality: stats.vitality,
        energy: stats.energy,
        command: stats.command.unwrap_or(0),
    };
    let durability = DurabilityRules {
        normal_bonus: [0; 16],
        excellent_bonus: 0,
    };
    CombatAttributes::of(&knight(), stats, &[None; 12], &durability).expect("a bare character")
}

const NEWBORN: Stats = Stats {
    strength: 28,
    agility: 20,
    vitality: 25,
    energy: 10,
    command: None,
};

fn character(stats: Stats, unspent_stat_points: u16) -> (World, PlayerId) {
    let (mut world, players) = arena(10, &["dark_knight"]);
    world.set_maximum_stat_value(CAP);
    let progress = Progress {
        level: 1,
        experience: 0,
        unspent_stat_points,
    };
    assert!(world.set_progress(players[0], progress));
    assert!(world.set_stats(players[0], stats));
    (world, players[0])
}

fn free_points(world: &World, player: PlayerId) -> u16 {
    world.progress(player).expect("tracked").unspent_stat_points
}

#[test]
fn a_point_in_strength_leaves_four_and_raises_the_damage() {
    let stats = Stats {
        strength: 31,
        ..NEWBORN
    };
    let (mut world, player) = character(stats, 5);

    let added = world.add_stat_point(player, Stat::Strength).expect("a free point");

    assert_eq!(added.unspent_stat_points, 4);
    assert_eq!(free_points(&world, player), 4);
    assert_eq!(added.stats, Stats { strength: 32, ..stats });
    // F22 divides a Knight's strength by 7 and by 4.
    assert_eq!(attributes(stats).left_hand, [4, 7]);
    assert_eq!(attributes(added.stats).left_hand, [4, 8]);
}

#[test]
fn a_point_in_vitality_or_energy_raises_the_maximum_by_the_class_coefficient() {
    let (mut world, player) = character(NEWBORN, 5);

    let vitality = world.add_stat_point(player, Stat::Vitality).expect("a free point");
    let energy = world.add_stat_point(player, Stat::Energy).expect("a free point");

    assert_eq!(attributes(NEWBORN).max_health, 110.0);
    assert_eq!(attributes(vitality.stats).max_health, 113.0);
    assert_eq!(attributes(NEWBORN).max_mana, 20.0);
    assert_eq!(attributes(energy.stats).max_mana, 21.0);
}

#[test]
fn spent_points_add_up_on_their_own_attribute() {
    let (mut world, player) = character(NEWBORN, 2);

    world.add_stat_point(player, Stat::Agility).expect("a free point");
    let added = world.add_stat_point(player, Stat::Agility).expect("a free point");

    assert_eq!(added.stats, Stats { agility: 22, ..NEWBORN });
}

#[test]
fn without_free_points_nothing_changes() {
    let (mut world, player) = character(NEWBORN, 0);

    let refused = world.add_stat_point(player, Stat::Strength);

    assert_eq!(refused, Err(StatRefusal::NoPoints));
    assert_eq!(world.stats(player), Some(NEWBORN));
}

#[test]
fn the_last_point_reaches_the_maximum_of_the_generation_and_the_next_is_refused() {
    let stats = Stats {
        energy: CAP - 1,
        ..NEWBORN
    };
    let (mut world, player) = character(stats, 3);

    let reached = world.add_stat_point(player, Stat::Energy).expect("below the maximum");
    let refused = world.add_stat_point(player, Stat::Energy);

    assert_eq!(reached.stats.energy, CAP);
    assert_eq!(refused, Err(StatRefusal::Maximum));
    assert_eq!(free_points(&world, player), 2);
}

#[test]
fn a_stored_value_above_the_maximum_is_kept_and_never_raised() {
    let stats = Stats {
        strength: CAP + 1_000,
        ..NEWBORN
    };
    let (mut world, player) = character(stats, 1);

    let refused = world.add_stat_point(player, Stat::Strength);

    assert_eq!(refused, Err(StatRefusal::Maximum));
    assert_eq!(world.stats(player), Some(stats));
    assert_eq!(free_points(&world, player), 1);
}

#[test]
fn codes_past_command_name_no_attribute() {
    let named: Vec<_> = (0..=u8::MAX).filter_map(Stat::from_code).collect();

    let attributes = [
        Stat::Strength,
        Stat::Agility,
        Stat::Vitality,
        Stat::Energy,
        Stat::Command,
    ];
    assert_eq!(named, attributes);
    assert_eq!(
        named.iter().map(|stat| stat.code()).collect::<Vec<_>>(),
        [0, 1, 2, 3, 4]
    );
}

#[test]
fn a_class_with_command_spends_a_point_on_it_up_to_the_maximum() {
    let stats = Stats {
        command: Some(CAP - 1),
        ..NEWBORN
    };
    let (mut world, player) = character(stats, 3);

    let added = world.add_stat_point(player, Stat::Command).expect("a free point");
    let refused = world.add_stat_point(player, Stat::Command);

    assert_eq!(added.stats.command, Some(CAP));
    assert_eq!(refused, Err(StatRefusal::Maximum));
    assert_eq!(free_points(&world, player), 2);
}

#[test]
fn a_class_without_command_spends_nothing_on_it() {
    let (mut world, player) = character(NEWBORN, 1);

    let refused = world.add_stat_point(player, Stat::Command);

    assert_eq!(refused, Err(StatRefusal::NoCommand));
    assert_eq!(world.stats(player), Some(NEWBORN));
    assert_eq!(free_points(&world, player), 1);
}

#[test]
fn a_character_the_host_never_described_spends_nothing() {
    let (mut world, players) = arena(10, &["dark_knight"]);
    world.set_maximum_stat_value(CAP);

    let refused = world.add_stat_point(players[0], Stat::Strength);

    assert_eq!(refused, Err(StatRefusal::Unrecorded));
}

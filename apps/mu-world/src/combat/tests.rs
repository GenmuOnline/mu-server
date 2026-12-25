use std::num::NonZeroU16;

use game::items::{DurabilityRules, Requirements};
use game::{ClassCombat, CombatAttributes, CombatRules};
use protocol::Packet;

use super::PlayerCombat;

/// A level 1 Dark Knight without equipment (evidence F14 and F22): 110 life, 20 mana, 25 AG.
pub(super) fn knight() -> CombatAttributes {
    knight_with([15, 20, 30, 100, 0])
}

fn knight_with(bp_weights: [u32; 5]) -> CombatAttributes {
    let divisor = |value| NonZeroU16::new(value).expect("divisor");
    let class = ClassCombat {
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
        bp_weights,
    };
    let stats = Requirements {
        level: 1,
        strength: 28,
        agility: 20,
        vitality: 25,
        energy: 10,
        command: 0,
    };
    let durability = DurabilityRules {
        normal_bonus: [0; 16],
        excellent_bonus: 0,
    };
    CombatAttributes::of(&class, stats, &[None; 12], &durability).expect("no items")
}

pub(super) fn with_maxima(life: f32, mana: f32, ag: u32) -> CombatAttributes {
    CombatAttributes {
        level: 1,
        max_health: life,
        max_mana: mana,
        max_ag: ag,
        ..knight()
    }
}

#[test]
fn only_wizards_and_gladiators_have_a_magic_count() {
    let casts = |class: &str| {
        let combat = PlayerCombat::entering(knight(), 60.0, 7.0).of_class(class);
        combat.wizardry().is_some()
    };

    assert!(casts("dark_wizard"));
    assert!(casts("magic_gladiator"));
    for class in ["dark_knight", "fairy_elf", "dark_lord"] {
        assert!(!casts(class), "{class}");
    }
}

fn bytes(packets: &[Packet]) -> Vec<&[u8]> {
    packets.iter().map(Packet::as_bytes).collect()
}

#[test]
fn entering_keeps_saved_values_below_the_maximum_and_starts_with_half_the_ag() {
    let combat = PlayerCombat::entering(knight(), 60.5, 7.0);
    assert_eq!((combat.life(), combat.mana(), combat.ag()), (60.5, 7.0, 12));
}

#[test]
fn entering_trims_saved_values_to_what_the_equipment_allows() {
    let combat = PlayerCombat::entering(knight(), 500.0, 90.0);
    assert_eq!((combat.life(), combat.mana()), (110.0, 20.0));
}

#[test]
fn entering_raises_empty_life_and_mana_to_one_point() {
    let combat = PlayerCombat::entering(knight(), 0.0, 0.0);
    assert_eq!((combat.life(), combat.mana()), (1.0, 1.0));
}

#[test]
fn a_change_that_leaves_the_resources_alone_sends_nothing() {
    let mut combat = PlayerCombat::entering(knight(), 110.0, 20.0);
    let stronger = CombatAttributes {
        right_hand: [10, 18],
        ..knight()
    };
    let packets = combat.refit(stronger).expect("packets");
    assert!(packets.is_empty(), "{:?}", bytes(&packets));
    assert_eq!(combat.attributes().right_hand, [10, 18]);
}

#[test]
fn a_higher_life_maximum_is_announced_without_healing() {
    let mut combat = PlayerCombat::entering(knight(), 110.0, 20.0);
    let packets = combat.refit(with_maxima(140.0, 20.0, 25)).expect("packets");
    assert_eq!(bytes(&packets), [[0xc1, 7, 0x26, 0xfe, 0, 140, 0]]);
    assert_eq!(combat.life(), 110.0);
}

#[test]
fn a_lower_maximum_is_announced_and_trims_life_and_mana() {
    let mut combat = PlayerCombat::entering(with_maxima(140.0, 50.0, 25), 140.0, 50.0);
    let packets = combat.refit(knight()).expect("packets");
    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xff, 0, 110, 0][..],
            &[0xc1, 7, 0x26, 0xfe, 0, 110, 0][..],
            &[0xc1, 8, 0x27, 0xfe, 0, 20, 0, 25][..],
            &[0xc1, 8, 0x27, 0xff, 0, 20, 0, 12][..],
        ]
    );
    assert_eq!((combat.life(), combat.mana()), (110.0, 20.0));
}

#[test]
fn a_trimmed_value_does_not_come_back_when_the_maximum_returns() {
    let mut combat = PlayerCombat::entering(with_maxima(140.0, 20.0, 25), 140.0, 20.0);
    combat.refit(knight()).expect("packets");
    let packets = combat.refit(with_maxima(140.0, 20.0, 25)).expect("packets");
    assert_eq!(bytes(&packets), [[0xc1, 7, 0x26, 0xfe, 0, 140, 0]]);
    assert_eq!(combat.life(), 110.0);
}

#[test]
fn a_lower_ag_maximum_trims_the_gauge() {
    let mut combat = PlayerCombat::entering(with_maxima(110.0, 20.0, 40), 110.0, 20.0);
    let packets = combat.refit(with_maxima(110.0, 20.0, 15)).expect("packets");
    assert_eq!(
        bytes(&packets),
        [[0xc1, 8, 0x27, 0xfe, 0, 20, 0, 15], [0xc1, 8, 0x27, 0xff, 0, 20, 0, 15]]
    );
    assert_eq!(combat.ag(), 15);
}

/// Strength 28 alone gives 280,000 AG, far beyond the packet word.
const HEAVY_AG: [u32; 5] = [1_000_000, 0, 0, 0, 0];

#[test]
fn an_oversized_ag_maximum_enters_with_half_of_what_the_packet_shows() {
    let combat = PlayerCombat::entering(knight_with(HEAVY_AG), 110.0, 20.0);
    assert_eq!((combat.attributes().max_ag, combat.ag()), (65_535, 32_767));
}

#[test]
fn recalculating_an_oversized_ag_maximum_announces_the_packet_limit() {
    let mut combat = PlayerCombat::entering(knight(), 110.0, 20.0);
    let packets = combat.refit(knight_with(HEAVY_AG)).expect("packets");
    assert_eq!(bytes(&packets), [[0xc1, 8, 0x27, 0xfe, 0, 20, 0xff, 0xff]]);
    assert_eq!(combat.ag(), 12);
}

#[test]
fn a_change_of_equipment_after_a_lethal_hit_keeps_the_character_fallen() {
    let mut combat = PlayerCombat::entering(with_maxima(110.0, 20.0, 25), 110.0, 20.0);
    assert!(combat.damage(500));

    combat.refit(with_maxima(90.0, 20.0, 25)).unwrap();

    assert_eq!(combat.life(), 0.0);
    combat.revive();
    assert_eq!(combat.life(), 90.0);
}

#[test]
fn a_level_refills_life_and_mana_to_the_new_base_but_never_revives() {
    let grown = with_maxima(120.0, 25.0, 25);
    let mut hurt = PlayerCombat::entering(with_maxima(110.0, 20.0, 25), 5.0, 1.0);
    let mut fallen = PlayerCombat::entering(with_maxima(110.0, 20.0, 25), 5.0, 1.0);
    fallen.damage(5);

    for combat in [&mut hurt, &mut fallen] {
        combat.refit(grown).expect("packets");
        combat.refill_for_level(&grown);
    }

    assert_eq!((hurt.life(), hurt.mana()), (120.0, 25.0));
    assert_eq!((fallen.life(), fallen.mana()), (0.0, 1.0));
}

#[test]
fn a_save_carries_the_level_only_once_one_was_reached() {
    let mut combat = PlayerCombat::entering(knight(), 110.0, 20.0)
        .with_experience(40)
        .with_stat_points(3);
    assert_eq!(combat.condition().level_up, None);

    let mut progress = combat.progress().expect("loaded experience");
    (progress.level, progress.experience, progress.unspent_stat_points) = (2, 100, 8);
    combat.set_progress(progress);

    let reached = combat.condition().level_up.expect("a level to store");
    assert_eq!((reached.level, reached.unspent_stat_points), (2, 8));
    assert_eq!((combat.level(), combat.experience()), (2, Some(100)));
}

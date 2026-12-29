use std::collections::BTreeMap;
use std::time::Duration;

use game::items::ItemKey;
use game::recovery::{
    Amount, EquipmentRecovery, FullResources, Maxima, Pool, Posture, Potion, Recovery, RecoveryRules, ResourceRules,
    RestRules, Shortage, Stack, Surroundings, UseRefusal, UseState, Vitals, plan_use,
};

const SECOND: Duration = Duration::from_secs(1);

fn large_healing() -> Potion {
    Potion::Life {
        flat: 300,
        per_level: 2,
        percent: 40,
    }
}

fn large_mana() -> Potion {
    Potion::Mana {
        flat: 300,
        per_level: 1,
        percent: 40,
    }
}

fn rules() -> RecoveryRules {
    RecoveryRules {
        pulse: SECOND,
        resources: ResourceRules {
            every_pulses: 3,
            mana_per_mille: 37,
            ag_safe_base: 5,
            ag_open_base: 2,
            ag_knight_percent: 5,
            ag_other_percent: 3,
        },
        rest: RestRules {
            every_pulses: 5,
            percent: 3,
        },
        equipment_every_pulses: 7,
        kill_delay: Duration::from_secs(2),
        kill_bonus_divisor: std::num::NonZeroU32::MIN.saturating_add(7),
        kill_queue_capacity: std::num::NonZeroUsize::MIN.saturating_add(9),
        potion_pulse_percent: 30,
        refuse_full: false,
        potions: BTreeMap::from([(ItemKey("large_healing_potion".to_owned()), large_healing())]),
    }
}

fn maxima(life: u32, mana: u32, ag: u32) -> Maxima {
    let pool = |base| Pool::whole(base, 0);
    Maxima {
        life: pool(life),
        mana: pool(mana),
        ag: pool(ag),
    }
}

const OPEN_ELF: Surroundings = Surroundings {
    safe_zone: false,
    knight: false,
    posture: Posture::Standing { equipment_percent: 0 },
};

fn hurt(life: u32, mana: u32, ag: u32) -> Recovery {
    Recovery::new(Vitals::new(life, mana, ag), Duration::ZERO, &rules())
}

fn run(recovery: &mut Recovery, seconds: u64, maxima: Maxima, surroundings: Surroundings) {
    recovery.advance(
        SECOND * u32::try_from(seconds).unwrap_or_else(|_| panic!("invalid test duration {seconds}")),
        maxima,
        surroundings,
        &rules(),
    );
}

fn thousandths(value: u64) -> Amount {
    Amount::from_thousandths(value)
}

#[test]
fn mana_comes_back_on_the_third_second_and_not_before() {
    let mut elf = hurt(1, 0, 0);
    run(&mut elf, 2, maxima(100, 1000, 500), OPEN_ELF);
    assert_eq!(elf.vitals().mana, thousandths(0));
    run(&mut elf, 3, maxima(100, 1000, 500), OPEN_ELF);
    assert_eq!(elf.vitals().mana, thousandths(37_000));
}

#[test]
fn a_knight_in_the_open_recovers_more_ag_than_an_elf() {
    let knight = Surroundings {
        knight: true,
        ..OPEN_ELF
    };
    let mut first = hurt(1, 0, 0);
    let mut second = hurt(1, 0, 0);
    run(&mut first, 3, maxima(100, 100, 99), knight);
    run(&mut second, 3, maxima(100, 100, 99), OPEN_ELF);
    assert_eq!(first.vitals().ag.units(), 6);
    assert_eq!(second.vitals().ag.units(), 2);
}

#[test]
fn ag_comes_back_faster_in_a_safe_zone() {
    let safe = Surroundings {
        safe_zone: true,
        ..OPEN_ELF
    };
    let mut elf = hurt(1, 0, 0);
    run(&mut elf, 3, maxima(100, 100, 200), safe);
    assert_eq!(elf.vitals().ag.units(), 11);
}

#[test]
fn nothing_passes_the_maximum() {
    let mut elf = hurt(1, 99, 99);
    run(&mut elf, 30, maxima(100, 100, 100), OPEN_ELF);
    assert_eq!(elf.vitals().mana.units(), 100);
    assert_eq!(elf.vitals().ag.units(), 100);
}

#[test]
fn a_dead_character_recovers_nothing() {
    let mut elf = hurt(0, 0, 0);
    run(&mut elf, 30, maxima(100, 100, 100), OPEN_ELF);
    assert_eq!(elf.vitals(), Vitals::new(0, 0, 0));
}

#[test]
fn large_healing_potion_heals_in_the_captured_portions() {
    let mut player = hurt(100, 0, 0);
    let max = maxima(31_131, 100, 100);
    player.drink(large_healing(), 387, max);
    let mut life = Vec::new();
    for second in 1..=5 {
        run(&mut player, second, max, OPEN_ELF);
        life.push(player.vitals().life);
    }
    assert_eq!(
        life,
        [3_835_600, 7_571_200, 11_306_800, 12_552_000, 12_552_000].map(thousandths)
    );
}

#[test]
fn a_level_hundred_potion_delivers_ninety_ninety_ninety_thirty() {
    let mut player = hurt(10, 0, 0);
    let max = maxima(500, 100, 100);
    player.drink(large_healing(), 100, max);
    let mut life = Vec::new();
    for second in 1..=4 {
        run(&mut player, second, max, OPEN_ELF);
        life.push(player.vitals().life.units());
    }
    assert_eq!(life, [100, 190, 280, 310]);
}

#[test]
fn a_second_potion_replaces_the_pending_cure() {
    let mut player = hurt(10, 0, 0);
    let max = maxima(500, 100, 100);
    player.drink(large_healing(), 100, max);
    run(&mut player, 1, max, OPEN_ELF);
    player.drink(large_healing(), 100, max);
    run(&mut player, 10, max, OPEN_ELF);
    assert_eq!(player.vitals().life.units(), 100 + 300);
}

#[test]
fn life_stops_at_the_maximum_and_the_rest_of_the_cure_is_lost() {
    let mut player = hurt(450, 0, 0);
    let max = maxima(500, 100, 100);
    player.drink(large_healing(), 100, max);
    run(&mut player, 1, max, OPEN_ELF);
    assert_eq!(player.vitals().life.units(), 500);
    player.set_life(Amount::from_units(100));
    run(&mut player, 5, max, OPEN_ELF);
    assert_eq!(player.vitals().life.units(), 100);
}

#[test]
fn death_drops_the_pending_cure() {
    let mut player = hurt(10, 0, 0);
    let max = maxima(500, 100, 100);
    player.drink(large_healing(), 100, max);
    player.set_life(Amount::from_units(0));
    player.set_life(Amount::from_units(1));
    run(&mut player, 5, max, OPEN_ELF);
    assert_eq!(player.vitals().life.units(), 1);
}

#[test]
fn large_mana_potion_restores_at_once() {
    let mut player = hurt(1, 0, 0);
    player.drink(large_mana(), 100, maxima(1, 500, 1));
    assert_eq!(player.vitals().mana.units(), 400);
}

#[test]
fn mana_potion_within_one_point_of_the_maximum_fills_the_pool() {
    let mut player = hurt(1, 0, 0);
    player.set_mana(Amount::from_thousandths(99_500));
    player.drink(large_mana(), 100, maxima(1, 500, 1));
    assert_eq!(player.vitals().mana.units(), 500);
}

#[test]
fn resting_heals_every_fifth_second() {
    let resting = Surroundings {
        posture: Posture::Resting { option_percent: 0 },
        ..OPEN_ELF
    };
    let mut player = hurt(100, 0, 0);
    run(&mut player, 4, maxima(1000, 100, 100), resting);
    assert_eq!(player.vitals().life.units(), 100);
    run(&mut player, 5, maxima(1000, 100, 100), resting);
    assert_eq!(player.vitals().life.units(), 130);
}

#[test]
fn recovery_equipment_heals_every_seventh_second() {
    let equipped = Surroundings {
        posture: Posture::Standing { equipment_percent: 4 },
        ..OPEN_ELF
    };
    let mut player = hurt(100, 0, 0);
    run(&mut player, 6, maxima(1000, 100, 100), equipped);
    assert_eq!(player.vitals().life.units(), 100);
    run(&mut player, 7, maxima(1000, 100, 100), equipped);
    assert_eq!(player.vitals().life.units(), 140);
}

const READY: UseState = UseState {
    alive: true,
    locked: false,
    reserved: false,
    full: FullResources::Neither,
};

fn large_healing_key() -> ItemKey {
    ItemKey("large_healing_potion".to_owned())
}

fn stack(definition: &ItemKey, units: u8) -> Option<Stack<'_>> {
    Some(Stack { definition, units })
}

#[test]
fn using_a_stack_spends_one_unit() {
    let key = large_healing_key();
    let used = plan_use(stack(&key, 255), READY, &rules()).unwrap();
    assert_eq!((used.potion, used.remaining), (large_healing(), 254));
}

#[test]
fn two_uses_before_a_save_spend_two_units_and_a_third_is_refused() {
    let (key, rules) = (large_healing_key(), rules());
    let mut live = 2;
    for left in [1, 0] {
        live = plan_use(stack(&key, live), READY, &rules).unwrap().remaining;
        assert_eq!(live, left);
    }
    assert_eq!(plan_use(stack(&key, live), READY, &rules), Err(UseRefusal::EmptySlot));
}

#[test]
fn use_is_refused_without_a_usable_item_or_while_it_cannot_change() {
    let (key, sword) = (large_healing_key(), ItemKey("kris".to_owned()));
    let dead = UseState { alive: false, ..READY };
    let locked = UseState { locked: true, ..READY };
    let reserved = UseState {
        reserved: true,
        ..READY
    };
    let cases = [
        (None, READY, UseRefusal::EmptySlot),
        (stack(&sword, 20), READY, UseRefusal::NotUsable),
        (stack(&key, 3), dead, UseRefusal::Dead),
        (stack(&key, 3), locked, UseRefusal::Locked),
        (stack(&key, 3), reserved, UseRefusal::Reserved),
    ];
    for (item, state, refusal) in cases {
        assert_eq!(plan_use(item, state, &rules()), Err(refusal));
    }
}

#[test]
fn the_optional_rule_refuses_only_the_potion_whose_resource_is_full() {
    let life = large_healing_key();
    let mana = ItemKey("large_mana_potion".to_owned());
    let mut rules = RecoveryRules {
        refuse_full: true,
        ..rules()
    };
    rules.potions.insert(mana.clone(), large_mana());
    for (key, exact, other) in [
        (
            &life,
            UseState {
                full: FullResources::Life,
                ..READY
            },
            UseState {
                full: FullResources::Mana,
                ..READY
            },
        ),
        (
            &mana,
            UseState {
                full: FullResources::Mana,
                ..READY
            },
            UseState {
                full: FullResources::Life,
                ..READY
            },
        ),
    ] {
        assert_eq!(plan_use(stack(key, 3), exact, &rules), Err(UseRefusal::Full));
        assert_eq!(plan_use(stack(key, 3), other, &rules).unwrap().remaining, 2);
    }
}

#[test]
fn fullness_uses_total_resources_and_can_refuse_both_potion_kinds() {
    let life_max = Amount::from_units(135);
    let mana_max = Amount::from_units(26);
    assert_eq!(
        FullResources::from_vitals(Vitals::new(133, 26, 0), life_max, mana_max),
        FullResources::Mana
    );
    let full = FullResources::from_vitals(Vitals::new(135, 26, 0), life_max, mana_max);
    assert_eq!(full, FullResources::Both);

    let life = large_healing_key();
    let mana = ItemKey("large_mana_potion".to_owned());
    let mut rules = RecoveryRules {
        refuse_full: true,
        ..rules()
    };
    rules.potions.insert(mana.clone(), large_mana());
    for key in [&life, &mana] {
        assert_eq!(
            plan_use(stack(key, 1), UseState { full, ..READY }, &rules),
            Err(UseRefusal::Full)
        );
    }
}

const EQUIPPED_ELF: Surroundings = Surroundings {
    posture: Posture::Standing { equipment_percent: 4 },
    ..OPEN_ELF
};

#[test]
fn rest_and_equipment_advance_one_life_count() {
    let resting = Surroundings {
        posture: Posture::Resting { option_percent: 0 },
        ..OPEN_ELF
    };
    let mut player = hurt(100, 0, 0);
    run(&mut player, 4, maxima(1000, 100, 100), EQUIPPED_ELF);
    run(&mut player, 5, maxima(1000, 100, 100), resting);
    assert_eq!(player.vitals().life.units(), 130);
    run(&mut player, 11, maxima(1000, 100, 100), EQUIPPED_ELF);
    assert_eq!(player.vitals().life.units(), 130);
    run(&mut player, 12, maxima(1000, 100, 100), EQUIPPED_ELF);
    assert_eq!(player.vitals().life.units(), 170);
}

#[test]
fn a_fractional_maximum_counts_its_fraction() {
    let max = Maxima {
        mana: Pool::from_total(20.5, 20.5),
        ..maxima(100, 0, 100)
    };
    let mut elf = hurt(1, 1, 0);
    run(&mut elf, 12, max, OPEN_ELF);
    assert_eq!(elf.vitals().mana, thousandths(4_032));
}

#[test]
fn a_maximum_split_from_a_total_keeps_equipment_out_of_the_life_potion() {
    let max = Maxima {
        life: Pool::from_total(500.0, 600.0),
        ..maxima(0, 100, 100)
    };
    let mut player = hurt(10, 0, 0);
    player.drink(large_healing(), 100, max);
    run(&mut player, 10, max, OPEN_ELF);
    assert_eq!(player.vitals().life.units(), 310);
}

#[test]
fn huge_configured_percentages_stop_at_the_maximum() {
    let mut rules = rules();
    rules.rest.percent = 4_000_000_000;
    rules.potion_pulse_percent = 4_000_000_000;
    rules.resources.mana_per_mille = 4_000_000_000;
    rules.resources.ag_knight_percent = 4_000_000_000;
    rules.resources.ag_other_percent = 4_000_000_000;
    let max = maxima(5_000_000, 5_000_000, 5_000_000);
    let resting = Surroundings {
        knight: true,
        posture: Posture::Resting {
            option_percent: u32::MAX,
        },
        ..OPEN_ELF
    };
    let mut player = Recovery::new(Vitals::new(1, 0, 0), Duration::ZERO, &rules);
    player.drink(
        Potion::Life {
            flat: u32::MAX,
            per_level: 0,
            percent: u32::MAX,
        },
        1,
        max,
    );
    player.advance(SECOND * 5, max, resting, &rules);
    assert_eq!(player.vitals(), Vitals::new(5_000_000, 5_000_000, 5_000_000));
}

#[test]
fn resources_above_the_maximum_are_left_alone() {
    let mut elf = hurt(1, 150, 150);
    run(&mut elf, 3, maxima(100, 100, 100), OPEN_ELF);
    assert_eq!((elf.vitals().mana.units(), elf.vitals().ag.units()), (150, 150));
}

#[test]
fn amounts_convert_to_and_from_the_single_precision_maxima() {
    let cases = [
        (20.5, 20_500),
        (0.0, 0),
        (-3.0, 0),
        (f32::NAN, 0),
        (31_131.25, 31_131_250),
        (1.0e-9, 0),
    ];
    for (single, expected) in cases {
        assert_eq!(Amount::from_single(single), thousandths(expected), "{single}");
    }
    assert_eq!(Amount::from_single(f32::INFINITY), thousandths(u64::MAX));
    assert_eq!(thousandths(20_500).to_single().to_bits(), 20.5_f32.to_bits());
    assert_eq!(thousandths(70_000_250).to_single().to_bits(), 70_000.25_f32.to_bits());
}

fn precise(mana_thousandths: u64, ag: u32) -> Vitals {
    Vitals {
        life: Amount::from_units(100),
        mana: Amount::from_thousandths(mana_thousandths),
        ag: Amount::from_units(ag),
    }
}

#[test]
fn a_skill_takes_its_mana_and_ag_and_cuts_the_mana_left_to_whole_points() {
    assert_eq!(precise(20_700, 30).pay(10, 12), Ok(precise(10_000, 18)));
}

#[test]
fn a_skill_can_take_exactly_what_is_left() {
    assert_eq!(precise(10_000, 12).pay(10, 12), Ok(precise(0, 0)));
}

#[test]
fn a_skill_without_enough_mana_takes_nothing() {
    assert_eq!(precise(9_999, 30).pay(10, 12), Err(Shortage::Mana));
}

#[test]
fn a_skill_without_enough_ag_takes_nothing() {
    assert_eq!(precise(20_000, 11).pay(10, 12), Err(Shortage::Ag));
}

#[test]
fn an_amount_above_its_maximum_is_still_ten_tenths() {
    assert_eq!(Amount::from_units(250).tenths_of(Amount::from_units(100)), 10);
}

#[test]
fn nothing_is_a_tenth_of_a_maximum_of_zero() {
    assert_eq!(Amount::from_units(100).tenths_of(Amount::default()), 0);
    assert_eq!(Amount::default().tenths_of(Amount::default()), 0);
}

#[test]
fn only_monster_levels_that_fit_in_a_byte_grant_kill_recovery() {
    let rules = rules();
    let gear = EquipmentRecovery {
        life_per_kill: 1,
        mana_per_kill: 1,
        ..EquipmentRecovery::default()
    };
    for (level, expected) in [(255, Vitals::new(420, 14, 10)), (256, Vitals::new(40, 4, 10))] {
        let mut recovery = hurt(40, 4, 10);
        recovery.queue_monster_kill(Duration::ZERO, level, &rules);
        recovery.recover_monster_kills(Duration::from_millis(2001), maxima(1000, 80, 20), gear, &rules);
        assert_eq!(recovery.vitals(), expected, "monster level {level}");
    }
}

#[test]
fn a_kill_recovery_is_capped_at_both_resource_maxima() {
    let mut recovery = hurt(95, 78, 10);
    let rules = rules();
    recovery.queue_monster_kill(Duration::ZERO, 6, &rules);
    let gear = EquipmentRecovery {
        life_per_kill: 1,
        mana_per_kill: 1,
        ..EquipmentRecovery::default()
    };
    recovery.recover_monster_kills(Duration::from_millis(2001), maxima(100, 80, 20), gear, &rules);
    assert_eq!(recovery.vitals(), Vitals::new(100, 80, 10));
}

#[test]
fn a_fall_cancels_a_kill_recovery_before_the_character_gets_back_up() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    recovery.queue_monster_kill(Duration::ZERO, 6, &rules);
    recovery.set_life(Amount::default());
    recovery.set_life(Amount::from_units(40));
    let gear = EquipmentRecovery {
        life_per_kill: 1,
        mana_per_kill: 1,
        ..EquipmentRecovery::default()
    };
    recovery.recover_monster_kills(Duration::from_millis(2001), maxima(110, 20, 25), gear, &rules);
    assert_eq!(recovery.vitals(), Vitals::new(40, 4, 10));
}

#[test]
fn only_ten_due_kill_recoveries_fit_in_the_repack_queue() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let maxima = maxima(1000, 80, 20);
    let gear = EquipmentRecovery::default();
    for _ in 0..11 {
        recovery.queue_monster_kill(Duration::ZERO, 6, &rules);
    }

    recovery.recover_monster_kills(Duration::from_secs(2), maxima, gear, &rules);
    assert_eq!(recovery.vitals().life.units(), 40);
    recovery.recover_monster_kills(Duration::from_millis(2001), maxima, gear, &rules);
    assert_eq!(recovery.vitals().life.units(), 100);
}

#[test]
fn a_full_kill_recovery_queue_keeps_what_was_already_waiting() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let maxima = maxima(1000, 80, 20);
    let gear = EquipmentRecovery::default();
    for _ in 0..10 {
        recovery.queue_monster_kill(Duration::ZERO, 6, &rules);
    }
    recovery.queue_monster_kill(Duration::from_millis(1000), 25, &rules);

    recovery.recover_monster_kills(Duration::from_millis(2001), maxima, gear, &rules);
    assert_eq!(recovery.vitals().life.units(), 100);
    recovery.queue_monster_kill(Duration::from_millis(2001), 7, &rules);
    recovery.recover_monster_kills(Duration::from_millis(4002), maxima, gear, &rules);
    assert_eq!(recovery.vitals().life.units(), 107);
}

#[test]
fn recovery_from_a_summon_reads_its_number_at_the_deadline() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let maxima = maxima(100, 80, 20);
    let gear = EquipmentRecovery::default();
    recovery.queue_summon_kill(Duration::ZERO, 37, &rules);

    let early = recovery.recover_kills(Duration::from_millis(2000), (maxima, gear), &rules, |_| {
        panic!("the number is not checked before the deadline")
    });
    assert!(early.is_empty());
    let applied = recovery.recover_kills(Duration::from_millis(2001), (maxima, gear), &rules, |index| {
        (index == 37).then_some(3)
    });
    assert_eq!(applied, [Vitals::new(43, 4, 10)]);
}

#[test]
fn a_missing_summon_number_recovers_nothing_even_with_excellent_gear() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let gear = EquipmentRecovery {
        life_per_kill: 1,
        mana_per_kill: 1,
        ..EquipmentRecovery::default()
    };
    recovery.queue_summon_kill(Duration::ZERO, 37, &rules);

    assert!(
        recovery
            .recover_kills(Duration::from_millis(2001), (maxima(100, 80, 20), gear), &rules, |_| {
                None
            })
            .is_empty()
    );
    assert_eq!(recovery.vitals(), Vitals::new(40, 4, 10));
}

#[test]
fn summon_and_monster_recovery_share_the_strict_deadline_and_queue_order() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let resources = (maxima(100, 80, 20), EquipmentRecovery::default());
    recovery.queue_monster_kill(Duration::ZERO, 6, &rules);
    recovery.queue_summon_kill(Duration::ZERO, 37, &rules);

    let at_deadline = recovery.recover_kills(Duration::from_secs(2), resources, &rules, |_| Some(3));
    assert!(at_deadline.is_empty());
    let after = recovery.recover_kills(Duration::from_millis(2001), resources, &rules, |_| Some(3));
    assert_eq!(after, [Vitals::new(46, 4, 10), Vitals::new(49, 4, 10)]);
}

#[test]
fn a_zero_level_summon_grants_excellent_recovery_but_a_level_above_255_does_not() {
    let mut recovery = hurt(40, 4, 10);
    let rules = rules();
    let gear = EquipmentRecovery {
        life_per_kill: 1,
        mana_per_kill: 1,
        ..EquipmentRecovery::default()
    };
    recovery.queue_summon_kill(Duration::ZERO, 37, &rules);
    recovery.queue_summon_kill(Duration::ZERO, 38, &rules);
    let recovered = recovery.recover_kills(
        Duration::from_millis(2001),
        (maxima(80, 80, 20), gear),
        &rules,
        |index| Some(if index == 37 { 0 } else { 256 }),
    );
    assert_eq!(recovered, [Vitals::new(50, 14, 10)]);
}

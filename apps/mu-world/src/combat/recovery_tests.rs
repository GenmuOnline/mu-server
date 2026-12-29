use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use game::recovery::{Amount, Potion, RecoveryRules, ResourceRules, RestRules, Vitals};
use game::skills::{SkillBook, SkillKey};
use protocol::Packet;

use super::PlayerCombat;
use super::tests::{knight, with_maxima};

/// Entry into a world that is already this old, so that no pulse from before it counts.
const ENTRY: Duration = Duration::from_secs(100);
const APPLE: Potion = Potion::Life {
    flat: 50,
    per_level: 2,
    percent: 10,
};
const SMALL_MANA: Potion = Potion::Mana {
    flat: 5,
    per_level: 1,
    percent: 20,
};

fn rules() -> Arc<RecoveryRules> {
    Arc::new(RecoveryRules {
        pulse: Duration::from_secs(1),
        resources: ResourceRules {
            every_pulses: 3,
            mana_per_mille: 100,
            ag_safe_base: 5,
            ag_open_base: 2,
            ag_knight_percent: 4,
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
        potions: BTreeMap::new(),
    })
}

fn after(seconds: u64) -> Duration {
    ENTRY + Duration::from_secs(seconds)
}

fn hurt(life: f32, mana: f32) -> PlayerCombat {
    let mut combat = PlayerCombat::entering(knight(), life, mana).recovering(rules(), &knight(), true);
    combat.start_clock(ENTRY);
    combat
}

fn bytes(packets: &[Packet]) -> Vec<&[u8]> {
    packets.iter().map(Packet::as_bytes).collect()
}

#[test]
fn a_life_potion_reaches_the_life_the_client_is_told_about_over_the_next_pulses() {
    let mut combat = hurt(40.0, 20.0);
    let drunk = combat.drink(APPLE, 1).expect("packets");
    assert!(drunk.is_empty(), "{:?}", bytes(&drunk));
    // 48 and a tenth of 110 are 59, delivered 17.7 at a time.
    let first = combat.advance(after(1), false).expect("packets");
    assert_eq!(bytes(&first), [[0xc1, 7, 0x26, 0xff, 0, 57, 0]]);
    combat.advance(after(10), false).expect("packets");
    assert!((combat.life() - 99.0).abs() < 0.01, "{}", combat.life());
}

#[test]
fn a_mana_potion_is_told_at_once_even_when_the_mana_is_full() {
    let mut combat = hurt(110.0, 1.0);
    let packets = combat.drink(SMALL_MANA, 1).expect("packets");
    // 4 and a fifth of 20 are 8.
    assert_eq!(bytes(&packets), [[0xc1, 8, 0x27, 0xff, 0, 9, 0, 12]]);
    combat.drink(SMALL_MANA, 1).expect("packets");
    combat.drink(SMALL_MANA, 1).expect("packets");
    let full = combat.drink(SMALL_MANA, 1).expect("packets");
    assert_eq!(bytes(&full), [[0xc1, 8, 0x27, 0xff, 0, 20, 0, 12]]);
}

#[test]
fn nothing_recovers_for_the_time_before_entering_the_world() {
    let mut combat = hurt(40.0, 1.0);
    let packets = combat
        .advance(ENTRY + Duration::from_millis(999), false)
        .expect("packets");
    assert!(packets.is_empty(), "{:?}", bytes(&packets));
    assert_eq!((combat.mana(), combat.ag()), (1.0, 12));
}

#[test]
fn mana_and_ag_come_back_on_their_own() {
    let mut combat = hurt(40.0, 1.0);
    let packets = combat.advance(after(3), true).expect("packets");
    // A tenth of 20 mana, and in a safe zone 5 AG and 4% of 25.
    assert_eq!(bytes(&packets), [[0xc1, 8, 0x27, 0xff, 0, 3, 0, 18]]);
}

#[test]
fn a_dead_character_gets_nothing_from_a_potion_or_from_time() {
    let mut combat = hurt(40.0, 1.0);
    combat.drink(APPLE, 1).expect("packets");
    let vitals = combat.vitals();
    combat.put(Vitals {
        life: Amount::default(),
        ..vitals
    });
    combat.drink(SMALL_MANA, 1).expect("packets");
    let packets = combat.advance(after(30), true).expect("packets");
    assert!(packets.is_empty(), "{:?}", bytes(&packets));
    assert_eq!((combat.life(), combat.mana()), (0.0, 1.0));
}

#[test]
fn equipment_that_lowers_the_maximum_trims_what_recovery_left() {
    let mut combat =
        PlayerCombat::entering(with_maxima(140.0, 20.0, 25), 100.0, 20.0).recovering(rules(), &knight(), true);
    combat.start_clock(ENTRY);
    combat.drink(APPLE, 1).expect("packets");
    combat.advance(after(10), false).expect("packets");
    assert!(combat.life() > 110.0);
    combat.refit(knight()).expect("packets");
    assert_eq!(combat.life(), 110.0);
    let later = combat.advance(after(20), false).expect("packets");
    assert!(later.iter().all(|packet| packet.code() != 0x26), "{:?}", bytes(&later));
}

#[test]
fn a_return_keeps_the_cure_that_was_still_pending() {
    let mut combat = hurt(40.0, 20.0);
    combat.drink(APPLE, 1).expect("packets");
    combat.advance(after(1), false).expect("packets");
    let mut returned = combat.clone();
    returned.advance(after(10), false).expect("packets");
    assert!((returned.life() - 99.0).abs() < 0.01, "{}", returned.life());
}

#[test]
fn a_world_without_recovery_rules_keeps_the_values_still() {
    let mut combat = PlayerCombat::entering(knight(), 40.0, 1.0);
    combat.start_clock(ENTRY);
    let packets = combat.advance(after(60), true).expect("packets");
    assert!(packets.is_empty(), "{:?}", bytes(&packets));
    assert_eq!((combat.life(), combat.mana()), (40.0, 1.0));
}

// 1.02i keeps the whole part of what a cast leaves (`user.cpp:11832-11847`).
#[test]
fn a_cast_drops_the_fraction_of_mana_so_that_it_cannot_be_repeated_early() {
    let maxima = with_maxima(110.0, 74.0, 25);
    let teleport = SkillKey("teleport".to_owned());
    let mut book = SkillBook::new(1, [teleport.clone()].into());
    book.learn(&teleport, 0);
    let mut combat = PlayerCombat::entering(maxima, 110.0, 52.75)
        .with_skills(book, Arc::default())
        .recovering(rules(), &maxima, false);
    combat.start_clock(ENTRY);

    let paid = combat.pay(30, 0).expect("packet");
    assert_eq!(paid.as_bytes(), [0xc1, 8, 0x27, 0xff, 0, 22, 0, 12]);
    assert_eq!(combat.mana(), 22.0);
    // A pulse of 7.4 leaves 29.4, short of the cost; with the fraction it would have reached 30.15.
    combat.advance(after(3), false).expect("packets");
    assert!(!combat.can_use(&teleport, 30, 0), "{}", combat.mana());
}

#[test]
fn a_cast_keeps_the_fraction_of_ag_that_it_does_not_spend() {
    let teleport = SkillKey("teleport".to_owned());
    let mut book = SkillBook::new(1, [teleport.clone()].into());
    book.learn(&teleport, 0);
    let mut combat = PlayerCombat::entering(knight(), 40.0, 20.0).with_skills(book, Arc::default());
    let vitals = combat.vitals();
    combat.put(Vitals {
        ag: Amount::from_thousandths(12_750),
        ..vitals
    });

    combat.pay(0, 10).expect("packet");

    assert_eq!(combat.vitals().ag, Amount::from_thousandths(2_750));
}

#[test]
fn kill_recovery_reports_life_and_equipped_mana_even_at_the_cap() {
    let mut attributes = knight();
    attributes.equipment_recovery.mana_per_kill = 1;
    let mut combat = PlayerCombat::entering(attributes, 110.0, 20.0).recovering(rules(), &attributes, true);
    combat.start_clock(ENTRY);
    combat.queue_kill_recovery(ENTRY, 6);

    let packets = combat
        .advance(ENTRY + Duration::from_millis(2001), false)
        .expect("packets");
    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xff, 0, 110, 0][..],
            &[0xc1, 8, 0x27, 0xff, 0, 20, 0, 12]
        ]
    );
}

#[test]
fn a_reused_summon_number_reports_life_before_mana_after_the_deadline() {
    let mut attributes = with_maxima(80.0, 80.0, 20);
    attributes.equipment_recovery.life_per_kill = 1;
    attributes.equipment_recovery.mana_per_kill = 1;
    let mut combat = PlayerCombat::entering(attributes, 40.0, 20.0).recovering(rules(), &attributes, true);
    combat.start_clock(ENTRY);
    combat.queue_summon_kill_recovery(ENTRY, 19);
    let summon_level = |number| (number == 19).then_some(3);

    assert!(
        combat
            .advance_with_summons(ENTRY + Duration::from_millis(1999), false, summon_level)
            .expect("early")
            .is_empty()
    );
    let packets = combat
        .advance_with_summons(ENTRY + Duration::from_millis(2001), false, summon_level)
        .expect("due recovery");

    assert_eq!(
        bytes(&packets),
        [
            &[0xc1, 7, 0x26, 0xff, 0, 53, 0][..],
            &[0xc1, 8, 0x27, 0xff, 0, 30, 0, 10],
        ]
    );
}

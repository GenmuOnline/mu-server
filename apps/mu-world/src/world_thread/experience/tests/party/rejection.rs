//! A proposal that misnames the party pays nobody and drops no Zen.

use super::*;

const UNMET: &str = "not the two near members";

/// The hero finishes from afar, so the rule has two eligible members and one contributor outside them.
fn assert_rejected(name: &str, proposal: &str) {
    let (warnings, _guard) = capture("mu_world::world_thread::experience");
    let body = format!(
        "assert(kill.mode == 'party' and #kill.party_members == 2, '{UNMET}')
         local first, second = kill.party_members[1], kill.party_members[2]
         local function part(member) return {{ recipient = member.recipient, base_experience = 14 }} end
         return {proposal}"
    );
    let rule = custom(name, &body, &budget(4)).expect("a valid rule");
    let mut band = Band::of(rule, &[KNIGHT, KNIGHT, KNIGHT]);
    band.place(0, MAP, 111, 100);
    band.confirm_blow_of(band.members[0], 10);

    band.answer(1_050);

    let told = warnings.lock().expect("warnings").join("\n");
    assert!(!told.contains(UNMET), "{told}");
    assert_eq!(band.arena.stats().without_experience, 1);
    assert_eq!(band.paid(), [0, 0, 0]);
    assert_eq!(piles(&band.arena), Vec::<u32>::new());
    assert_eq!(losses(&band.arena), (1, 0));
}

#[test]
fn a_repeated_recipient_voids_the_whole_proposal() {
    assert_rejected("twice", "{ shares = { part(first), part(first) }, party_total = 24 }");
}

#[test]
fn a_missing_total_voids_the_whole_proposal() {
    assert_rejected("totalless", "{ shares = { part(first), part(second) } }");
}

#[test]
fn a_missing_member_voids_the_whole_proposal() {
    assert_rejected("short", "{ shares = { part(first) }, party_total = 24 }");
}

#[test]
fn a_part_for_the_excluded_finisher_voids_the_whole_proposal() {
    assert_rejected(
        "excluded",
        "{ shares = { part(first), part(kill.contributions[1]) }, party_total = 24 }",
    );
}

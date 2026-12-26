//! A party death without a proposal it can trust pays nobody and drops no Zen.

use super::*;

/// The hero finishes from afar, so the rule has two eligible members and one contributor outside them.
fn assert_rejected(name: &str, proposal: &str, reason: &str) {
    let (warnings, _guard) = capture("mu_world::world_thread::experience");
    let body = format!(
        "assert(kill.mode == 'party' and #kill.party_members == 2, 'not the two near members')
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
    assert!(told.contains(reason), "{told}");
    assert_eq!(counts(&band.arena), (0, 1, 0));
    assert_eq!(band.paid(), [0, 0, 0]);
    assert_eq!(losses(&band.arena), (1, 0));

    band.wait_for_zen(1_000);
    assert_eq!(piles(&band.arena), Vec::<u32>::new());
}

#[test]
fn a_repeated_recipient_voids_the_whole_proposal() {
    assert_rejected(
        "twice",
        "{ shares = { part(first), part(first) }, party_total = 24 }",
        "duplicate share for recipient",
    );
}

#[test]
fn a_missing_total_voids_the_whole_proposal() {
    assert_rejected(
        "totalless",
        "{ shares = { part(first), part(second) } }",
        "party_total must be a whole number",
    );
}

#[test]
fn a_missing_member_voids_the_whole_proposal() {
    assert_rejected(
        "short",
        "{ shares = { part(first) }, party_total = 24 }",
        "missing share for recipient",
    );
}

#[test]
fn a_part_for_the_excluded_finisher_voids_the_whole_proposal() {
    assert_rejected(
        "excluded",
        "{ shares = { part(first), part(kill.contributions[1]) }, party_total = 24 }",
        "unknown recipient",
    );
}

#[test]
fn a_party_proposal_past_its_deadline_is_one_loss_however_often_it_arrives() {
    let (warnings, _guard) = capture("mu_world::world_thread::experience");
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    band.arena.kill(1, 1_000);
    let job = band.worker.jobs.try_recv().expect("a queued kill");

    band.worker.answer(job.evaluate(&mut Lowest));
    band.arena.turn(1_200);
    band.worker.answer(job.evaluate(&mut Lowest));
    band.arena.turn(1_250);

    let told = warnings.lock().expect("warnings").clone();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].contains("no proposal before the deadline"), "{told:?}");
    assert_eq!(counts(&band.arena), (0, 1, 1));
    assert_eq!(band.paid(), [0, 0]);
    assert_eq!(losses(&band.arena), (1, 0));

    band.wait_for_zen(1_000);
    assert_eq!(piles(&band.arena), Vec::<u32>::new());
}

//! Forming and leaving a party as its members would notice it.

use std::time::Duration;

use game::party::{Answer, Answered, Departure, Invitation, Parties, PartyRefusal, PartyRules, PartySlots, Reach};
use game::{Cell, PlayerId};
use slotmap::SlotMap;

const TIMEOUT: Duration = Duration::from_secs(5);
const NOW: Duration = Duration::from_secs(100);
const LIFE: Duration = Duration::from_secs(1);
const RANGE: u8 = 10;

fn players<const N: usize>() -> [PlayerId; N] {
    let mut ids = SlotMap::<PlayerId, ()>::with_key();
    std::array::from_fn(|_| ids.insert(()))
}

fn parties() -> Parties {
    match PartyRules::new(5, 130, TIMEOUT, LIFE, RANGE) {
        Ok(rules) => Parties::new(rules),
        Err(error) => panic!("the usual party rules must be valid: {error}"),
    }
}

fn same_level(_: PlayerId) -> u16 {
    10
}

fn between(inviter: PlayerId, invitee: PlayerId) -> Invitation {
    Invitation { inviter, invitee }
}

fn invite(parties: &mut Parties, inviter: PlayerId, invitee: PlayerId) -> Result<(), PartyRefusal> {
    parties.invite(between(inviter, invitee), Reach::Available, same_level, NOW)
}

fn accept(parties: &mut Parties, inviter: PlayerId, invitee: PlayerId) -> Result<Answered, PartyRefusal> {
    let answer = Answer::Accept(Reach::Available);
    parties.answer(between(inviter, invitee), answer, same_level, NOW)
}

fn join(parties: &mut Parties, leader: PlayerId, member: PlayerId) {
    let joined = invite(parties, leader, member).and_then(|()| accept(parties, leader, member));
    if let Err(refusal) = joined {
        panic!("{member:?} could not join {leader:?}: {refusal}");
    }
}

fn party_of<const N: usize>(members: [PlayerId; N]) -> Parties {
    let mut parties = parties();
    for &member in &members[1..] {
        join(&mut parties, members[0], member);
    }
    parties
}

fn slots<const N: usize>(members: [Option<PlayerId>; N]) -> PartySlots {
    std::array::from_fn(|slot| members.get(slot).copied().flatten())
}

#[test]
fn rules_keep_the_configured_limits() {
    let rules = PartyRules::new(5, 130, TIMEOUT, LIFE, RANGE).unwrap();

    assert_eq!(rules.max_members(), 5);
    assert_eq!(rules.max_level_difference(), 130);
    assert_eq!(rules.invitation_timeout(), TIMEOUT);
}

#[test]
fn rules_accept_the_smallest_party_of_equal_levels() {
    assert!(PartyRules::new(2, 0, TIMEOUT, LIFE, RANGE).is_ok());
}

#[test]
fn rules_reject_limits_no_party_can_use() {
    assert!(PartyRules::new(1, 130, TIMEOUT, LIFE, RANGE).is_err());
    assert!(PartyRules::new(6, 130, TIMEOUT, LIFE, RANGE).is_err());
    assert!(PartyRules::new(5, 130, Duration::ZERO, LIFE, RANGE).is_err());
}

#[test]
fn accepting_an_invitation_puts_the_inviter_first() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();
    let expected = slots([Some(leader), Some(friend)]);

    assert_eq!(accept(&mut parties, leader, friend), Ok(Answered::Joined(expected)));
    assert_eq!(parties.slots_of(leader), Some(expected));
    assert_eq!(parties.slots_of(friend), Some(expected));
}

#[test]
fn declining_forms_no_party() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();

    let declined = parties.answer(between(leader, friend), Answer::Decline, same_level, NOW);

    assert_eq!(declined, Ok(Answered::Declined));
    assert_eq!(parties.slots_of(leader), None);
    assert_eq!(accept(&mut parties, leader, friend), Err(PartyRefusal::NoInvitation));
}

#[test]
fn an_answer_from_someone_else_leaves_the_invitation_open() {
    let [leader, friend, stranger] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();

    assert_eq!(accept(&mut parties, leader, stranger), Err(PartyRefusal::NoInvitation));
    assert_eq!(accept(&mut parties, stranger, friend), Err(PartyRefusal::NoInvitation));
    assert!(accept(&mut parties, leader, friend).is_ok());
}

#[test]
fn nobody_can_invite_themselves() {
    let [player] = players();

    assert_eq!(invite(&mut parties(), player, player), Err(PartyRefusal::Unavailable));
}

#[test]
fn a_busy_or_unreachable_player_cannot_be_invited() {
    let [leader, friend] = players();
    let cases = [
        (Reach::Busy, PartyRefusal::Busy),
        (Reach::Unavailable, PartyRefusal::Unavailable),
    ];

    for (reach, refusal) in cases {
        let invited = parties().invite(between(leader, friend), reach, same_level, NOW);
        assert_eq!(invited, Err(refusal));
    }
}

#[test]
fn the_inviter_must_still_be_reachable_and_free_on_acceptance() {
    let [leader, friend] = players();
    let cases = [
        (Reach::Busy, PartyRefusal::Busy),
        (Reach::Unavailable, PartyRefusal::Unavailable),
    ];

    for (reach, refusal) in cases {
        let mut parties = parties();
        invite(&mut parties, leader, friend).unwrap();
        let answered = parties.answer(between(leader, friend), Answer::Accept(reach), same_level, NOW);
        assert_eq!(answered, Err(refusal));
        assert_eq!(parties.slots_of(friend), None);
    }
}

#[test]
fn a_pending_invitation_keeps_both_players_busy() {
    let [leader, friend, stranger] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();

    assert_eq!(invite(&mut parties, friend, leader), Err(PartyRefusal::Busy));
    assert_eq!(invite(&mut parties, stranger, leader), Err(PartyRefusal::Busy));
    assert_eq!(invite(&mut parties, stranger, friend), Err(PartyRefusal::Busy));
    assert_eq!(invite(&mut parties, leader, stranger), Err(PartyRefusal::Busy));
}

#[test]
fn an_invitation_can_be_accepted_just_before_its_deadline() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();
    let just_in_time = NOW + TIMEOUT - Duration::from_millis(1);
    let answer = Answer::Accept(Reach::Available);

    let answered = parties.answer(between(leader, friend), answer, same_level, just_in_time);

    assert!(matches!(answered, Ok(Answered::Joined(_))));
}

#[test]
fn an_invitation_expires_at_its_deadline() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();
    let answer = Answer::Accept(Reach::Available);

    let answered = parties.answer(between(leader, friend), answer, same_level, NOW + TIMEOUT);

    assert_eq!(answered, Err(PartyRefusal::Expired));
    assert_eq!(parties.slots_of(friend), None);
}

#[test]
fn both_sides_of_a_pending_invitation_can_find_it() {
    let [leader, friend, stranger] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();

    assert_eq!(parties.invitation_of(leader), Some(between(leader, friend)));
    assert_eq!(parties.invitation_of(friend), Some(between(leader, friend)));
    assert_eq!(parties.invitation_of(stranger), None);
}

#[test]
fn an_answered_invitation_is_no_longer_pending() {
    let [leader, friend] = players();
    let mut parties = party_of([leader, friend]);

    assert_eq!(parties.invitation_of(leader), None);
    assert_eq!(parties.invitation_of(friend), None);
    assert!(parties.expire(NOW + TIMEOUT).is_empty());
}

#[test]
fn a_tick_before_the_deadline_expires_nothing() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();

    let expired = parties.expire(NOW + TIMEOUT - Duration::from_millis(1));

    assert!(expired.is_empty());
    assert_eq!(parties.invitation_of(friend), Some(between(leader, friend)));
}

#[test]
fn a_tick_reports_each_expired_invitation_once_in_deadline_order() {
    let [first, second, third, fourth, fifth, sixth] = players();
    let mut parties = parties();
    let second_later = NOW + Duration::from_secs(1);
    parties
        .invite(between(third, fourth), Reach::Available, same_level, second_later)
        .unwrap();
    invite(&mut parties, first, second).unwrap();
    let much_later = NOW + Duration::from_secs(3);
    parties
        .invite(between(fifth, sixth), Reach::Available, same_level, much_later)
        .unwrap();

    let expired = parties.expire(second_later + TIMEOUT);

    assert_eq!(expired, [between(first, second), between(third, fourth)]);
    assert!(parties.expire(second_later + TIMEOUT).is_empty());
    assert_eq!(parties.pending_invitations(), 1);
    assert_eq!(parties.invitation_of(second), None);
}

#[test]
fn players_can_be_invited_again_after_an_expiry() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();
    let later = NOW + TIMEOUT;
    parties.expire(later);

    let again = parties.invite(between(friend, leader), Reach::Available, same_level, later);

    assert_eq!(again, Ok(()));
}

#[test]
fn a_disconnection_cancels_the_invitation_from_either_side() {
    let [leader, friend] = players();

    for gone in [leader, friend] {
        let mut parties = parties();
        invite(&mut parties, leader, friend).unwrap();
        parties.cancel_invitation(gone);
        assert_eq!(accept(&mut parties, leader, friend), Err(PartyRefusal::NoInvitation));
        assert_eq!(parties.pending_invitations(), 0);
        assert_eq!(parties.invitation_of(leader), None);
        assert_eq!(parties.invitation_of(friend), None);
    }
}

#[test]
fn a_disconnected_member_keeps_the_place_until_leaving_the_world() {
    let [leader, friend, third] = players();
    let mut parties = party_of([leader, friend, third]);

    parties.cancel_invitation(friend);
    assert_eq!(
        parties.slots_of(friend),
        Some(slots([Some(leader), Some(friend), Some(third)]))
    );

    parties.leave(friend).unwrap();
    assert_eq!(parties.slots_of(friend), None);
}

#[test]
fn a_player_with_a_party_cannot_be_invited() {
    let [leader, friend, stranger] = players();
    let mut parties = party_of([leader, friend]);

    assert_eq!(
        invite(&mut parties, stranger, friend),
        Err(PartyRefusal::AlreadyGrouped)
    );
}

#[test]
fn only_the_leader_invites() {
    let [leader, friend, stranger] = players();
    let mut parties = party_of([leader, friend]);

    assert_eq!(invite(&mut parties, friend, stranger), Err(PartyRefusal::NotLeader));
}

#[test]
fn a_member_inviting_a_grouped_player_is_refused_for_not_leading() {
    let [leader, member, other_leader, other_member] = players();
    let mut parties = party_of([leader, member]);
    join(&mut parties, other_leader, other_member);

    let invited = invite(&mut parties, member, other_member);

    assert_eq!(invited, Err(PartyRefusal::NotLeader));
}

#[test]
fn a_pending_invitation_refuses_before_an_existing_party_does() {
    let [leader, member, newcomer, other_leader, other_member] = players();
    let mut parties = party_of([leader, member]);
    join(&mut parties, other_leader, other_member);
    invite(&mut parties, leader, newcomer).unwrap();

    let from_inviting_leader = invite(&mut parties, leader, other_member);
    let to_inviting_leader = invite(&mut parties, other_leader, leader);

    assert_eq!(from_inviting_leader, Err(PartyRefusal::Busy));
    assert_eq!(to_inviting_leader, Err(PartyRefusal::Busy));
}

#[test]
fn the_sixth_member_is_refused_on_acceptance() {
    let [leader, second, third, fourth, fifth, sixth] = players();
    let mut parties = party_of([leader, second, third, fourth, fifth]);
    invite(&mut parties, leader, sixth).unwrap();

    assert_eq!(accept(&mut parties, leader, sixth), Err(PartyRefusal::Full));
    assert_eq!(parties.slots_of(sixth), None);
}

#[test]
fn the_configured_member_limit_applies() {
    let [leader, friend, third] = players();
    let mut parties = Parties::new(PartyRules::new(2, 130, TIMEOUT, LIFE, RANGE).unwrap());
    join(&mut parties, leader, friend);
    invite(&mut parties, leader, third).unwrap();

    assert_eq!(accept(&mut parties, leader, third), Err(PartyRefusal::Full));
}

#[test]
fn a_level_difference_of_130_is_the_most_allowed() {
    let [leader, friend] = players();
    let level_of = |player: PlayerId| if player == leader { 1 } else { 131 };
    let too_high = |player: PlayerId| if player == leader { 1 } else { 132 };

    assert_eq!(
        parties().invite(between(leader, friend), Reach::Available, level_of, NOW),
        Ok(())
    );
    assert_eq!(
        parties().invite(between(leader, friend), Reach::Available, too_high, NOW),
        Err(PartyRefusal::LevelGap)
    );
}

#[test]
fn a_newcomer_is_compared_with_the_lowest_and_highest_member() {
    let [leader, strong, newcomer] = players();

    for (level, allowed) in [(69, false), (70, true), (230, true), (231, false)] {
        let level_of = |player: PlayerId| match player {
            player if player == leader => 100,
            player if player == strong => 200,
            _ => level,
        };
        let mut parties = party_of([leader]);
        parties
            .invite(between(leader, strong), Reach::Available, level_of, NOW)
            .unwrap();
        let answer = Answer::Accept(Reach::Available);
        parties.answer(between(leader, strong), answer, level_of, NOW).unwrap();

        let invited = parties.invite(between(leader, newcomer), Reach::Available, level_of, NOW);

        assert_eq!(invited.is_ok(), allowed, "level {level}");
    }
}

#[test]
fn levels_are_checked_again_on_acceptance() {
    let [leader, friend] = players();
    let mut parties = parties();
    invite(&mut parties, leader, friend).unwrap();
    let level_of = |player: PlayerId| if player == leader { 141 } else { 10 };
    let answer = Answer::Accept(Reach::Available);

    let answered = parties.answer(between(leader, friend), answer, level_of, NOW);

    assert_eq!(answered, Err(PartyRefusal::LevelGap));
    assert_eq!(parties.slots_of(friend), None);
}

#[test]
fn those_behind_a_leaver_move_up_and_the_next_one_joins_last() {
    let [leader, second, third, fourth, fifth] = players();
    let mut parties = party_of([leader, second, third, fourth]);
    let remaining = slots([Some(leader), Some(third), Some(fourth)]);

    assert_eq!(parties.leave(second), Ok(Departure::Left { remaining }));
    for member in [leader, third, fourth] {
        assert_eq!(parties.slots_of(member), Some(remaining));
    }
    assert_eq!(parties.slots_of(second), None);

    join(&mut parties, leader, fifth);
    let joined = slots([Some(leader), Some(third), Some(fourth), Some(fifth)]);
    assert_eq!(parties.slots_of(leader), Some(joined));
}

#[test]
fn the_leader_leaving_disbands_even_a_large_party() {
    let [leader, second, third] = players();
    let mut parties = party_of([leader, second, third]);
    let members = slots([Some(leader), Some(second), Some(third)]);

    assert_eq!(parties.leave(leader), Ok(Departure::Disbanded { members }));
    for player in [leader, second, third] {
        assert_eq!(parties.slots_of(player), None);
    }
    assert_eq!(invite(&mut parties, third, second), Ok(()));
}

#[test]
fn a_party_left_with_one_member_disbands() {
    let [leader, friend] = players();
    let mut parties = party_of([leader, friend]);
    let members = slots([Some(leader), Some(friend)]);

    assert_eq!(parties.leave(friend), Ok(Departure::Disbanded { members }));
    assert_eq!(parties.slots_of(leader), None);
}

#[test]
fn disbanding_withdraws_the_invitation_the_party_had_sent() {
    let [leader, friend, newcomer] = players();

    for gone in [leader, friend] {
        let mut parties = party_of([leader, friend]);
        invite(&mut parties, leader, newcomer).unwrap();

        let departure = parties.leave(gone);

        assert!(matches!(departure, Ok(Departure::Disbanded { .. })));
        for player in [leader, friend, newcomer] {
            assert_eq!(parties.invitation_of(player), None);
        }
        assert_eq!(parties.pending_invitations(), 0);
        assert_eq!(accept(&mut parties, leader, newcomer), Err(PartyRefusal::NoInvitation));
        assert_eq!(parties.slots_of(leader), None);
        assert_eq!(parties.slots_of(newcomer), None);
    }
}

#[test]
fn an_invitation_stays_open_while_the_party_goes_on() {
    let [leader, second, third, newcomer] = players();
    let mut parties = party_of([leader, second, third]);
    invite(&mut parties, leader, newcomer).unwrap();

    parties.leave(second).unwrap();

    assert_eq!(parties.invitation_of(newcomer), Some(between(leader, newcomer)));
    let joined = slots([Some(leader), Some(third), Some(newcomer)]);
    assert_eq!(accept(&mut parties, leader, newcomer), Ok(Answered::Joined(joined)));
}

#[test]
fn the_leader_can_expel_a_member() {
    let [leader, second, third] = players();
    let mut parties = party_of([leader, second, third]);
    let remaining = slots([Some(leader), Some(third)]);

    assert_eq!(parties.expel(leader, second), Ok(Departure::Left { remaining }));
    assert_eq!(parties.slots_of(third), Some(remaining));
    assert_eq!(parties.slots_of(second), None);
}

#[test]
fn a_member_cannot_expel_another() {
    let [leader, second, third] = players();
    let mut parties = party_of([leader, second, third]);

    assert_eq!(parties.expel(second, third), Err(PartyRefusal::NotLeader));
    assert_eq!(
        parties.slots_of(third),
        Some(slots([Some(leader), Some(second), Some(third)]))
    );
}

#[test]
fn the_leader_cannot_expel_someone_outside_the_party() {
    let [leader, friend, stranger, other] = players();
    let mut parties = party_of([leader, friend]);
    join(&mut parties, stranger, other);

    assert_eq!(parties.expel(leader, stranger), Err(PartyRefusal::NotInParty));
    assert_eq!(parties.slots_of(stranger), Some(slots([Some(stranger), Some(other)])));
}

#[test]
fn a_player_without_a_party_has_nothing_to_leave() {
    let [player] = players();

    assert_eq!(parties().leave(player), Err(PartyRefusal::NotInParty));
}

#[test]
fn rules_keep_the_configured_life_interval() {
    let interval = Duration::from_millis(250);
    let rules = PartyRules::new(5, 130, TIMEOUT, interval, RANGE).unwrap();

    assert_eq!(rules.life_interval(), interval);
}

#[test]
fn a_life_interval_of_zero_is_refused() {
    assert!(PartyRules::new(5, 130, TIMEOUT, Duration::ZERO, RANGE).is_err());
}

#[test]
fn no_party_is_due_to_hear_of_life_before_the_interval() {
    let [leader, friend] = players();
    let mut parties = party_of([leader, friend]);

    assert!(parties.due_for_life(LIFE - Duration::from_millis(1)).is_empty());
}

#[test]
fn every_party_is_due_once_per_interval_with_its_places() {
    let [leader, friend, other, guest] = players();
    let mut parties = party_of([leader, friend]);
    join(&mut parties, other, guest);
    let both = [slots([Some(leader), Some(friend)]), slots([Some(other), Some(guest)])];

    for second in [1, 2] {
        assert_eq!(parties.due_for_life(LIFE * second), both, "second {second}");
        assert!(parties.due_for_life(LIFE * second).is_empty(), "second {second} again");
    }
}

#[test]
fn missed_intervals_are_not_made_up_for() {
    let [leader, friend] = players();
    let mut parties = party_of([leader, friend]);

    assert_eq!(parties.due_for_life(LIFE * 5).len(), 1);
    assert!(parties.due_for_life(LIFE * 6 - Duration::from_millis(1)).is_empty());
    assert_eq!(parties.due_for_life(LIFE * 6).len(), 1);
}

#[test]
fn a_disbanded_party_is_never_due() {
    let [leader, friend] = players();
    let mut parties = party_of([leader, friend]);
    parties.leave(friend).unwrap();

    assert!(parties.due_for_life(LIFE).is_empty());
}

const MONSTER: Cell = Cell { x: 100, y: 100 };

fn sharing_within(range: u8) -> Parties {
    match PartyRules::new(5, 130, TIMEOUT, LIFE, range) {
        Ok(rules) => Parties::new(rules),
        Err(error) => panic!("a range of {range} must be valid: {error}"),
    }
}

#[test]
fn rules_keep_the_configured_experience_range() {
    let rules = PartyRules::new(5, 130, TIMEOUT, LIFE, 4).unwrap();

    assert_eq!(rules.experience_range(), 4);
}

#[test]
fn an_experience_range_of_zero_is_refused() {
    assert!(PartyRules::new(5, 130, TIMEOUT, LIFE, 0).is_err());
}

#[test]
fn a_member_shares_only_strictly_closer_than_the_range_in_a_straight_line() {
    let parties = sharing_within(10);

    for (x, y, shares) in [
        (100, 100, true),
        (109, 100, true),
        (91, 100, true),
        (110, 100, false),
        (100, 90, false),
        (107, 107, true),
        (108, 106, false),
    ] {
        let member = Cell { x, y };
        assert_eq!(parties.in_experience_range(member, MONSTER), shares, "{member:?}");
    }
}

#[test]
fn the_configured_experience_range_applies() {
    let parties = sharing_within(3);

    assert!(parties.in_experience_range(Cell { x: 102, y: 102 }, MONSTER));
    assert!(!parties.in_experience_range(Cell { x: 103, y: 100 }, MONSTER));
}

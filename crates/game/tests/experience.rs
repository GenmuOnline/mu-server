//! Which proposals are accepted and how much experience each share is worth.

mod experience_support;

use experience_support::{arena, at_level, kill, proposal};
use game::experience::{GrantError, ProposalError, Recipient, grant, validate_proposal};
use game::{ExperienceProposal, Kill, PlayerId, ShareMode, World};

/// A death shared evenly by two knights.
fn duo(rate: f64) -> (World, Kill, PlayerId, PlayerId) {
    let (mut world, players) = arena(10, &["dark_knight", "dark_knight"]);
    let kill = kill(
        &mut world,
        rate,
        ShareMode::Individual,
        &[(players[0], 5), (players[1], 5)],
    );
    (world, kill, players[0], players[1])
}

fn granted(rate: f64, level: u16, base: u64, vip_bonus_percent: u32) -> Result<u64, GrantError> {
    let (mut world, players) = arena(10, &["dark_knight"]);
    let kill = kill(&mut world, rate, ShareMode::Individual, &[(players[0], 10)]);
    let recipient = Recipient {
        player: players[0],
        level,
        vip_bonus_percent,
    };
    let grant = grant(&kill, &[], &proposal(&kill, &[(players[0], base)]), &[recipient])?;
    Ok(grant.shares()[0].experience)
}

#[test]
fn a_share_is_multiplied_once_and_truncated() {
    assert_eq!(granted(1.5, 1, 3, 0), Ok(4));
    assert_eq!(granted(2500.0, 1, 100, 0), Ok(250_000));
    assert_eq!(granted(0.0, 1, 100, 0), Ok(0));
}

#[test]
fn a_vip_bonus_is_added_to_the_rate_of_the_world() {
    assert_eq!(granted(5.0, 1, 10, 20), Ok(52));
    assert_eq!(granted(1.5, 1, 3, 20), Ok(5));
}

#[test]
fn a_share_is_capped_at_the_threshold_of_its_level_before_the_rate() {
    assert_eq!(granted(1.0, 1, 1 << 62, 0), Ok(100));
    assert_eq!(granted(2.0, 387, u64::MAX, 0), Ok(1_312_118_480));
}

#[test]
fn an_amount_too_large_to_hold_refuses_the_grant() {
    for rate in [1e18, 1e300] {
        assert!(
            matches!(granted(rate, 1, 100, 0), Err(GrantError::Overflow(_))),
            "{rate}"
        );
    }
    assert_eq!(granted(1e300, 1, 0, 0), Ok(0));
}

#[test]
fn an_amount_that_storage_cannot_hold_refuses_the_grant() {
    assert_eq!(granted(1e17, 1, 92, 0), Ok(9_200_000_000_000_000_000));
    assert!(matches!(granted(1e17, 1, 93, 0), Err(GrantError::Overflow(_))));
}

#[test]
fn a_rate_is_the_decimal_the_operator_wrote() {
    assert_eq!(granted(1.2, 1, 35, 0), Ok(42));
    assert_eq!(granted(1.2, 1, 5, 0), Ok(6));
    assert_eq!(granted(0.29, 1, 100, 0), Ok(29));
    assert_eq!(granted(0.7, 1, 10, 30), Ok(10));
}

#[test]
fn a_rate_of_zero_turns_experience_off_even_with_a_vip_bonus() {
    for rate in [0.0, -0.0] {
        assert_eq!(granted(rate, 1, 100, 20), Ok(0), "{rate}");
    }
}

fn refused(kill: &Kill, proposal: &ExperienceProposal) -> ProposalError {
    let Err(refusal) = validate_proposal(kill, &[], proposal) else {
        panic!("accepted {proposal:?}");
    };
    refusal
}

#[test]
fn every_contributor_gets_exactly_one_share_even_when_it_is_zero() {
    let (_, kill, a, b) = duo(1.0);
    assert_eq!(
        validate_proposal(&kill, &[], &proposal(&kill, &[(a, 0), (b, 3)])),
        Ok(())
    );
    assert_eq!(refused(&kill, &proposal(&kill, &[(a, 3)])), ProposalError::Missing(b));
    let twice = proposal(&kill, &[(a, 3), (b, 3), (a, 3)]);
    assert_eq!(refused(&kill, &twice), ProposalError::Duplicate(a));
}

#[test]
fn a_recipient_outside_the_death_refuses_the_whole_proposal() {
    let (mut world, players) = arena(10, &["dark_knight", "dark_knight"]);
    let kill = kill(&mut world, 1.0, ShareMode::Individual, &[(players[0], 10)]);
    let both = proposal(&kill, &[(players[0], 3), (players[1], 3)]);
    assert_eq!(refused(&kill, &both), ProposalError::Stranger(players[1]));
    let error = grant(&kill, &[], &both, &at_level(&players, 1));
    assert_eq!(error, Err(GrantError::Proposal(ProposalError::Stranger(players[1]))));
}

#[test]
fn a_finisher_left_out_of_a_full_list_of_attackers_gets_no_share() {
    let (mut world, players) = arena(41, &["dark_knight"; 41]);
    let blows: Vec<_> = players.iter().map(|&player| (player, 1)).collect();
    let kill = kill(&mut world, 1.0, ShareMode::Individual, &blows);
    let listed: Vec<_> = players[..40].iter().map(|&player| (player, 1)).collect();
    assert_eq!(validate_proposal(&kill, &[], &proposal(&kill, &listed)), Ok(()));
    let all: Vec<_> = players.iter().map(|&player| (player, 1)).collect();
    assert_eq!(
        refused(&kill, &proposal(&kill, &all)),
        ProposalError::Stranger(players[40])
    );
}

#[test]
fn a_proposal_for_another_death_is_refused() {
    let (mut world, first, a, b) = duo(1.0);
    let second = kill(&mut world, 1.0, ShareMode::Individual, &[(a, 5), (b, 5)]);
    let answer = proposal(&second, &[(a, 1), (b, 1)]);
    let other = ProposalError::OtherDeath {
        death: first.id,
        answered: second.id,
    };
    assert_eq!(refused(&first, &answer), other);
}

#[test]
fn an_individual_death_takes_no_common_total() {
    let (_, kill, a, b) = duo(1.0);
    let mut answer = proposal(&kill, &[(a, 1), (b, 1)]);
    answer.party_total = Some(2);
    assert_eq!(refused(&kill, &answer), ProposalError::UnexpectedTotal);
}

#[test]
fn a_party_death_needs_its_total_and_a_share_for_each_member() {
    let (mut world, players) = arena(10, &["dark_knight", "dark_knight", "dark_knight"]);
    let kill = kill(&mut world, 1.0, ShareMode::Party, &[(players[2], 1), (players[0], 9)]);
    let party = &players[..2];
    let mut answer = proposal(&kill, &[(players[0], 14), (players[1], 14)]);
    assert_eq!(
        validate_proposal(&kill, party, &answer),
        Err(ProposalError::MissingTotal)
    );
    answer.party_total = Some(24);
    assert_eq!(validate_proposal(&kill, party, &answer), Ok(()));

    let mut short = proposal(&kill, &[(players[0], 14)]);
    short.party_total = Some(24);
    let absent = validate_proposal(&kill, party, &short);
    assert_eq!(absent, Err(ProposalError::Missing(players[1])));
    short.shares = proposal(&kill, &[(players[2], 14)]).shares;
    let outsider = validate_proposal(&kill, party, &short);
    assert_eq!(outsider, Err(ProposalError::Stranger(players[2])));
}

#[test]
fn a_party_death_without_eligible_members_takes_a_total_of_zero_only() {
    let (mut world, players) = arena(10, &["dark_knight"]);
    let kill = kill(&mut world, 1.0, ShareMode::Party, &[(players[0], 10)]);
    let mut answer = proposal(&kill, &[]);
    assert_eq!(validate_proposal(&kill, &[], &answer), Err(ProposalError::MissingTotal));
    answer.party_total = Some(24);
    let refused = validate_proposal(&kill, &[], &answer);
    assert_eq!(refused, Err(ProposalError::TotalWithoutMembers(24)));
    answer.party_total = Some(0);
    assert_eq!(validate_proposal(&kill, &[], &answer), Ok(()));
    answer.shares = proposal(&kill, &[(players[0], 0)]).shares;
    let outsider = validate_proposal(&kill, &[], &answer);
    assert_eq!(outsider, Err(ProposalError::Stranger(players[0])));
}

#[test]
fn a_recipient_without_a_known_level_refuses_the_grant() {
    let (_, kill, a, b) = duo(1.0);
    let answer = proposal(&kill, &[(a, 1), (b, 1)]);
    let error = grant(&kill, &[], &answer, &at_level(&[a], 1));
    assert_eq!(error, Err(GrantError::UnknownRecipient(b)));
}

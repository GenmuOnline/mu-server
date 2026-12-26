//! A party's experience and Zen, from the blow that confirms a death to what each member is paid.

use game::party::{Answer, Invitation, Parties, PartyRules, Reach};

use super::zen::{drop_loot, piles};
use super::*;

/// One member as they stand beside the monsters: class and level.
type Member = (&'static str, u16);

const KNIGHT: Member = ("dark_knight", 10);

/// A formed party on the hero's cell, led by the hero.
struct Band {
    arena: Arena,
    worker: Worker,
    members: Vec<PlayerId>,
}

impl Band {
    fn of(rule: MonsterExperienceRule, members: &[Member]) -> Self {
        Self::facing(rule, monster(), members)
    }

    fn facing(rule: MonsterExperienceRule, kind: MonsterKind, members: &[Member]) -> Self {
        let (experience, jobs, replies) = Experience::new(Arc::new(rule), &budget(4));
        let (&(class, level), others) = members.split_first().expect("a leader");
        let mut arena = arena_as(experience, kind, class);
        drop_loot(&mut arena, false);
        let hero = arena.hero;
        dress(&mut arena, hero, level);
        let mut members = vec![hero];
        for (&other, index) in others.iter().zip(2..) {
            members.push(enlist(&mut arena, other, index));
        }
        form_party(&mut arena, &members);
        Self {
            arena,
            worker: Worker { jobs, replies },
            members,
        }
    }

    fn answer(&mut self, milliseconds: u64) {
        let reply = self.worker.evaluate_next();
        self.worker.answer(reply);
        self.arena.turn(milliseconds);
    }

    /// The hero's blow kills a monster and its proposal arrives in time.
    fn hunt(&mut self) {
        self.arena.kill(1, 1_000);
        self.answer(1_050);
    }

    fn paid(&self) -> Vec<u64> {
        let experience = |&member| experience_of(&self.arena, member).expect("loaded experience");
        self.members.iter().map(experience).collect()
    }
}

fn dress(arena: &mut Arena, player: PlayerId, level: u16) {
    let attributes = CombatAttributes { level, ..knight() };
    let client = arena.sim.clients.get_mut(&player).expect("a client");
    client.combat = Some(PlayerCombat::entering(attributes, 110.0, 20.0).with_experience(0));
}

fn enlist(arena: &mut Arena, (class, level): Member, index: u16) -> PlayerId {
    let arrival = Arrival {
        name: format!("Member{index}"),
        class: ClassKey(class.into()),
        map: MAP,
        cell: HERO,
        facing: Direction::South,
    };
    let player = arena
        .sim
        .world
        .enter(arrival, &mut Vec::new())
        .expect("a member enters");
    let mut other = client();
    other.index = VisibleIndex::Unmanaged(index);
    arena.sim.clients.insert(player, other);
    dress(arena, player, level);
    player
}

fn form_party(arena: &mut Arena, members: &[PlayerId]) {
    let rules = PartyRules::new(5, 130, Duration::from_secs(5)).expect("valid rules");
    let parties = arena.sim.parties.get_or_insert_with(|| Parties::new(rules));
    let (&inviter, invitees) = members.split_first().expect("a leader");
    for &invitee in invitees {
        let invitation = Invitation { inviter, invitee };
        let asked = parties.invite(invitation, Reach::Available, |_| 10, Duration::ZERO);
        asked.expect("an invitation");
        let accept = Answer::Accept(Reach::Available);
        let answered = parties.answer(invitation, accept, |_| 10, Duration::ZERO);
        answered.expect("a member");
    }
}

#[test]
fn two_level_ten_members_take_half_each_and_the_zen_follows_the_whole_total() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);

    band.hunt();

    assert_eq!(band.paid(), [14, 14]);
    assert_eq!(piles(&band.arena), [31]);
}

//! A party's experience and Zen, from the blow that confirms a death to what each member is paid.

use game::items::ClassRequirement;
use game::party::{Answer, Invitation, Parties, PartyRules, Reach};
use game::skills::{ClientSkill, SkillKind, SkillTarget};
use game::{DeathRules, ItemDrop, LevelTier, LevelTiers, Location, RankPenalty, RespawnArea};

use self::line::Line;
use super::zen::{drop_loot, losses, piles, wait_for_zen};
use super::*;
use crate::death::{DeathCause, DeathHandle};

mod after_death;
mod area;
mod eligibility;
mod held;
mod line;
mod rejection;

/// One member as they stand beside the monsters: class and level.
type Member = (&'static str, u16);

const KNIGHT: Member = ("dark_knight", 10);

/// A formed party on the hero's cell, led by the hero.
struct Band {
    arena: Arena,
    worker: Worker,
    members: Vec<PlayerId>,
    /// Keeps every member online.
    line: Line,
}

impl Band {
    fn of(rule: MonsterExperienceRule, members: &[Member]) -> Self {
        Self::facing(rule, monster(), members)
    }

    fn facing(rule: MonsterExperienceRule, kind: MonsterKind, members: &[Member]) -> Self {
        Self::among(rule, kind, members, &[four_of_them()])
    }

    fn among(rule: MonsterExperienceRule, kind: MonsterKind, members: &[Member], spawns: &[Spawn]) -> Self {
        let (experience, jobs, replies) = Experience::new(Arc::new(rule), &budget(4));
        let (&(class, level), others) = members.split_first().expect("a leader");
        let mut arena = arena_spawning(experience, kind, class, spawns);
        drop_loot(&mut arena, false);
        let hero = arena.hero;
        dress(&mut arena, hero, level);
        let mut members = vec![hero];
        for (&other, index) in others.iter().zip(2..) {
            members.push(enlist(&mut arena, other, index));
        }
        let mut line = Line::open();
        for &member in &members {
            line.connect(&mut arena, member);
        }
        form_party(&mut arena, &members);
        Self {
            arena,
            worker: Worker { jobs, replies },
            members,
            line,
        }
    }

    /// Somebody else who comes online beside the monsters, outside the party so far.
    fn newcomer(&mut self, member: Member, index: u16) -> PlayerId {
        let player = enlist(&mut self.arena, member, index);
        self.line.connect(&mut self.arena, player);
        player
    }

    fn answer(&mut self, milliseconds: u64) {
        let reply = self.worker.evaluate_next();
        self.worker.answer(reply);
        self.arena.turn(milliseconds);
    }

    /// Confirms a death by the blow of somebody who may stand beyond reach of their own swing.
    fn confirm_blow_of(&mut self, finisher: PlayerId, level: u16) {
        self.arena.turn(1_000);
        let world = &mut self.arena.sim.world;
        let aim = world.monster_at(finisher, 1).expect("a monster");
        let strike = Strike {
            attacker: finisher,
            level,
            // The thread decides the division when it confirms the death.
            mode: ShareMode::Individual,
            damage: 1,
        };
        let mut facts = Vec::new();
        let struck = world.strike_monster(aim, strike, self.arena.sim.now, &mut facts);
        struck.expect("an applied blow");
        self.arena.sim.request_experience(kills_in(&facts).collect());
    }

    fn place(&mut self, member: usize, map: MapNumber, x: u8, y: u8) {
        let destination = Location {
            map,
            cell: Cell { x, y },
            facing: Direction::South,
        };
        let moved = self
            .arena
            .sim
            .world
            .relocate(self.members[member], destination, &mut Vec::new());
        moved.expect("a walkable cell");
    }

    /// The hero's blow kills a monster and its proposal arrives in time.
    fn hunt(&mut self) {
        self.arena.kill(1, 1_000);
        self.answer(1_050);
    }

    /// Lets the Zen of a death at `killed_at` appear before the floor is read.
    fn wait_for_zen(&mut self, killed_at: u64) {
        wait_for_zen(&mut self.arena, killed_at);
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

fn party_rules() -> PartyRules {
    let seconds = Duration::from_secs;
    PartyRules::new(5, 130, seconds(5), seconds(1), 10).expect("valid rules")
}

fn form_party(arena: &mut Arena, members: &[PlayerId]) {
    let rules = party_rules();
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
    band.wait_for_zen(1_000);

    assert_eq!(band.paid(), [14, 14]);
    assert_eq!(piles(&band.arena), [31]);
}

#[test]
fn a_member_who_finishes_the_monster_shares_with_the_leader() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    let rules = party_rules();
    band.arena.sim.parties = Some(Parties::new(rules));
    let led_by_the_other = [band.members[1], band.members[0]];
    form_party(&mut band.arena, &led_by_the_other);

    band.hunt();

    assert_eq!(band.paid(), [14, 14]);
}

#[test]
fn the_three_classes_together_take_the_trio_bonus() {
    let trio = [KNIGHT, ("dark_wizard", 10), ("fairy_elf", 10)];
    let mut band = Band::of(season_one(), &trio);

    band.hunt();
    band.wait_for_zen(1_000);

    assert_eq!(band.paid(), [16, 16, 16]);
    assert_eq!(piles(&band.arena), [31]);
}

#[test]
fn three_members_of_only_two_classes_take_the_ordinary_bonus() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, ("dark_wizard", 10)]);

    band.hunt();

    assert_eq!(band.paid(), [12, 12, 12]);
}

/// The rule of the repository with the five classes of the season.
fn season_one_of_five_classes() -> MonsterExperienceRule {
    let generation = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let classes = [
        "dark_wizard",
        "dark_knight",
        "fairy_elf",
        "magic_gladiator",
        "dark_lord",
    ];
    let classes = classes.map(String::from).into();
    MonsterExperienceRule::load(&generation, &budget(4), classes).expect("the rule of the repository")
}

#[test]
fn a_dark_lord_does_not_stand_in_for_the_wizard_of_the_trio() {
    let group = [("dark_lord", 10), KNIGHT, ("fairy_elf", 10)];
    let mut band = Band::of(season_one_of_five_classes(), &group);

    band.hunt();

    assert_eq!(band.paid(), [12, 12, 12]);
}

#[test]
fn a_party_of_all_five_classes_takes_the_trio_bonus_for_five() {
    let group = [
        KNIGHT,
        ("dark_wizard", 10),
        ("fairy_elf", 10),
        ("magic_gladiator", 10),
        ("dark_lord", 10),
    ];
    let mut band = Band::of(season_one_of_five_classes(), &group);

    band.hunt();

    assert_eq!(band.paid(), [12, 12, 12, 12, 12]);
}

#[test]
fn the_trio_splits_its_total_by_level() {
    let trio = [KNIGHT, ("dark_wizard", 15), ("fairy_elf", 20)];
    let mut band = Band::of(season_one(), &trio);

    band.hunt();

    assert_eq!(band.paid(), [10, 16, 21]);
}

#[test]
fn an_attacker_outside_the_finishers_party_takes_nothing() {
    let tough = MonsterKind {
        life: NonZeroU32::new(TOUGH_LIFE).expect("positive"),
        ..monster()
    };
    let mut band = Band::facing(season_one(), tough, &[KNIGHT, KNIGHT]);
    let outsider = band.newcomer(KNIGHT, 9);
    hit(&mut band.arena, outsider, 1, 5);

    band.hunt();

    assert_eq!(band.paid(), [14, 14]);
    assert_eq!(experience_of(&band.arena, outsider), Some(0));
}

/// Two members of a party and a hero outside it, beside a monster a member has half killed.
fn half_killed_beside_a_party() -> (Arena, Worker, Line, [PlayerId; 3]) {
    let tough = MonsterKind {
        life: NonZeroU32::new(TOUGH_LIFE).expect("positive"),
        ..monster()
    };
    let (experience, jobs, replies) = Experience::new(Arc::new(season_one()), &budget(4));
    let mut arena = arena_of(experience, tough);
    let hero = arena.hero;
    dress(&mut arena, hero, 10);
    let grouped = [enlist(&mut arena, KNIGHT, 2), enlist(&mut arena, KNIGHT, 3)];
    let mut line = Line::open();
    for player in [hero, grouped[0], grouped[1]] {
        line.connect(&mut arena, player);
    }
    form_party(&mut arena, &grouped);
    hit(&mut arena, grouped[0], 1, TOUGH_LIFE / 2);
    (arena, Worker { jobs, replies }, line, [hero, grouped[0], grouped[1]])
}

/// Answers the death and reads what the hero, the attacking member and the idle one hold.
fn paid_once_answered(arena: &mut Arena, worker: &mut Worker, players: [PlayerId; 3]) -> [Option<u64>; 3] {
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);
    players.map(|player| experience_of(arena, player))
}

#[test]
fn a_finisher_without_a_party_leaves_the_death_divided_by_damage() {
    let (mut arena, mut worker, _line, players) = half_killed_beside_a_party();

    arena.turn(1_000);
    hit(&mut arena, players[0], 1, TOUGH_LIFE / 2);

    let paid = paid_once_answered(&mut arena, &mut worker, players);
    assert_eq!(paid, [Some(12), Some(12), Some(0)]);
}

#[test]
fn a_blow_beyond_the_life_left_counts_up_to_the_whole_life_of_the_monster() {
    let (mut arena, mut worker, _line, players) = half_killed_beside_a_party();

    // The hero's swing takes at least 40 of the 5 left, and counts as the 10 the monster was born with.
    arena.kill(1, 1_000);

    let paid = paid_once_answered(&mut arena, &mut worker, players);
    assert_eq!(paid, [Some(24), Some(12), Some(0)]);
}

#[test]
fn a_summon_that_finishes_the_monster_shares_with_its_owners_party() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    // The owner's own blow would leave 40 Zen; a summon's takes no bonus from them.
    let attributes = CombatAttributes {
        level: 10,
        zen_bonus_percent: 40,
        ..knight()
    };
    let owner = band.arena.sim.clients.get_mut(&band.arena.hero);
    owner.expect("the hero's client").combat = Some(PlayerCombat::entering(attributes, 110.0, 20.0).with_experience(0));
    let summon = call_goblin(&mut band.arena);

    finish_with(&mut band.arena, summon);
    band.answer(1_100);
    band.wait_for_zen(1_000);

    assert_eq!(band.paid(), [14, 14]);
    assert_eq!(piles(&band.arena), [31]);
}

/// The hero casts the summon skill, which the thread resolves like any other cast.
fn call_goblin(arena: &mut Arena) -> game::MonsterId {
    let key = SkillKey("summon_goblin".into());
    let mut catalog = SkillCatalog::default();
    let skill = SkillKind {
        key: key.clone(),
        client: ClientSkill { number: 30 },
        classes: vec![ClassRequirement {
            key: ClassKey("dark_knight".into()),
            promoted: false,
        }],
        requires: Default::default(),
        mana: 0,
        ag: 0,
        range: 0,
        target: SkillTarget::Caster,
        action: SkillAction::Summon {
            monster: "goblin".into(),
        },
    };
    catalog.insert(skill).expect("one skill");
    let catalog = Arc::new(catalog);
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    let combat = client.combat.take().expect("combat");
    client.combat = Some(combat.with_skills(book, catalog.clone()));
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = catalog;
    let request = CastRequest {
        player: arena.hero,
        player_index: 1,
        skill: Some(key),
        target: 1,
        received: Instant::now(),
    };
    let cast = QueuedCast::admit(&arena.sim.world, request);
    let queue = arena.sim.pending.entry(arena.hero).or_default();
    queue.push_back(Movement::Cast(cast));
    arena.turn(1_000);
    arena.sim.world.summon_of(arena.hero).expect("the goblin arrives")
}

/// Orders the summon's blow again while it misses, and offers the rule the death it causes.
fn finish_with(arena: &mut Arena, summon: game::MonsterId) {
    for _ in 0..200 {
        let Some(target) = arena.sim.world.monster_at(arena.hero, 1) else {
            return;
        };
        let felled = arena.sim.land_summon_blows(vec![(summon, target)]);
        arena.sim.offer_experience(felled.deaths);
    }
    panic!("the goblin never hit");
}

#[test]
fn reputation_credits_only_the_summon_owner_once_when_the_group_is_paid() {
    assert_eq!(summon_recovery_balances(1.0, 7), [7, 0]);
}

#[test]
fn reputation_earns_nothing_for_zero_experience_or_a_disabled_pve_source() {
    assert_eq!(summon_recovery_balances(0.0, 7), [0, 0]);
    assert_eq!(summon_recovery_balances(1.0, 0), [0, 0]);
}

fn summon_recovery_balances(experience: f64, points: u32) -> Vec<u32> {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    band.arena.sim.reputation_recovery = Some(game::ReputationRecovery {
        step_cost: NonZeroU32::new(11).unwrap(),
        points_per_second: 0,
        points_per_pve_kill: points,
    });
    let rates = game::KillRates::new(experience, 1.0, 1.0).unwrap();
    band.arena.sim.world.set_kill_rates(rates);
    let ledgers = band
        .members
        .iter()
        .map(|player| enroll_recovery(&mut band.arena.sim, *player))
        .collect::<Vec<_>>();
    let summon = call_goblin(&mut band.arena);
    finish_with(&mut band.arena, summon);
    band.answer(1_100);
    band.arena.turn(1_200);
    ledgers
        .iter()
        .map(|ledger| ledger.next().map_or(0, |(_, state)| state.progress))
        .collect()
}

fn enroll_recovery(simulation: &mut Simulation, player: PlayerId) -> Arc<crate::reputation::ReputationLedger> {
    let ledger = Arc::new(crate::reputation::ReputationLedger::warned_for_test());
    let mut death = eligibility::death_handle();
    death.reputation_ledger = Some(Arc::clone(&ledger));
    simulation.clients.get_mut(&player).unwrap().death = Some(death);
    ledger
}

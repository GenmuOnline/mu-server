//! What changes between the death and its proposal does not change who is paid, or how much.

use super::*;

/// Three knights kill, `change` happens, and then the proposal arrives.
fn paid_after(change: impl FnOnce(&mut Band)) -> Vec<u64> {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, KNIGHT]);
    band.arena.kill(1, 1_000);
    change(&mut band);
    band.answer(1_050);
    band.paid()
}

const EACH: [u64; 3] = [12, 12, 12];

fn paid_after_reflection_and_step(from: Cell, direction: Direction, to: Cell) -> Vec<u64> {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let rules = content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("Season 1 content")
        .generation
        .game_rules()
        .monsters;
    let hero = band.members[0];
    let member = band.members[1];
    band.place(1, MAP, from.x, from.y);
    let world = &mut band.arena.sim.world;
    world.set_monster_rules(rules);
    let monster = world.monster_sightings(hero)[0].monster;
    let strike = Strike {
        attacker: hero,
        level: 10,
        mode: ShareMode::Individual,
        damage: 1,
    };
    world.queue_monster_reflection(monster, strike, Duration::ZERO);
    let path = game::Path {
        from,
        steps: vec![direction],
        facing: direction,
    };
    world.walk(member, path, Duration::ZERO, &mut Vec::new());
    assert_eq!(world.where_is(member), Some((MAP, from)));

    band.arena.turn(11);
    assert_eq!(band.arena.sim.world.where_is(member), Some((MAP, to)));
    band.answer(50);
    band.paid()
}

#[test]
fn stepping_out_of_range_does_not_lose_a_reflected_kills_share() {
    let inside = Cell { x: 110, y: 100 };
    let outside = Cell { x: 111, y: 100 };
    assert_eq!(
        paid_after_reflection_and_step(inside, Direction::East, outside),
        [14, 14]
    );
}

#[test]
fn stepping_into_range_does_not_gain_a_reflected_kills_share() {
    let inside = Cell { x: 110, y: 100 };
    let outside = Cell { x: 111, y: 100 };
    let paid = paid_after_reflection_and_step(outside, Direction::West, inside);
    assert!(paid[0] > 0, "{paid:?}");
    assert_eq!(paid[1], 0);
}

#[test]
fn a_member_who_loses_the_connection_keeps_the_experience() {
    let paid = paid_after(|band| {
        let player = band.members[2];
        band.arena.sim.detach(player);
    });

    assert_eq!(paid, EACH);
}

#[test]
fn a_member_who_walks_away_keeps_the_experience() {
    let paid = paid_after(|band| band.place(2, OTHER_MAP, 101, 100));

    assert_eq!(paid, EACH);
}

#[test]
fn a_member_who_leaves_the_party_keeps_the_experience() {
    let paid = paid_after(|band| {
        let player = band.members[2];
        let parties = band.arena.sim.parties.as_mut().expect("parties");
        parties.leave(player).expect("a member");
    });

    assert_eq!(paid, EACH);
}

#[test]
fn a_newcomer_to_the_party_takes_nothing_of_an_earlier_death() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    band.arena.kill(1, 1_000);
    let newcomer = band.newcomer(KNIGHT, 3);
    form_party(&mut band.arena, &[band.members[0], newcomer]);

    band.answer(1_050);

    assert_eq!(band.paid(), [14, 14]);
    assert_eq!(experience_of(&band.arena, newcomer), Some(0));
}

#[test]
fn a_member_who_leaves_the_world_does_not_raise_the_others_parts() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, KNIGHT]);
    band.arena.kill(1, 1_000);
    let gone = band.members.pop().expect("a third member");
    band.arena.sim.leave(gone);

    band.answer(1_050);

    assert_eq!(band.paid(), [12, 12]);
    assert_eq!(band.arena.stats().left, 1);
}

#[test]
fn an_exit_of_a_member_who_never_struck_saves_their_part() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT]);
    band.arena.kill(1, 1_000);
    let (reply, mut snapshot) = oneshot::channel();
    band.arena.sim.handle(ToWorld::Snapshot {
        player: band.members[1],
        exiting: true,
        reply,
    });
    assert!(snapshot.try_recv().is_err(), "the proposal is still awaited");

    band.answer(1_050);

    assert_eq!(saved_experience(&mut snapshot), Some(14));
}

#[test]
fn a_member_who_teleports_away_in_the_turn_of_the_death_keeps_the_experience() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, ("dark_wizard", 10)]);
    band.place(2, MAP, 108, 100);
    let wizard = band.members[2];
    let landing = Cell { x: 111, y: 100 };
    ready_teleport(&mut band.arena, wizard, landing);

    band.arena.kill(1, 1_000);
    assert_eq!(band.arena.sim.world.where_is(wizard), Some((MAP, landing)), "no jump");
    band.answer(1_050);

    assert_eq!(band.paid(), EACH);
}

/// Queues the wizard's jump, which the thread applies after the blows of the same turn.
fn ready_teleport(arena: &mut Arena, wizard: PlayerId, to: Cell) {
    let generation = season_skills();
    let key = SkillKey("teleport".into());
    let mut book = SkillBook::new(20, BTreeSet::from([key.clone()]));
    assert!(book.learn(&key, 0).is_some());
    let attributes = CombatAttributes {
        level: 10,
        energy: 88,
        max_mana: 40.0,
        ..knight()
    };
    let combat = PlayerCombat::entering(attributes, 110.0, 40.0)
        .of_class("dark_wizard")
        .with_skills(book, generation.clone())
        .with_experience(0);
    arena.sim.clients.get_mut(&wizard).expect("a client").combat = Some(combat);
    let kind = generation.get(&key.0).expect("the teleport skill");
    let SkillAction::Teleport { reach } = kind.action else {
        panic!("not a teleport");
    };
    let skill = Some(TeleportSkill::new(kind, reach));
    let queue = arena.sim.pending.entry(wizard).or_default();
    queue.push_back(Movement::Teleport(Jump { to, skill }));
}

/// The connection stops taking packets, as the network thread does at any instant.
pub(super) fn close_connection(arena: &Arena, player: PlayerId) {
    let Attachment::Online(connection) = &arena.sim.clients[&player].attachment else {
        panic!("not online");
    };
    connection.outbox.close();
}

/// The hero's lethal blow lands, `between` happens, and only then is the death confirmed.
fn confirm_after(band: &mut Band, between: impl FnOnce(&mut Arena)) {
    band.arena.turn(1_000);
    let hero = band.arena.hero;
    let world = &mut band.arena.sim.world;
    let aim = world.monster_at(hero, 1).expect("a monster");
    let strike = Strike {
        attacker: hero,
        level: 10,
        mode: ShareMode::Individual,
        damage: 1,
    };
    let mut facts = Vec::new();
    let struck = world.strike_monster(aim, strike, band.arena.sim.now, &mut facts);
    struck.expect("an applied blow");
    between(&mut band.arena);
    band.arena.sim.request_experience(kills_in(&facts).collect());
}

#[test]
fn a_connection_closing_between_the_blow_and_its_confirmation_keeps_the_part() {
    let mut band = Band::of(season_one(), &[KNIGHT, KNIGHT, KNIGHT]);
    let member = band.members[2];
    confirm_after(&mut band, |arena| close_connection(arena, member));
    // What the next turn does to a player with a reserved slot, which only a session can give.
    band.arena.sim.detach(member);

    band.answer(1_050);
    band.arena.turn(1_100);

    assert_eq!(band.paid(), EACH);
}

/// A rule whose parts differ from the total, so that a mix of the two shows.
fn parts_of_three(name: &str) -> MonsterExperienceRule {
    let body = "local shares = {}
         for index, member in ipairs(kill.party_members) do
             shares[index] = { recipient = member.recipient, base_experience = 3 }
         end
         return { shares = shares, party_total = 24 }";
    custom(name, body, &budget(4)).expect("a valid rule")
}

#[test]
fn deaths_resolved_out_of_order_keep_their_own_experience_and_zen_rates() {
    let rates = |experience, zen| KillRates::new(experience, 1.0, zen).expect("finite rates");
    let mut band = Band::of(parts_of_three("ordered-before"), &[KNIGHT, KNIGHT]);
    let mut initial = revision(1, 1.0, parts_of_three("ordered-first"));
    initial.rates = rates(1.5, 1.0);
    band.arena.sim.world.set_kill_rates(initial.rates);
    let mut candidate = revision(2, 1.0, parts_of_three("ordered-after"));
    candidate.rates = rates(5.0, 2_500.0);
    band.arena.kill(1, 1_000);
    band.arena.sim.publication = Some(Publication {
        base: 1,
        candidate: Arc::new(candidate),
        published: Published::new(initial),
        decision: Arc::default(),
        done: oneshot::channel().0,
    });
    band.arena.kill(2, 1_050);
    let first = band.worker.evaluate_next();
    let second = band.worker.evaluate_next();

    band.worker.answer(second);
    band.arena.turn(1_100);
    assert_eq!(band.paid(), [15, 15]);
    band.worker.answer(first);
    band.arena.turn(1_150);

    assert_eq!(band.paid(), [19, 19]);
    // The first death must be answered before its deadline, which is earlier than any Zen appears.
    band.wait_for_zen(1_000);
    assert_eq!(piles(&band.arena), [31]);

    band.wait_for_zen(1_050);
    assert_eq!(piles(&band.arena), [31, 60_007]);
}

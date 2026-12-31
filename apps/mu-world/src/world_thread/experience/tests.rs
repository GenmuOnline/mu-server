use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32, NonZeroU64, NonZeroUsize};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use game::items::{ItemInstance, ItemKey, OptionKind};
use game::skills::{SkillAction, SkillBook, SkillCatalog, SkillKey};
use game::{
    Arrival, AttackReachRules, AttackSpeedMode, AttackSpeedRules, Attribute, Cell, ClassKey, CombatAttributes,
    CountedHands, Dice, Direction, ExperienceWaiting, Fact, KillRates, LevelPoints, MapNumber, MapRules, MonsterKind,
    PlayerId, PointTier, ProgressionRules, ShareMode, Spawn, SpawnFacing, Strike, Terrain, WeaponReach, World,
};
use protocol::TextEncoding;
use tokio::sync::{mpsc, oneshot};

use super::{Experience, ExperienceStats, Step, kills_in};
use crate::characters::classes::Classes;
use crate::combat::PlayerCombat;
use crate::config::MonsterExperienceLimits;
use crate::dice::SystemDice;
use crate::luau_module::captured_warnings::capture;
use crate::monster_experience::tests::{custom, endless, season_one};
use crate::monster_experience::{Job, MonsterExperienceRule, Reply};
use crate::revision::{GameRevision, Published};
use crate::vault_fee::VaultFees;
use crate::world_thread::cast::{CastRequest, QueuedCast};
use crate::world_thread::movement::Movement;
use crate::world_thread::reload::Publication;
use crate::world_thread::teleport::{Jump, TeleportSkill};
use crate::world_thread::{
    Attachment, AttackRequest, AttackRules, Client, Features, LootDrop, LootGoods, Simulation, Swing, ToWorld,
    VisibleIndex, WorldHandle, WorldLimits, simulation, snapshot::SaveSnapshot,
};

mod bow_lists;
mod party;
mod zen;

const MAP: MapNumber = MapNumber(0);
const HERO: Cell = Cell { x: 100, y: 100 };
const OTHER_MAP: MapNumber = MapNumber(1);

/// Every raw draw is the lowest one.
struct Lowest;

impl Dice for Lowest {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        0
    }
}

/// One hero beside monsters that any blow of theirs kills.
struct Arena {
    sim: Simulation,
    handle: WorldHandle,
    hero: PlayerId,
}

/// The test plays the worker: nothing is evaluated until it takes a job and answers it.
struct Worker {
    jobs: mpsc::Receiver<Job>,
    replies: mpsc::UnboundedSender<Reply>,
}

impl Worker {
    fn evaluate_next(&mut self) -> Reply {
        self.jobs.try_recv().expect("a queued kill").evaluate(&mut Lowest)
    }

    fn answer(&self, reply: Reply) {
        assert!(self.replies.send(reply).is_ok(), "the world reads replies");
    }
}

fn budget(queue: usize) -> MonsterExperienceLimits {
    MonsterExperienceLimits {
        execution_milliseconds: NonZeroU64::new(5_000).expect("positive"),
        queue_capacity: NonZeroUsize::new(queue).expect("positive"),
        proposal_milliseconds: NonZeroU64::new(200).expect("positive"),
        ..MonsterExperienceLimits::default()
    }
}

fn fixed_rule(name: &str) -> MonsterExperienceRule {
    custom(
        name,
        "local member = kill.contributions[1]
         assert(member.level == 7 and member.class == classes.dark_knight, 'not the living hero')
         return { shares = { { recipient = member.recipient, base_experience = 24 } } }",
        &budget(1),
    )
    .expect("a valid rule")
}

/// The rules without which a world awaits no experience at all.
pub(super) fn await_experience(world: &mut World) {
    await_at_most(world, 1024);
}

fn await_at_most(world: &mut World, deaths: usize) {
    let waiting = ExperienceWaiting {
        capacity: NonZeroUsize::new(deaths).expect("positive"),
        wait: Duration::from_millis(200),
    };
    await_with(world, waiting);
}

fn await_with(world: &mut World, waiting: ExperienceWaiting) {
    let tier = PointTier {
        from_level: 2,
        points: 5,
    };
    let points = || LevelPoints::new(vec![tier]).expect("covers the first level");
    let rules = ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: ["dark_knight", "dark_wizard"]
            .map(|class| (ClassKey(class.into()), points()))
            .into(),
    };
    world.set_progression_rules(rules, waiting);
}

fn arena(experience: Experience) -> Arena {
    arena_of(experience, monster())
}

fn arena_of(experience: Experience, kind: MonsterKind) -> Arena {
    arena_as(experience, kind, "dark_knight")
}

fn arena_as(experience: Experience, kind: MonsterKind, class: &str) -> Arena {
    arena_spawning(experience, kind, class, &[four_of_them()])
}

/// Monsters are installed before the hero enters, which the world requires.
fn arena_spawning(experience: Experience, kind: MonsterKind, class: &str, spawns: &[Spawn]) -> Arena {
    let map = || MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(
        BTreeMap::from([(MAP, map()), (OTHER_MAP, map())]),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    let Ok(_) = world.set_monsters(
        &[kind, goblin()],
        spawns,
        &mut Lowest,
        crate::test_monsters::monster_limits(),
    ) else {
        panic!("invalid spawn");
    };
    let arrival = Arrival {
        name: "Hero".into(),
        class: ClassKey(class.into()),
        map: MAP,
        cell: HERO,
        facing: Direction::South,
    };
    await_experience(&mut world);
    let hero = world.enter(arrival, &mut Vec::new()).expect("the hero enters");
    let limits = WorldLimits {
        pending_messages_per_player: NonZeroUsize::MIN,
        messages_per_player_per_turn: NonZeroUsize::MIN,
        text_encoding: TextEncoding::Windows1252,
        trade_invite_duration: Duration::from_secs(30),
    };
    let dice = SystemDice::from_system().expect("dice");
    let features = Features {
        attacks: Some(attack_rules()),
        experience: Some(experience),
        ..Features::default()
    };
    let (handle, mut sim, _) = simulation(world, limits, dice, features);
    sim.clients.insert(hero, client());
    Arena { sim, handle, hero }
}

fn held(rule: MonsterExperienceRule, queue: usize) -> (Arena, Worker) {
    let (experience, jobs, replies) = Experience::new(Arc::new(rule), &budget(queue));
    (arena(experience), Worker { jobs, replies })
}

pub(super) fn client() -> Client {
    Client {
        name: "Hero".into(),
        index: VisibleIndex::Unmanaged(1),
        attachment: Attachment::Detached,
        equipment: crate::profile::EMPTY_APPEARANCE,
        combat: Some(PlayerCombat::entering(knight(), 110.0, 20.0).with_experience(0)),
        death: None,
        fallen: None,
        reputation_clock: Default::default(),
        concealed_aid: Default::default(),
    }
}

pub(super) fn knight() -> CombatAttributes {
    CombatAttributes {
        level: 7,
        right_hand: [40, 70],
        left_hand: [40, 70],
        counted_hands: CountedHands::Left,
        reach: WeaponReach::Hand,
        magic_damage: [1, 2],
        energy: 10,
        magic_rise: 0,
        attack_rating: 1_000,
        defense: 3,
        dodge: 6,
        attack_speed: 1,
        magic_speed: 1,
        attack_interval_speed: 1,
        critical_rate: 0,
        excellent_rate: 0,
        damage_reduction: 0,
        damage_reflect: 0,
        equipment_recovery: Default::default(),
        zen_bonus_percent: 0,
        damage_bonus: 0,
        ammunition_damage: None,
        resistances: [0; 4],
        substitutions: Default::default(),
        max_health: 110.0,
        max_mana: 20.0,
        max_ag: 25,
    }
}

pub(super) fn attack_rules() -> AttackRules {
    let tenths = |value| NonZeroU8::new(value).expect("a positive reach");
    let ms = Duration::from_millis;
    let speed = AttackSpeedRules::new(
        AttackSpeedMode::Observe,
        NonZeroU8::MIN,
        ms(800),
        Duration::ZERO,
        ms(200),
    );
    AttackRules {
        speed: speed.expect("valid rules"),
        reach: AttackReachRules {
            hand: tenths(18),
            spear: tenths(22),
            bow: tenths(60),
        },
        skills: Default::default(),
        area_skills: game::skills::AreaLimits {
            window: ms(8000),
            lists_per_cast: 5,
            targets_per_list: 5,
        },
    }
}

pub(super) fn monster() -> MonsterKind {
    MonsterKind {
        key: "bull_fighter".into(),
        number: 0,
        attribute: Attribute(2),
        level: 6,
        life: NonZeroU32::MIN,
        min_damage: 1,
        max_damage: 2,
        defense: 0,
        magic_defense: 0,
        accuracy: 1,
        evasion: 0,
        move_range: 0,
        attack_type: 0,
        attack_range: 1,
        view_range: 5,
        move_interval: Duration::from_millis(400),
        attack_interval: Duration::from_millis(1600),
        respawn: Duration::from_secs(600),
        item_rate: NonZeroU32::MIN,
        money_rate: NonZeroU32::MIN,
        max_item_level: 0,
        skill: 0,
        resistances: [0; 4],
    }
}

/// The kind an elf of these tests summons, never spawned on its own.
fn goblin() -> MonsterKind {
    MonsterKind {
        key: "goblin".into(),
        number: 26,
        ..monster()
    }
}

fn four_of_them() -> Spawn {
    Spawn {
        id: None,
        monster: "bull_fighter".into(),
        map: MAP,
        start: Cell { x: 101, y: 100 },
        end: Cell { x: 101, y: 100 },
        distance: 0,
        facing: SpawnFacing::from(0),
        count: NonZeroU16::MIN.saturating_add(3),
        life: None,
        respawn: None,
    }
}

impl Arena {
    fn turn(&mut self, milliseconds: u64) {
        let before = self.handle.turns();
        self.sim.handle(ToWorld::Time(Duration::from_millis(milliseconds)));
        assert_eq!(self.handle.turns(), before + 1, "the world keeps turning");
    }

    /// Kills the monster with this object number during the turn at this instant.
    fn kill(&mut self, target: u16, milliseconds: u64) {
        let request = AttackRequest {
            player: self.hero,
            player_index: 1,
            target,
            action: 0x78,
            facing: Direction::East,
            received: Instant::now(),
            aimed: None,
            weapon: game::WeaponReach::Hand,
            projectile: None,
            hold: None,
            emptied: None,
        };
        let swing = Swing::admit(&self.sim.world, &request);
        self.sim
            .pending
            .entry(self.hero)
            .or_default()
            .push_back(Movement::Attack(swing));
        self.turn(milliseconds);
        assert!(
            self.sim.world.monster_at(self.hero, target).is_none(),
            "monster {target} lives"
        );
    }

    fn stats(&self) -> ExperienceStats {
        self.handle.experience()
    }
}

fn counts(arena: &Arena) -> (u64, u64, u64) {
    let stats = arena.stats();
    (stats.proposals, stats.without_experience, stats.discarded)
}

#[test]
fn a_kill_is_offered_to_the_rule_with_the_hero_as_they_are_alive() {
    let (mut arena, mut worker) = held(fixed_rule("offered"), 1);

    arena.kill(1, 1_000);
    assert_eq!(arena.stats().queued, 1);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);

    assert_eq!(counts(&arena), (1, 0, 0));
    assert_eq!(arena.stats().queued, 0);
}

#[test]
fn a_kill_by_a_skill_is_offered_to_the_rule_too() {
    let (mut arena, _worker) = held(fixed_rule("cast"), 1);
    let generation = season_skills();
    let falling_slash = SkillKey("falling_slash".to_owned());
    let mut book = SkillBook::new(20, BTreeSet::from([falling_slash.clone()]));
    assert!(book.learn(&falling_slash, 0).is_some());
    let combat = PlayerCombat::entering(knight(), 110.0, 20.0)
        .of_class("dark_knight")
        .with_skills(book, generation.clone());
    arena
        .sim
        .clients
        .get_mut(&arena.hero)
        .expect("the hero's client")
        .combat = Some(combat);
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = generation;
    let request = CastRequest {
        player: arena.hero,
        player_index: 1,
        skill: Some(falling_slash.clone()),
        target: 1,
        received: Instant::now(),
    };
    let cast = QueuedCast::admit(&arena.sim.world, request);
    arena
        .sim
        .pending
        .entry(arena.hero)
        .or_default()
        .push_back(Movement::Cast(cast));

    arena.turn(1_000);

    assert!(arena.sim.world.monster_at(arena.hero, 1).is_none(), "the monster lives");
    assert_eq!(arena.stats().queued, 1);
}

fn season_skills() -> Arc<SkillCatalog> {
    let season = concat!(env!("CARGO_MANIFEST_DIR"), "/../../generations/season-1");
    let generation = content::load_for_database(Path::new(season), "repack-1.02i", None, None)
        .map(|server| server.generation)
        .expect("season 1");
    Arc::new(generation.skills().clone())
}

const LANDING: Cell = Cell { x: 100, y: 103 };

/// A wizard kills with Energy Ball and asks to teleport behind it, both served in one turn.
fn cast_then_teleport(mana: f32) -> (Arena, Worker) {
    let rule = custom(
        "cast-then-teleport",
        "local member = kill.contributions[1]
         assert(member.class == classes.dark_wizard, 'not the wizard')
         return { shares = { { recipient = member.recipient, base_experience = 24 } } }",
        &budget(1),
    )
    .expect("a valid rule");
    let (experience, jobs, replies) = Experience::new(Arc::new(rule), &budget(1));
    let mut arena = arena_as(experience, monster(), "dark_wizard");
    arena.sim.limits.messages_per_player_per_turn = NonZeroUsize::new(2).expect("positive");

    let generation = season_skills();
    let [energy_ball, teleport] = ["energy_ball", "teleport"].map(|key| SkillKey(key.to_owned()));
    let mut book = SkillBook::new(20, BTreeSet::from([energy_ball.clone(), teleport.clone()]));
    assert!(book.learn(&energy_ball, 0).is_some());
    assert!(book.learn(&teleport, 0).is_some());
    let attributes = CombatAttributes {
        energy: 88,
        max_mana: 40.0,
        ..knight()
    };
    let combat = PlayerCombat::entering(attributes, 110.0, mana)
        .of_class("dark_wizard")
        .with_skills(book, generation.clone())
        .with_experience(0);
    let client = arena.sim.clients.get_mut(&arena.hero).expect("the hero's client");
    client.combat = Some(combat);

    let kind = generation.get(&teleport.0).expect("the teleport skill");
    let SkillAction::Teleport { reach } = kind.action else {
        panic!("not a teleport");
    };
    let jump = Jump {
        to: LANDING,
        skill: Some(TeleportSkill::new(kind, reach)),
    };
    arena.sim.attacks.rules.as_mut().expect("attack rules").skills = generation;
    let request = CastRequest {
        player: arena.hero,
        player_index: 1,
        skill: Some(energy_ball),
        target: 1,
        received: Instant::now(),
    };
    let cast = QueuedCast::admit(&arena.sim.world, request);
    let queue = arena.sim.pending.entry(arena.hero).or_default();
    queue.extend([Movement::Cast(cast), Movement::Teleport(jump)]);
    arena.turn(1_000);

    assert!(arena.sim.world.monster_at(arena.hero, 1).is_none(), "the monster lives");
    (arena, Worker { jobs, replies })
}

/// Leaves while the kill is still owed and returns the one state the exit saves.
fn leave_once_paid(arena: &mut Arena, worker: &mut Worker) -> SaveSnapshot {
    let reply = worker.evaluate_next();
    assert!(worker.jobs.try_recv().is_err(), "the kill is offered once");
    let mut snapshot = leave(arena);
    assert!(snapshot.try_recv().is_err(), "the proposal is still awaited");
    worker.answer(reply);
    arena.turn(1_100);
    assert_eq!(counts(arena), (1, 0, 0));
    snapshot.try_recv().expect("the final state")
}

#[test]
fn a_cast_leaves_too_little_mana_for_the_teleport_behind_it() {
    let (mut arena, mut worker) = cast_then_teleport(30.0);

    let saved = leave_once_paid(&mut arena, &mut worker);

    let condition = saved.condition.expect("a condition");
    assert_eq!((condition.mana, condition.experience), (29.0, Some(24)));
    assert_eq!(saved.position.cell, HERO);
}

#[test]
fn a_teleport_behind_a_cast_takes_exactly_the_mana_the_cast_left() {
    let (mut arena, mut worker) = cast_then_teleport(31.0);

    let saved = leave_once_paid(&mut arena, &mut worker);

    let condition = saved.condition.expect("a condition");
    assert_eq!((condition.mana, condition.experience), (0.0, Some(24)));
    assert_eq!(saved.position.cell, LANDING);
}

#[test]
fn a_full_queue_closes_one_kill() {
    let (mut arena, mut worker) = held(fixed_rule("full"), 1);

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);
    arena.turn(1_100);
    assert_eq!(counts(&arena), (0, 1, 0));

    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_150);
    assert_eq!(counts(&arena), (1, 1, 0));
}

#[test]
fn a_failed_rule_closes_one_kill() {
    let rule = custom("failing", "error('broken rule')", &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);
    arena.turn(1_500);

    assert_eq!(counts(&arena), (0, 1, 0));
}

#[test]
fn a_rejected_value_closes_one_kill() {
    let body = "return { shares = { { recipient = 1, base_experience = -1 } } }";
    let rule = custom("negative", body, &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);

    assert_eq!(counts(&arena), (0, 1, 0));
}

fn steps(arena: &Arena) -> Vec<Step> {
    let experience = arena.sim.experience.as_ref().expect("experience");
    experience.trace.iter().map(|&(_, _, step)| step).collect()
}

#[test]
fn the_trace_names_how_each_kill_ended() {
    let (mut arena, mut worker) = held(fixed_rule("trace"), 1);

    arena.kill(1, 1_000);
    arena.kill(2, 1_010);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);
    arena.kill(3, 1_060);
    arena.turn(1_300);

    let ended = [Step::Sent, Step::QueueFull, Step::Accepted, Step::Sent, Step::Expired];
    assert_eq!(steps(&arena), ended);
}

#[test]
fn a_rule_that_fails_in_time_is_not_read_as_an_expiry() {
    let rule = custom("trace-failing", "error('broken rule')", &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);

    assert_eq!(steps(&arena), [Step::Sent, Step::Failed]);
}

#[test]
fn each_kill_without_experience_leaves_one_warning_with_its_reason() {
    let (warnings, _guard) = capture("mu_world::world_thread::experience");
    let (mut arena, _worker) = held(fixed_rule("warnings"), 1);

    arena.kill(1, 1_000);
    arena.kill(2, 1_010);
    arena.turn(1_300);
    arena.turn(1_500);

    let lines = warnings.lock().expect("the captured warnings").clone();
    let reasons = ["the experience queue is full", "no proposal before the deadline"];
    assert_two_kills_warned(&lines, reasons);
}

#[test]
fn a_failed_rule_and_a_stopped_worker_leave_one_warning_each() {
    let (warnings, _guard) = capture("mu_world::world_thread::experience");
    let rule = custom("warnings-failing", "error('broken rule')", &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);
    drop(worker);
    arena.kill(2, 1_060);
    arena.turn(1_500);

    let lines = warnings.lock().expect("the captured warnings").clone();
    assert_two_kills_warned(&lines, ["broken rule", "the experience worker stopped"]);
}

/// One warning for each of two different kills, in order, each naming its reason.
fn assert_two_kills_warned(lines: &[String], reasons: [&str; 2]) {
    assert_eq!(lines.len(), 2, "{lines:?}");
    for (line, reason) in lines.iter().zip(reasons) {
        assert!(line.contains("kill=KillId"), "{line}");
        assert!(line.contains("reason="), "{line}");
        assert!(line.contains(reason), "{line}");
    }
    let identity = |line: &String| {
        line.split(' ')
            .find(|field| field.starts_with("kill="))
            .map(str::to_owned)
    };
    assert_ne!(identity(&lines[0]), identity(&lines[1]));
}

#[test]
fn a_rule_that_runs_out_of_time_closes_one_kill() {
    let (mut arena, mut worker) = held(endless("slow"), 1);

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    let failure = reply.outcome.as_ref().expect_err("no proposal").to_string();
    assert!(
        failure.contains("call: runtime error: time limit exceeded"),
        "{failure}"
    );
    worker.answer(reply);
    arena.turn(1_050);
    arena.turn(1_250);

    assert_eq!(steps(&arena), [Step::Sent, Step::Failed]);
    assert_eq!(counts(&arena), (0, 1, 0));
}

#[test]
fn a_stopped_worker_closes_each_kill_at_once() {
    let (mut arena, worker) = held(fixed_rule("stopped"), 1);
    drop(worker);

    arena.kill(1, 1_000);

    assert_eq!(counts(&arena), (0, 1, 0));
}

#[test]
fn a_worker_lost_with_the_kill_leaves_it_to_the_deadline() {
    let (mut arena, mut worker) = held(fixed_rule("lost"), 1);
    arena.kill(1, 1_000);
    drop(worker.jobs.try_recv().expect("a queued kill"));

    arena.turn(1_199);
    assert_eq!(counts(&arena), (0, 0, 0));
    arena.turn(1_200);
    arena.turn(1_300);

    assert_eq!(counts(&arena), (0, 1, 0));
}

/// Its first roll ends the worker's thread, as any fault inside the worker would.
struct Breaks;

impl Dice for Breaks {
    fn roll(&mut self, _sides: NonZeroU32) -> u32 {
        panic!("the die broke");
    }
}

#[test]
fn a_worker_that_died_on_a_kill_closes_the_next_one_at_once_and_leaves_that_one_to_the_deadline() {
    let rolling = "local member = kill.contributions[1]
         local roll = kill:roll_for(member.recipient)
         return { shares = { { recipient = member.recipient, base_experience = 24 } } }";
    let rule = custom("rolling", rolling, &budget(4)).expect("registers");
    let experience = Experience::start(Arc::new(rule), &budget(4), Box::new(Breaks)).expect("a worker");
    let mut arena = arena(experience);

    arena.kill(1, 1_000);
    let patience = Instant::now() + Duration::from_secs(20);
    while !arena.sim.experience.as_ref().expect("experience").jobs.is_closed() {
        assert!(Instant::now() < patience, "the worker never stopped");
        std::thread::sleep(Duration::from_millis(10));
    }
    arena.kill(2, 1_050);
    assert_eq!(counts(&arena), (0, 1, 0));
    assert_eq!(steps(&arena), [Step::Sent, Step::WorkerStopped]);

    arena.turn(1_200);
    arena.turn(1_250);
    assert_eq!(counts(&arena), (0, 2, 0));
    assert_eq!(steps(&arena), [Step::Sent, Step::WorkerStopped, Step::Expired]);
}

#[test]
fn the_deadline_wins_over_replies_in_the_same_turn() {
    let (mut arena, mut worker) = held(fixed_rule("late"), 1);
    arena.kill(1, 1_000);
    let job = worker.jobs.try_recv().expect("a queued kill");
    arena.turn(1_199);
    assert_eq!(counts(&arena), (0, 0, 0));

    worker.answer(job.evaluate(&mut Lowest));
    arena.turn(1_200);
    assert_eq!(counts(&arena), (0, 1, 1));
    worker.answer(job.evaluate(&mut Lowest));
    arena.turn(1_250);

    assert_eq!(counts(&arena), (0, 1, 1));
}

#[test]
fn a_reply_that_reaches_the_world_after_its_deadline_counts_one_expiry() {
    let (mut arena, mut worker) = held(fixed_rule("accepted-late"), 1);
    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();

    let mut facts = Vec::new();
    let Simulation { experience, world, .. } = &mut arena.sim;
    let experience = experience.as_mut().expect("experience");
    let _ = experience.accept(reply, world, Duration::from_millis(1_200), &mut facts);

    assert_eq!(
        (experience.stats.proposals, experience.stats.without_experience),
        (1, 1)
    );
    let expired = facts.iter().filter(|fact| matches!(fact, Fact::ExperienceExpired(_)));
    assert_eq!(expired.count(), 1);
}

fn paying(name: &str, experience: u32) -> MonsterExperienceRule {
    let body = format!(
        "local member = kill.contributions[1]
         return {{ shares = {{ {{ recipient = member.recipient, base_experience = {experience} }} }} }}"
    );
    custom(name, &body, &budget(1)).expect("a valid rule")
}

#[test]
fn a_publication_keeps_the_rule_and_rates_of_the_deaths_before_it() {
    let (mut arena, mut worker) = held(paying("before", 24), 2);
    let published = Published::new(revision(1, 1.0, paying("first", 24)));
    arena.kill(1, 1_000);

    arena.sim.publication = Some(Publication {
        base: 1,
        candidate: Arc::new(revision(2, 2.0, paying("after", 30))),
        published: Arc::clone(&published),
        decision: Arc::default(),
        done: oneshot::channel().0,
    });
    arena.kill(2, 1_050);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_100);
    assert_eq!(experience_of(&arena, arena.hero), Some(24));

    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_150);
    assert_eq!(experience_of(&arena, arena.hero), Some(24 + 60));
}

/// A kris on the floor since the world started, with the periods of equipment.
fn kris_of(arena: &mut Arena, owner: PlayerId) -> u16 {
    let instance = ItemInstance {
        definition: ItemKey("kris".to_owned()),
        level: 0,
        durability: 20,
        options: [(OptionKind::Luck, 1)].into(),
    };
    let drop = LootDrop {
        map: MAP,
        cell: Cell { x: 100, y: 101 },
        owner: Some(owner),
        access: content::LootAccess::Group,
        priority: Duration::from_secs(30),
        lifetime: Duration::from_secs(60),
        goods: LootGoods::Item {
            instance,
            bytes: [0, 4, 20, 0, 0, 0, 0],
        },
    };
    arena.sim.place_loot(drop).expect("room for the kris").key
}

fn may_reserve(arena: &mut Arena, player: PlayerId, key: u16) -> bool {
    let world = &mut arena.sim.world;
    world
        .reserve_ground_pickup(player, key, arena.sim.now, arena.sim.parties.as_ref())
        .is_some()
}

#[test]
fn a_death_in_the_publication_turn_pays_the_new_rate_and_loot_keeps_its_priority() {
    let (mut arena, mut worker) = held(paying("priority-before", 3), 1);
    let initial = revision(1, 1.5, paying("priority-first", 3));
    arena.sim.world.set_kill_rates(initial.rates);
    let other = join(&mut arena);
    let hero = arena.hero;
    let kris = kris_of(&mut arena, hero);

    arena.sim.publication = Some(Publication {
        base: 1,
        candidate: Arc::new(revision(2, 5.0, paying("priority-after", 3))),
        published: Published::new(initial),
        decision: Arc::default(),
        done: oneshot::channel().0,
    });
    arena.kill(1, 25_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(25_050);

    assert_eq!(experience_of(&arena, hero), Some(15));
    assert!(!may_reserve(&mut arena, other, kris));
    arena.turn(30_000);
    assert!(may_reserve(&mut arena, other, kris));
}

#[test]
fn a_death_awaiting_its_experience_keeps_the_points_table_it_died_under() {
    let body = "local member = kill.contributions[1]
         return { shares = { { recipient = member.recipient, base_experience = 100000 } } }";
    let rule = |name| custom(name, body, &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule("points-before"), 2);
    let published = Published::new(revision(1, 1.0, rule("points-first")));
    let mut candidate = revision(2, 1.0, rule("points-after"));
    let nine = PointTier {
        from_level: 2,
        points: 9,
    };
    let points = LevelPoints::new(vec![nine]).expect("covers the first level");
    candidate.progression = Some(ProgressionRules {
        maximum_level: 400,
        maximum_stat_value: 64_000,
        stat_points: BTreeMap::from([(ClassKey("dark_knight".into()), points)]),
    });
    arena.kill(1, 1_000);

    arena.sim.publication = Some(Publication {
        base: 1,
        candidate: Arc::new(candidate),
        published,
        decision: Arc::default(),
        done: oneshot::channel().0,
    });
    arena.kill(2, 1_050);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_100);
    assert_eq!(level_and_points(&arena), (8, 5));

    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_150);
    assert_eq!(level_and_points(&arena), (9, 5 + 9));
}

fn level_and_points(arena: &Arena) -> (u16, u16) {
    let progress = arena.sim.world.progress(arena.hero).expect("progress");
    (progress.level, progress.unspent_stat_points)
}

fn revision(number: u64, rate: f64, rule: MonsterExperienceRule) -> GameRevision {
    GameRevision {
        number,
        rates: KillRates::new(rate, 1.0, 1.0).expect("finite rates"),
        sources: Vec::new(),
        classes: Classes::from(&[][..]),
        moves: None,
        vault_fees: VaultFees::Default,
        experience: Arc::new(rule),
        progression: None,
    }
}

#[test]
fn a_reply_before_the_deadline_is_accepted_once() {
    let (mut arena, mut worker) = held(fixed_rule("in-time"), 1);
    arena.kill(1, 1_000);
    let job = worker.jobs.try_recv().expect("a queued kill");

    worker.answer(job.evaluate(&mut Lowest));
    arena.turn(1_199);
    worker.answer(job.evaluate(&mut Lowest));
    worker.answer(job.evaluate(&mut Lowest));
    arena.turn(1_250);

    assert_eq!(counts(&arena), (1, 0, 1));
}

#[test]
fn a_rule_that_never_ends_does_not_lengthen_the_turn() {
    let patient = MonsterExperienceLimits {
        execution_milliseconds: NonZeroU64::new(2_000).expect("positive"),
        ..budget(4)
    };
    let rule = custom("endless-worker", "while true do end", &patient).expect("registers");
    let experience = Experience::start(Arc::new(rule), &patient, Box::new(Lowest)).expect("a worker");
    let mut arena = arena(experience);

    let started = Instant::now();
    arena.kill(1, 1_000);
    arena.kill(2, 1_050);
    arena.turn(1_250);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "turns took {:?}",
        started.elapsed()
    );
    assert_eq!(counts(&arena), (0, 2, 0));

    turn_until(&mut arena, |stats| stats.discarded == 2);
}

#[test]
fn the_worker_answers_the_rule_of_the_repository() {
    let experience = Experience::start(Arc::new(season_one()), &budget(4), Box::new(Lowest)).expect("a worker");
    let mut arena = arena(experience);

    arena.kill(1, 1_000);
    turn_until(&mut arena, |stats| stats.proposals == 1);

    assert_eq!(counts(&arena), (1, 0, 0));
}

#[test]
fn an_accepted_proposal_adds_to_the_experience_of_the_character() {
    let (mut arena, mut worker) = held(fixed_rule("paid"), 1);
    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();

    worker.answer(reply);
    arena.turn(1_100);

    let combat = arena.sim.clients[&arena.hero].combat.as_ref().expect("combat");
    assert_eq!(combat.experience(), Some(24));
}

/// Asks for the state an exit writes, without waiting for the answer.
fn leave(arena: &mut Arena) -> oneshot::Receiver<SaveSnapshot> {
    let (reply, snapshot) = oneshot::channel();
    arena.sim.handle(ToWorld::Snapshot {
        player: arena.hero,
        exiting: true,
        reply,
    });
    snapshot
}

fn saved_experience(snapshot: &mut oneshot::Receiver<SaveSnapshot>) -> Option<u64> {
    let snapshot = snapshot.try_recv().expect("the final state");
    snapshot.condition.expect("a condition").experience
}

#[test]
fn an_exit_saves_the_experience_of_a_death_confirmed_before_it() {
    let (mut arena, mut worker) = held(fixed_rule("leaving"), 1);
    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();

    let mut snapshot = leave(&mut arena);
    assert!(snapshot.try_recv().is_err(), "the proposal is still awaited");
    worker.answer(reply);
    arena.turn(1_100);

    assert_eq!(saved_experience(&mut snapshot), Some(24));
}

#[test]
fn an_exit_waits_for_a_proposal_no_longer_than_its_deadline() {
    let (mut arena, _worker) = held(fixed_rule("leaving-late"), 1);
    arena.kill(1, 1_000);

    let mut snapshot = leave(&mut arena);
    arena.turn(1_199);
    assert!(snapshot.try_recv().is_err(), "the deadline has not passed");
    arena.turn(1_200);

    assert_eq!(saved_experience(&mut snapshot), Some(0));
    assert_eq!(counts(&arena), (0, 1, 0));
}

const TOUGH_LIFE: u32 = 10;

/// A second knight on the same cell as the hero.
fn join(arena: &mut Arena) -> PlayerId {
    let arrival = Arrival {
        name: "Friend".into(),
        class: ClassKey("dark_knight".into()),
        map: MAP,
        cell: HERO,
        facing: Direction::South,
    };
    let friend = arena
        .sim
        .world
        .enter(arrival, &mut Vec::new())
        .expect("the friend enters");
    let mut other = client();
    other.index = VisibleIndex::Unmanaged(2);
    arena.sim.clients.insert(friend, other);
    friend
}

/// Takes life from a tough monster and offers the rule the death, if this blow was one.
fn hit(arena: &mut Arena, attacker: PlayerId, target: u16, damage: u32) {
    let aim = arena.sim.world.monster_at(attacker, target).expect("a monster");
    let strike = Strike {
        attacker,
        level: 7,
        mode: ShareMode::Individual,
        damage,
    };
    let mut facts = Vec::new();
    let struck = arena.sim.world.strike_monster(aim, strike, arena.sim.now, &mut facts);
    struck.expect("an applied blow");
    arena.sim.request_experience(kills_in(&facts).collect());
}

fn experience_of(arena: &Arena, player: PlayerId) -> Option<u64> {
    arena.sim.clients[&player].combat.as_ref().expect("combat").experience()
}

#[test]
fn a_death_after_an_exit_began_pays_the_one_who_stayed_and_does_not_delay_it() {
    let (experience, jobs, replies) = Experience::new(Arc::new(fixed_rule("after-leaving")), &budget(4));
    let mut worker = Worker { jobs, replies };
    let tough = MonsterKind {
        life: NonZeroU32::new(TOUGH_LIFE).expect("positive"),
        ..monster()
    };
    let mut arena = arena_of(experience, tough);
    let (leaver, stayer) = (arena.hero, join(&mut arena));
    arena.turn(1_000);
    hit(&mut arena, leaver, 2, 1);
    hit(&mut arena, leaver, 3, 1);
    hit(&mut arena, leaver, 1, TOUGH_LIFE);
    let owed = worker.evaluate_next();

    let mut snapshot = leave(&mut arena);
    hit(&mut arena, stayer, 2, TOUGH_LIFE);
    let during_the_wait = worker.evaluate_next();
    worker.answer(owed);
    arena.turn(1_100);

    assert_eq!(saved_experience(&mut snapshot), Some(24));
    hit(&mut arena, stayer, 3, TOUGH_LIFE);
    worker.answer(during_the_wait);
    let during_the_save = worker.evaluate_next();
    worker.answer(during_the_save);
    arena.turn(1_150);
    assert_eq!(experience_of(&arena, leaver), Some(24));
    assert_eq!(experience_of(&arena, stayer), Some(48));
    assert_eq!(counts(&arena), (3, 0, 0));
}

#[test]
fn a_reflected_kill_after_exit_begins_does_not_recover_life_while_the_snapshot_waits() {
    let (mut arena, mut worker) = held(fixed_rule("reflected-while-leaving"), 2);
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let generation = content::load_for_world(&folder, "repack-1.02i", None, None)
        .expect("Season 1")
        .generation;
    let rules = generation.game_rules().recovery.clone().expect("recovery rules");
    let monsters = generation.game_rules().monsters;
    let kill_delay = rules.kill_delay;
    let tick = Duration::from_millis(1);
    let wait = kill_delay + monsters.reflect_delay + Duration::from_millis(200);
    await_with(
        &mut arena.sim.world,
        ExperienceWaiting {
            capacity: NonZeroUsize::MIN.saturating_add(1),
            wait,
        },
    );
    let mut combat = PlayerCombat::entering(knight(), 40.0, 20.0)
        .with_experience(0)
        .recovering(Arc::new(rules), &knight(), true);
    combat.start_clock(arena.sim.now);
    arena.sim.clients.get_mut(&arena.hero).unwrap().combat = Some(combat);
    arena.kill(1, 1_000);
    let owed = worker.evaluate_next();
    let sim = &mut arena.sim;
    sim.world.set_monster_rules(monsters);
    let monster = sim
        .world
        .monster_sightings(arena.hero)
        .into_iter()
        .find(|seen| seen.index == 2)
        .unwrap()
        .monster;
    let strike = Strike {
        attacker: arena.hero,
        level: 7,
        mode: ShareMode::Individual,
        damage: 1,
    };
    sim.world.queue_monster_reflection(monster, strike, sim.now);
    let reflection_due = sim.now + monsters.reflect_delay + tick;
    let recovery_due = reflection_due + kill_delay + tick;

    assert!(arena.sim.stop_for_exit(arena.hero).is_some());
    arena.sim.turn(reflection_due);
    assert!(
        arena.sim.world.monster_at(arena.hero, 2).is_none(),
        "the reflection killed the monster"
    );
    arena.sim.turn(recovery_due);
    let mut snapshot = leave(&mut arena);
    assert!(snapshot.try_recv().is_err(), "the earlier kill still owes experience");
    worker.answer(owed);
    arena.sim.turn(recovery_due + tick);

    let condition = snapshot.try_recv().expect("the final snapshot").condition.unwrap();
    assert_eq!(
        (condition.health, condition.mana, condition.experience),
        (40.0, 20.0, Some(24))
    );
}

#[test]
fn a_level_reached_without_worn_gear_is_kept_by_the_world() {
    let body = "local member = kill.contributions[1]
         return { shares = { { recipient = member.recipient, base_experience = 100000 } } }";
    let rule = custom("without-gear", body, &budget(1)).expect("registers");
    let (mut arena, mut worker) = held(rule, 1);
    assert!(arena.sim.gear.is_empty(), "the arena tracks no gear");

    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_050);

    let progress = arena.sim.world.progress(arena.hero).expect("progress");
    assert_eq!((progress.level, progress.unspent_stat_points), (8, 5));
}

#[test]
fn the_share_of_one_who_left_the_world_is_discarded_and_counted() {
    let (mut arena, mut worker) = held(fixed_rule("departed"), 1);
    arena.kill(1, 1_000);
    let reply = worker.evaluate_next();

    arena.sim.leave(arena.hero);
    worker.answer(reply);
    arena.turn(1_100);

    assert_eq!(arena.stats().left, 1);
    assert_eq!(counts(&arena), (1, 0, 0));
}

#[test]
fn a_death_beyond_those_awaited_is_counted_and_not_offered() {
    let (mut arena, mut worker) = held(fixed_rule("crowded"), 4);
    await_at_most(&mut arena.sim.world, 1);

    arena.kill(1, 1_000);
    arena.kill(2, 1_050);

    assert_eq!(counts(&arena), (0, 1, 0));
    assert_eq!(arena.stats().queued, 1);
    let reply = worker.evaluate_next();
    worker.answer(reply);
    arena.turn(1_100);
    assert_eq!(counts(&arena), (1, 1, 0));
}

/// Turns without moving the clock until the worker has been heard.
fn turn_until(arena: &mut Arena, done: impl Fn(ExperienceStats) -> bool) {
    let patience = Instant::now() + Duration::from_secs(20);
    while !done(arena.stats()) {
        assert!(
            Instant::now() < patience,
            "the worker was not heard: {:?}",
            arena.stats()
        );
        std::thread::sleep(Duration::from_millis(10));
        arena.turn(1_100);
    }
}

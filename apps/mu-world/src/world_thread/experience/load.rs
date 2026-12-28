//! A minute of 1,500 deaths a second, by hand: `cargo test --release --lib -- --ignored --exact <test> --nocapture`.

use std::collections::BTreeMap;
use std::num::{NonZeroU16, NonZeroUsize};
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use game::{
    Arrival, Cell, ClassKey, Direction, Fact, Kill, KillId, LifecycleRules, MapNumber, MapRules, MonsterKind, PlayerId,
    ShareMode, Spawn, SpawnFacing, Strike, Terrain, World,
};
use protocol::TextEncoding;
use tokio::sync::mpsc;

use super::tests::{attack_rules, client, monster};
use super::{Experience, ExperienceStats, Step};
use crate::config::MonsterExperienceLimits;
use crate::dice::SystemDice;
use crate::monster_experience::{ExperienceRequest, Job, MonsterExperienceRule, Reply};
use crate::world_thread::{Features, Simulation, WorldHandle, WorldLimits, simulation};

const TURNS: u32 = 1_200;
const PER_TURN: usize = 75;
const CADENCE: Duration = Duration::from_millis(50);
/// Enough alive monsters for every turn while the dead ones wait to be born again.
const MONSTERS: u16 = 4_000;
const LIFE: u32 = 120;
const HERO: Cell = Cell { x: 100, y: 100 };

#[derive(Clone, Copy, Debug)]
enum Mode {
    Without,
    Worker,
    Inline,
}

/// What the instrumented worker saw of one job.
struct Timing {
    kill: KillId,
    started: Instant,
    evaluation: Duration,
}

#[derive(Default)]
struct Samples {
    turn: Vec<Duration>,
    evaluation: Vec<Duration>,
    /// From a successful send to the start of its evaluation.
    wait: Vec<Duration>,
    /// From a successful send to the turn which accepted the reply.
    accept: Vec<Duration>,
    ends: BTreeMap<&'static str, usize>,
    kills: usize,
    max_pending: usize,
    max_queued: usize,
    /// Inline only: evaluations which returned a valid proposal, whatever time they took.
    valid_inline: usize,
}

struct Load {
    sim: Simulation,
    _handle: WorldHandle,
    heroes: Vec<PlayerId>,
    inline: Option<(Arc<MonsterExperienceRule>, SystemDice)>,
    timings: Option<std::sync::mpsc::Receiver<Timing>>,
    samples: Samples,
    /// Object number to try next; the screen of a player shows too few to choose from.
    cursor: u16,
}

fn season_one() -> Arc<MonsterExperienceRule> {
    let generation = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../generations/season-1");
    let classes = [
        "dark_wizard",
        "dark_knight",
        "fairy_elf",
        "magic_gladiator",
        "dark_lord",
    ];
    let budget = MonsterExperienceLimits::default();
    let rule = MonsterExperienceRule::load(&generation, &budget, classes.map(String::from).into());
    Arc::new(rule.expect("the rule of the repository"))
}

/// The worker of production with a clock around each evaluation.
fn timed_worker(
    mut jobs: mpsc::Receiver<Job>,
    replies: mpsc::UnboundedSender<Reply>,
) -> std::sync::mpsc::Receiver<Timing> {
    let (report, timings) = std::sync::mpsc::channel();
    let mut dice = SystemDice::from_system().expect("dice");
    thread::spawn(move || {
        while let Some(job) = jobs.blocking_recv() {
            let started = Instant::now();
            let reply = job.evaluate(&mut dice);
            let timing = Timing {
                kill: reply.ticket.kill,
                started,
                evaluation: started.elapsed(),
            };
            if report.send(timing).is_err() || replies.send(reply).is_err() {
                break;
            }
        }
    });
    timings
}

fn crowded_world(heroes: usize) -> (World, Vec<PlayerId>) {
    let map = MapRules {
        terrain: Terrain::new(Box::new([0; 65_536])),
        view_cells: 15,
        step: Duration::from_millis(10),
        start_tolerance_cells: 3,
        longest_path_steps: 14,
    };
    let mut world = World::new(
        BTreeMap::from([(MapNumber(0), map)]),
        crate::test_monsters::HIT_RULES,
        crate::test_monsters::engagement_rules(),
    );
    // The default rebirth takes three seconds, more than this rate leaves alive.
    world.set_lifecycle_rules(LifecycleRules {
        state_pulse: Duration::from_millis(100),
        respawn_grace: Duration::ZERO,
        ..LifecycleRules::default()
    });
    let kind = MonsterKind {
        life: std::num::NonZeroU32::new(LIFE).expect("positive"),
        view_range: 0,
        respawn: Duration::from_millis(500),
        ..monster()
    };
    let spawn = Spawn {
        id: None,
        monster: kind.key.clone(),
        map: MapNumber(0),
        start: Cell { x: 106, y: 95 },
        end: Cell { x: 110, y: 105 },
        distance: 0,
        facing: SpawnFacing::from(254),
        count: NonZeroU16::new(MONSTERS).expect("positive"),
        life: None,
        respawn: None,
    };
    super::tests::await_experience(&mut world);
    let mut dice = SystemDice::from_system().expect("dice");
    assert!(
        world
            .set_monsters(&[kind], &[spawn], &mut dice, crate::test_monsters::monster_limits())
            .is_ok(),
        "spawn"
    );
    let players = (0..heroes)
        .map(|_| {
            let arrival = Arrival {
                name: "Hero".into(),
                class: ClassKey("dark_knight".into()),
                map: MapNumber(0),
                cell: HERO,
                facing: Direction::South,
            };
            world.enter(arrival, &mut Vec::new()).expect("a hero enters")
        })
        .collect();
    (world, players)
}

fn load(mode: Mode, contributors: usize) -> Load {
    let budget = MonsterExperienceLimits::default();
    let (mut experience, mut inline, mut timings) = (None, None, None);
    match mode {
        Mode::Without => {}
        Mode::Worker => {
            let (world_side, jobs, replies) = Experience::new(season_one(), &budget);
            timings = Some(timed_worker(jobs, replies));
            experience = Some(world_side);
        }
        Mode::Inline => inline = Some((season_one(), SystemDice::from_system().expect("dice"))),
    }
    let (world, heroes) = crowded_world(contributors);
    let limits = WorldLimits {
        pending_messages_per_player: NonZeroUsize::MIN,
        messages_per_player_per_turn: NonZeroUsize::MIN,
        text_encoding: TextEncoding::Windows1252,
        trade_invite_duration: Duration::from_secs(30),
    };
    let features = Features {
        attacks: Some(attack_rules()),
        experience,
        ..Features::default()
    };
    let dice = SystemDice::from_system().expect("dice");
    let (handle, mut sim, _) = simulation(world, limits, dice, features);
    for &hero in &heroes {
        sim.clients.insert(hero, client());
    }
    Load {
        sim,
        _handle: handle,
        heroes,
        inline,
        timings,
        samples: Samples::default(),
        cursor: 0,
    }
}

impl Load {
    /// Every hero hits each monster once; the last blow kills it. Untimed: it stands for the attacks.
    fn slay(&mut self, count: usize) -> Vec<Kill> {
        let mut facts = Vec::new();
        let damage = LIFE / u32::try_from(self.heroes.len()).expect("few heroes");
        let mut slain = 0;
        for _ in 0..MONSTERS {
            if slain == count {
                break;
            }
            self.cursor = self.cursor % MONSTERS + 1;
            if self.strike(self.cursor, damage, &mut facts) {
                slain += 1;
            }
        }
        assert_eq!(slain, count, "not enough monsters alive");
        // A death taken in outside the turn can be what finds an older one overdue.
        self.sim.count_expired_experience(&facts);
        facts
            .into_iter()
            .filter_map(|fact| match fact {
                Fact::MonsterKilled(kill) => Some(kill),
                _ => None,
            })
            .collect()
    }

    fn strike(&mut self, index: u16, damage: u32, facts: &mut Vec<Fact>) -> bool {
        for &attacker in &self.heroes {
            let Some(target) = self.sim.world.monster_at(attacker, index) else {
                return false;
            };
            let strike = Strike {
                attacker,
                level: 7,
                mode: ShareMode::Individual,
                damage,
            };
            // Only the first blow can find it already dead.
            if self
                .sim
                .world
                .strike_monster(target, strike, self.sim.now, facts)
                .is_err()
            {
                return false;
            }
        }
        true
    }

    fn pending(&self) -> usize {
        let experience = self.sim.experience.as_ref();
        experience.map_or(0, |experience| experience.pending.len())
    }

    fn stats(&self) -> ExperienceStats {
        self.sim.experience.as_ref().map(Experience::stats).unwrap_or_default()
    }

    /// One turn of the world with `count` deaths confirmed in it, settled and offered by the turn itself.
    fn turn(&mut self, now: Duration, count: usize) {
        self.sim.now = self.sim.now.max(now);
        let mut kills = self.slay(count);
        self.samples.kills += kills.len();
        if let Some(experience) = &mut self.sim.experience {
            experience.injected.append(&mut kills);
        }
        let started = Instant::now();
        self.sim.turn(now);
        // Without a worker the deaths are handled outside the turn and their cost is added to it.
        self.confirm(kills);
        let cost = started.elapsed();
        self.samples.max_pending = self.samples.max_pending.max(self.pending());
        self.samples.max_queued = self.samples.max_queued.max(self.stats().queued);
        if count > 0 {
            self.samples.turn.push(cost);
        }
    }

    fn confirm(&mut self, kills: Vec<Kill>) {
        if self.inline.is_none() {
            self.sim.request_experience(kills);
            return;
        }
        for kill in kills {
            self.evaluate_inline(&kill);
        }
    }

    fn evaluate_inline(&mut self, kill: &Kill) {
        let people: Vec<_> = kill
            .contributions
            .iter()
            .filter_map(|contribution| self.sim.participant(contribution.player))
            .collect();
        let Some((rule, dice)) = &mut self.inline else {
            return;
        };
        let request = ExperienceRequest::new(kill, &people, &[]).expect("complete facts");
        let started = Instant::now();
        let outcome = rule.evaluate(&request, dice);
        self.samples.evaluation.push(started.elapsed());
        self.samples.valid_inline += usize::from(outcome.is_ok());
    }

    /// Joins what the world traced with what the worker timed.
    fn collect(&mut self) {
        let Some(experience) = &self.sim.experience else {
            return;
        };
        let mut sent = BTreeMap::new();
        for &(kill, at, step) in &experience.trace {
            *self.samples.ends.entry(name(step)).or_default() += 1;
            match step {
                Step::Sent => {
                    sent.insert(kill, at);
                }
                Step::Accepted => self.samples.accept.push(at.saturating_duration_since(sent[&kill])),
                _ => {}
            }
        }
        for timing in self.timings.iter().flat_map(std::sync::mpsc::Receiver::try_iter) {
            let wait = timing.started.saturating_duration_since(sent[&timing.kill]);
            self.samples.wait.push(wait);
            self.samples.evaluation.push(timing.evaluation);
        }
    }
}

fn name(step: Step) -> &'static str {
    match step {
        Step::Sent => "sent",
        Step::Accepted => "accepted",
        Step::Expired => "expired",
        Step::QueueFull => "queue_full",
        Step::WorkerStopped => "worker_stopped",
        Step::Refused => "request_refused",
        Step::Failed => "rule_failed",
        Step::Crowded => "too_many_awaiting",
        Step::Unpaid => "grant_refused",
    }
}

/// Nearest-rank percentiles and the maximum, in microseconds.
fn spread(mut samples: Vec<Duration>) -> String {
    samples.sort_unstable();
    let Some(last) = samples.last() else {
        return "-".to_owned();
    };
    let at = |percent: usize| samples[(samples.len() * percent).div_ceil(100) - 1].as_micros();
    let (p50, p95, p99) = (at(50), at(95), at(99));
    format!("p50 {p50} p95 {p95} p99 {p99} max {}", last.as_micros())
}

/// Process CPU time in clock ticks of 10 ms.
fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").expect("Linux");
    let after_name = stat.rsplit(')').next().expect("fields");
    let fields = after_name.split_whitespace().skip(11).take(2);
    fields.map(|field| field.parse::<u64>().expect("ticks")).sum()
}

fn peak_memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux");
    let line = status.lines().find(|line| line.starts_with("VmHWM"));
    line.expect("peak memory").replace('\t', " ")
}

fn run(mode: Mode, contributors: usize) {
    let mut load = load(mode, contributors);
    let (cpu, started) = (cpu_ticks(), Instant::now());
    for turn in 0..TURNS {
        thread::sleep((CADENCE * turn).saturating_sub(started.elapsed()));
        load.turn(started.elapsed(), PER_TURN);
    }
    let wall = started.elapsed();
    for _ in 0..20 {
        thread::sleep(CADENCE);
        load.turn(started.elapsed(), 0);
    }
    let cpu = cpu_ticks() - cpu;
    load.collect();
    report(mode, contributors, load, wall, cpu);
}

fn report(mode: Mode, contributors: usize, load: Load, wall: Duration, cpu: u64) {
    let (stats, left) = (load.stats(), load.pending());
    let samples = load.samples;
    let overrun = samples.turn.iter().filter(|&&cost| cost > CADENCE).count();
    println!(
        "== {mode:?}, {contributors} contributor(s), wall {} ms",
        wall.as_millis()
    );
    match mode {
        Mode::Without => println!("kills {} experience not applicable", samples.kills),
        Mode::Inline => println!(
            "kills {} valid evaluations, with no deadline, {}",
            samples.kills, samples.valid_inline
        ),
        Mode::Worker => println!("kills {} ends {:?} unsettled {left}", samples.kills, samples.ends),
    }
    println!(
        "late replies {} max pending {} max queued {} turns over 50 ms {overrun}",
        stats.discarded, samples.max_pending, samples.max_queued
    );
    println!("turn us ({}): {}", samples.turn.len(), spread(samples.turn));
    println!(
        "evaluation us ({}): {}",
        samples.evaluation.len(),
        spread(samples.evaluation)
    );
    println!("send to start us ({}): {}", samples.wait.len(), spread(samples.wait));
    println!(
        "send to accept us ({}): {}",
        samples.accept.len(),
        spread(samples.accept)
    );
    println!("cpu {} ms, {}", cpu * 10, peak_memory());
}

#[test]
#[ignore = "a minute of load, by hand"]
fn without_formula_solo() {
    run(Mode::Without, 1);
}

#[test]
#[ignore = "a minute of load, by hand"]
fn worker_solo() {
    run(Mode::Worker, 1);
}

#[test]
#[ignore = "a minute of load, by hand"]
fn inline_solo() {
    run(Mode::Inline, 1);
}

#[test]
#[ignore = "a minute of load, by hand"]
fn without_formula_five() {
    run(Mode::Without, 5);
}

#[test]
#[ignore = "a minute of load, by hand"]
fn worker_five() {
    run(Mode::Worker, 5);
}

#[test]
#[ignore = "a minute of load, by hand"]
fn inline_five() {
    run(Mode::Inline, 5);
}

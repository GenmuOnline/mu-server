use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::PgConnectOptions;
use sqlx::testing::{TestArgs, TestFn};
use tokio::sync::{Semaphore, mpsc, watch};
use tokio::task::JoinSet;
use tokio::time;

use super::fixture;
use super::player::{Failure, Mode, Player};
use super::process::{ClosePhases, Running};
use super::suite::{measure, on_client_runtime};
use client::{Counts, Disconnect, Fighter, Window};

#[path = "combat/attacks.rs"]
mod attacks;
#[path = "combat/client.rs"]
mod client;
#[path = "combat/field.rs"]
mod field;
#[path = "combat/metrics.rs"]
mod metrics;

const ADMISSIONS: usize = 32;
const PHASES: u64 = 100;
const LEAD: Duration = Duration::from_millis(250);
const WARMUP: Duration = Duration::from_secs(180);
const MEASUREMENT: Duration = Duration::from_secs(32);

#[derive(Clone, Copy, Debug)]
pub(super) enum Scenario {
    Monsters { lorencia: usize, noria: usize },
    Players(usize),
    Observer(bool),
}

#[test]
fn two_readers_fight_synthetic_monsters_and_report_world_turns() {
    with_local_database("combat_smoke", |pool| async move {
        let scenario = Scenario::Monsters { lorencia: 1, noria: 1 };
        on_client_runtime(combat_case(pool, scenario, Duration::from_secs(7), false)).await;
    });
}

#[test]
#[ignore = "measures 800 local fighters in an exclusive laboratory window"]
fn pve_800_in_lorencia() {
    with_local_database("combat_pve_800_lorencia", |pool| async move {
        measure_case(
            pool,
            Scenario::Monsters {
                lorencia: 800,
                noria: 0,
            },
        )
        .await;
    });
}

#[test]
#[ignore = "measures 3000 local fighters in an exclusive laboratory window"]
fn pve_3000_across_lorencia_and_noria() {
    with_local_database("combat_pve_3000_two_maps", |pool| async move {
        measure_case(
            pool,
            Scenario::Monsters {
                lorencia: 1500,
                noria: 1500,
            },
        )
        .await;
    });
}

#[test]
#[ignore = "measures 3000 local fighters in an exclusive laboratory window"]
fn pve_3000_in_lorencia() {
    with_local_database("combat_pve_3000_lorencia", |pool| async move {
        measure_case(
            pool,
            Scenario::Monsters {
                lorencia: 3000,
                noria: 0,
            },
        )
        .await;
    });
}

#[test]
#[ignore = "measures 800 local PvP fighters in an exclusive laboratory window"]
fn pvp_800_in_lorencia() {
    with_local_database("combat_pvp_800_lorencia", |pool| async move {
        measure_case(pool, Scenario::Players(800)).await;
    });
}

#[test]
#[ignore = "compares two local worlds with 4000 synthetic monsters"]
fn dense_monsters_with_and_without_an_observer() {
    with_local_database("combat_observer_comparison", |pool| async move {
        measure_case(pool.clone(), Scenario::Observer(false)).await;
        measure_case(pool, Scenario::Observer(true)).await;
    });
}

async fn measure_case(pool: PgPool, scenario: Scenario) {
    on_client_runtime(combat_case(pool, scenario, MEASUREMENT, true)).await;
}

impl Scenario {
    fn players_by_map(self) -> (usize, usize) {
        match self {
            Self::Monsters { lorencia, noria } => (lorencia, noria),
            Self::Players(players) => (players, 0),
            Self::Observer(present) => (usize::from(present), 0),
        }
    }
}

fn with_local_database<F: Future<Output = ()>>(name: &'static str, test: fn(PgPool) -> F) {
    // Check the destination before SQLx connects to create its disposable database.
    let options = std::env::var("DATABASE_URL")
        .expect("set DATABASE_URL to the local laboratory PostgreSQL instance")
        .parse::<PgConnectOptions>()
        .unwrap_or_else(|_| panic!("invalid PostgreSQL URL for the combat load fixture"));
    fixture::require_local_postgres(&options);
    test.run_test(TestArgs::new(name));
}

async fn combat_case(pool: PgPool, scenario: Scenario, duration: Duration, performance: bool) {
    let (mut world, fighters) = prepare_world(pool, scenario).await;
    let expected = fighters.len();
    let (start, gate) = watch::channel(None);
    let await_first_strike = !performance;
    let tasks = admit(world.address, fighters, gate, await_first_strike).await;
    let window = Window::new(LEAD, duration);
    start.send_replace(Some(window));
    time::sleep_until(window.start).await;
    let ((), resources) = measure(world.proc(), time::sleep_until(window.end)).await;
    let (players, counts) = collect(tasks).await;
    world.stop().await;
    let events = world.events();
    let closes = ClosePhases::read(&events, window.log_range(), expected).unwrap_or_else(|recorded| {
        panic!("invalid combat measurement: log records {recorded} closes for {expected} admitted readers");
    });
    if performance {
        resources.print("combat window");
    }
    println!("{scenario:?}: entered={expected}");
    report(scenario, &counts, duration);
    println!(
        "server_closes_before_window={:?} server_closes_during_window={:?} server_closes_after_window={:?}",
        closes.before, closes.during, closes.after
    );
    if !performance {
        verify_smoke(expected, &counts, &closes);
    }
    let proposals = metrics::summarize(&events, window.log_range(), performance);
    verify(scenario, expected, &counts, proposals);
    drop(players);
}

async fn prepare_world(pool: PgPool, scenario: Scenario) -> (Running, Vec<field::Fighter>) {
    let url = fixture::isolated_url(&pool);
    let database = fixture::open(&url).await;
    let fighters = field::seed(&database, scenario).await;
    if matches!(scenario, Scenario::Players(_)) {
        sqlx::query("UPDATE characters SET level = 6, experience = 9000")
            .execute(&pool)
            .await
            .expect("raise synthetic PvP fighters to the eligible level");
    }
    let (lorencia, noria) = scenario.players_by_map();
    let expected = lorencia + noria;
    assert_eq!(fighters.len(), expected);
    assert_eq!(
        fighters
            .iter()
            .filter(|fighter| fighter.character.map == field::LORENCIA)
            .count(),
        lorencia,
        "the fixture must allocate fighters to both requested maps"
    );
    let mut world = Running::start_combat(&url, expected, matches!(scenario, Scenario::Players(_)));
    world.wait_until_open(&database).await;
    (world, fighters)
}

async fn admit(
    address: SocketAddr,
    fighters: Vec<field::Fighter>,
    gate: watch::Receiver<Option<Window>>,
    await_first_strike: bool,
) -> JoinSet<Option<(Option<Player>, Counts)>> {
    let (ready, mut admissions) = mpsc::unbounded_channel();
    let permits = Arc::new(Semaphore::new(ADMISSIONS));
    let mut tasks = JoinSet::new();
    let requested = fighters.len();
    for (index, fighter) in fighters.into_iter().enumerate() {
        let ready = ready.clone();
        let permits = Arc::clone(&permits);
        let gate = gate.clone();
        tasks.spawn(async move {
            let permit = permits.acquire_owned().await.expect("admission permit");
            let (_, entered) = Player::enter(address, fighter.character, Mode::Reading).await;
            drop(permit);
            let player = match entered {
                Ok((player, _)) => player,
                Err(error) => {
                    ready.send(Err(error)).unwrap();
                    return None;
                }
            };
            ready.send(Ok(())).unwrap();
            drop(ready);
            let index = u64::try_from(index).unwrap();
            let phase = Duration::from_millis(index % PHASES * 1000 / PHASES);
            Some(
                Fighter::new(player, fighter.target)
                    .run(gate, phase, await_first_strike)
                    .await,
            )
        });
    }
    drop(ready);
    time::timeout(WARMUP, check_admissions(&mut admissions, requested))
        .await
        .expect("all fighters finish admission before the window");
    tasks
}

async fn check_admissions(admissions: &mut mpsc::UnboundedReceiver<Result<(), Failure>>, requested: usize) {
    let mut entered = 0;
    let mut errors = BTreeMap::new();
    while let Some(result) = admissions.recv().await {
        match result {
            Ok(()) => entered += 1,
            Err(error) => *errors.entry(error).or_insert(0) += 1,
        }
    }
    assert_eq!(entered, requested, "fixture admissions by reason: {errors:?}");
}

async fn collect(mut tasks: JoinSet<Option<(Option<Player>, Counts)>>) -> (Vec<Player>, Vec<Counts>) {
    let mut players = Vec::new();
    let mut counts = Vec::new();
    while let Some(outcome) = tasks.join_next().await {
        let (player, count) = outcome.unwrap().expect("admitted combat reader");
        players.extend(player);
        counts.push(count);
    }
    (players, counts)
}

fn report(scenario: Scenario, counts: &[Counts], duration: Duration) {
    let sum = |field: fn(&Counts) -> usize| counts.iter().map(field).sum::<usize>();
    let sent = sum(|count| count.attacks.sent);
    let resolved = sum(|count| count.resolved);
    let unresolved = sent.saturating_sub(resolved);
    let slots = match scenario {
        Scenario::Observer(_) => 0,
        _ => usize::try_from(duration.as_secs()).unwrap(),
    };
    let planned = counts.len() * slots;
    let unavailable = validate_accounting(counts, slots);
    println!(
        "scheduled={planned} unavailable_at_start={unavailable} skipped_dispatch={} no_target={} \
         send_failed={} send_expired={} after_disconnect={} sent={sent} sent_after_window={} \
         resolved_in_window={resolved} unresolved={unresolved} with_damage={} kills_seen={} \
         incoming_results={} disconnected_before_window={} disconnected_during_window={} \
         readers_with_damage={}/{} monsters_seen={} monsters_moved={}",
        sum(|count| count.attacks.missed_dispatch),
        sum(|count| count.attacks.no_target),
        sum(|count| count.attacks.send_failed),
        sum(|count| count.attacks.send_expired),
        sum(|count| count.attacks.after_disconnect),
        sum(|count| count.attacks.sent_after_window),
        sum(|count| count.damage),
        sum(|count| count.kills_seen),
        sum(|count| count.incoming_results),
        sum(|count| usize::from(count.disconnected == Some(Disconnect::BeforeWindow))),
        sum(|count| usize::from(count.disconnected == Some(Disconnect::DuringWindow))),
        sum(|count| usize::from(count.damage > 0)),
        counts.len(),
        sum(|count| count.monster_seen.len()),
        sum(|count| count.monster_moved.len()),
    );
}

fn validate_accounting(counts: &[Counts], slots: usize) -> usize {
    let mut unavailable = 0;
    for count in counts {
        let without_reader = if count.disconnected == Some(Disconnect::BeforeWindow) {
            slots
        } else {
            0
        };
        assert_eq!(
            count.attacks.accounted() + without_reader,
            slots,
            "scheduled slots in {:#?}",
            count.attacks
        );
        unavailable += without_reader;
    }
    unavailable
}

fn verify_smoke(expected: usize, counts: &[Counts], closes: &ClosePhases) {
    assert_eq!(
        closes.after.values().sum::<usize>(),
        expected,
        "the flushed log records shutdown closes"
    );
    assert!(
        counts.iter().all(|count| count.incoming_results > 0),
        "each smoke reader must see a monster strike before attacking"
    );
}

fn verify(scenario: Scenario, expected: usize, counts: &[Counts], proposals: u64) {
    assert_eq!(counts.len(), expected);
    assert!(
        counts.iter().all(|count| count.disconnected.is_none()),
        "a reader disconnected after entering the fixture"
    );
    match scenario {
        Scenario::Monsters { .. } => {
            verify_fighters(counts);
            assert!(proposals > 0, "at least one kill must receive an XP proposal");
            assert!(
                counts.iter().any(|count| count.incoming_results > 0),
                "at least one fighter must see the result of a monster strike"
            );
            assert!(
                counts.iter().all(|count| count.kills_seen > 0),
                "each reader must see its assigned monster die"
            );
        }
        Scenario::Players(_) => verify_fighters(counts),
        Scenario::Observer(true) => verify_observer(&counts[0]),
        Scenario::Observer(false) => {}
    }
}

fn verify_fighters(counts: &[Counts]) {
    assert!(
        counts
            .iter()
            .all(|count| count.damage > 0 && count.resolved <= count.attacks.sent),
        "every fighter must deal damage with at least one of its own attacks"
    );
}

fn verify_observer(count: &Counts) {
    assert!(
        !count.monster_seen.is_empty(),
        "the observer must see the synthetic population"
    );
    assert!(!count.monster_moved.is_empty(), "the observer must see wandering");
}

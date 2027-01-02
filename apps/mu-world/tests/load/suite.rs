use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::{Barrier, Semaphore, mpsc, watch};
use tokio::task::{self, JoinSet};
use tokio::time::{self, Instant};

use super::fixture::{self, Character};
use super::player::{Entry, Failure, Handshake, Mode, Player, invalid_header};
use super::process::{Proc, Running, Sample};
use super::walk::{GRACE, SPARSE_DISPATCH_MARGIN, SPARSE_STEP, STEP, WalkControl, WalkPlan, Walks, walking};

const WARMUP: Duration = Duration::from_secs(180);
const WARMUP_CONCURRENCY: usize = 32;
const START_LEAD: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
pub(super) struct Scenario {
    pub(super) players: usize,
    pub(super) nonreading: usize,
    pub(super) invalid: usize,
    pub(super) steps: u32,
    pub(super) clustered: usize,
    pub(super) turn_budget: Option<std::num::NonZeroUsize>,
}

type EntryReport = (Handshake, Result<Entry, Failure>);

#[derive(Default)]
struct Entries {
    connect: Vec<Duration>,
    greeting: Vec<Duration>,
    login: Vec<Duration>,
    enter: Vec<Duration>,
    failures: BTreeMap<Failure, usize>,
}

impl Entries {
    fn record(&mut self, (handshake, entry): EntryReport) {
        self.connect.extend(handshake.connect);
        self.greeting.extend(handshake.greeting);
        match entry {
            Ok(entry) => {
                self.login.push(entry.login);
                self.enter.push(entry.enter);
            }
            Err(error) => *self.failures.entry(error).or_default() += 1,
        }
    }

    fn print(&mut self, attempted: usize) {
        println!(
            "entries attempted={attempted}, entered={}, failures={:?}",
            self.enter.len(),
            self.failures
        );
        print_latency("TCP connect", &mut self.connect);
        print_latency("TCP connected to verified greeting", &mut self.greeting);
        print_latency("encrypted login to result", &mut self.login);
        print_latency("connect to verified world inventory", &mut self.enter);
    }
}

#[derive(Default)]
pub(super) struct Observed {
    pub(super) entered: usize,
    pub(super) reading: Walks,
    pub(super) nonreading: Walks,
    pub(super) invalid_closed: usize,
}

pub(super) async fn on_client_runtime<T: Send + 'static>(future: impl Future<Output = T> + Send + 'static) -> T {
    task::spawn_blocking(move || {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("start the separate load client runtime")
            .block_on(future)
    })
    .await
    .expect("load client runtime completed")
}

pub(super) async fn walking_case(pool: PgPool, scenario: Scenario) -> Observed {
    let url = fixture::isolated_url(&pool);
    let database = fixture::open(&url).await;
    let characters = fixture::seed(&database, scenario.players, scenario.clustered).await;
    let mut world = Running::start(&url, scenario.players + scenario.invalid, scenario.turn_budget);
    world.wait_until_open(&database).await;
    let (start, gate) = watch::channel(None);
    let (mut tasks, mut entries) = warmup(
        world.address,
        characters,
        scenario,
        gate,
        WalkControl {
            sparse: false,
            stopping: Arc::new(AtomicBool::new(false)),
            ready: None,
        },
    )
    .await;
    entries.print(scenario.players);
    let first = Instant::now() + START_LEAD;
    let mut invalid = invalid_clients(world.address, scenario.invalid, first);
    start.send(Some(first)).expect("walk clients arrived at the start gate");
    time::sleep_until(first).await;
    let ((), resources) = measure(world.proc(), time::sleep_until(first + STEP * scenario.steps)).await;
    println!("server closes during load={:?}", world.closed_by_reason());
    let mut observed = time::timeout(GRACE + Duration::from_secs(4), collect_walks(&mut tasks, &mut invalid))
        .await
        .expect("the load clients finished within their bounded drain period");
    observed.entered = entries.enter.len();
    report_walks(scenario, &mut observed);
    resources.print("walking window");
    world.stop().await;
    observed
}

pub(super) async fn steady_save_case(pool: PgPool, players: usize, steps: u32) -> Observed {
    let url = fixture::isolated_url(&pool);
    let database = fixture::open(&url).await;
    let characters = fixture::seed(&database, players, 20).await;
    let mut world = Running::start(&url, players, None);
    world.wait_until_open(&database).await;
    let initial_revision = revision_sum(&pool).await;
    let (stop_observer, observer_stop) = watch::channel(false);
    let observer_pool = pool.clone();
    let observer = task::spawn(async move { observe_revisions(observer_pool, initial_revision, observer_stop).await });
    let scenario = steady_scenario(players, steps);
    let (start, gate) = watch::channel(None);
    let stopping = Arc::new(AtomicBool::new(false));
    let (ready, pre_drain) = mpsc::unbounded_channel();
    let (mut tasks, mut entries) = warmup(
        world.address,
        characters,
        scenario,
        gate,
        WalkControl {
            sparse: true,
            stopping: Arc::clone(&stopping),
            ready: Some(ready),
        },
    )
    .await;
    entries.print(scenario.players);
    let first = Instant::now() + START_LEAD;
    start
        .send(Some(first))
        .expect("steady readers arrived at the start gate");
    time::sleep_until(first).await;
    let observation_end = first + SPARSE_STEP * scenario.steps + SPARSE_DISPATCH_MARGIN + GRACE;
    let (revisions, resources) = finish_observation(world.proc(), observation_end, stop_observer, observer).await;
    let lags = world.periodic_lags_ms();
    let periodic_writes = revisions.final_revision - revisions.initial;
    println!("server closes during steady window={:?}", world.closed_by_reason());
    let phase = DrainPhase {
        stopping,
        pre_drain,
        players,
    };
    let (mut observed, healthy) = finish_drain(&pool, &mut world, &mut tasks, phase).await;
    observed.entered = entries.enter.len();
    report_walks(scenario, &mut observed);
    resources.print("steady periodic-save window");
    report_revisions(players, revisions);
    let validation = Validation {
        healthy,
        players,
        scheduled_readers: scenario.players - scenario.nonreading,
        steps_per_reader: scenario.steps,
        periodic_writes,
        lag_samples: lags.len(),
        require_periodic: steps > 1,
    };
    report_lags(lags);
    validate_run(&pool, &observed, validation).await;
    observed
}

fn steady_scenario(players: usize, steps: u32) -> Scenario {
    Scenario {
        players,
        nonreading: 0,
        invalid: 0,
        steps,
        clustered: 20,
        turn_budget: None,
    }
}

struct Validation {
    healthy: bool,
    players: usize,
    scheduled_readers: usize,
    steps_per_reader: u32,
    periodic_writes: i64,
    lag_samples: usize,
    require_periodic: bool,
}

async fn validate_run(pool: &PgPool, observed: &Observed, validation: Validation) {
    if validation.healthy && observed.reading.final_cells.len() == validation.players {
        verify_final_positions(pool, &observed.reading.final_cells).await;
    } else {
        println!("final position comparison skipped: missing confirmed final echoes");
    }
    assert!(
        validation.healthy,
        "missing movement or matching echoes before drain; see pre-drain totals"
    );
    assert_eq!(
        observed.reading.final_cells.len(),
        validation.players,
        "missing final echoed positions"
    );
    if let Err(message) = validate_sent_steps(
        observed.reading.sent,
        validation.scheduled_readers,
        validation.steps_per_reader,
    ) {
        panic!("{message}");
    }
    if validation.require_periodic {
        assert!(validation.periodic_writes > 0, "no committed periodic revisions");
        assert!(validation.lag_samples > 0, "no periodic lateness samples");
    }
}

fn validate_sent_steps(sent: usize, readers: usize, steps_per_reader: u32) -> Result<(), String> {
    let expected = usize::try_from(steps_per_reader)
        .ok()
        .and_then(|steps| readers.checked_mul(steps))
        .ok_or_else(|| "scheduled movement step count exceeds usize".to_owned())?;
    if sent == expected {
        Ok(())
    } else {
        Err(format!(
            "movement steps sent={sent}, expected={expected} ({readers} readers × {steps_per_reader} scheduled steps each)"
        ))
    }
}

struct DrainPhase {
    stopping: Arc<AtomicBool>,
    pre_drain: mpsc::UnboundedReceiver<(usize, usize)>,
    players: usize,
}

async fn finish_drain(
    pool: &PgPool,
    world: &mut Running,
    tasks: &mut JoinSet<(Mode, Walks)>,
    mut phase: DrainPhase,
) -> (Observed, bool) {
    let healthy = await_pre_drain(&mut phase.pre_drain, phase.players).await;
    drain_world(world, pool, &phase.stopping).await;
    let mut invalid = JoinSet::new();
    let observed = time::timeout(Duration::from_secs(10), collect_walks(tasks, &mut invalid))
        .await
        .expect("the steady readers finished their bounded echo and hold period");
    (observed, healthy)
}

async fn finish_observation(
    process: Proc,
    end: Instant,
    stop: watch::Sender<bool>,
    observer: task::JoinHandle<RevisionSamples>,
) -> (RevisionSamples, Resources) {
    measure(process, async {
        time::sleep_until(end).await;
        stop.send(true).expect("revision observer is running");
        observer.await.expect("revision observer completed")
    })
    .await
}

fn report_lags(lags: Vec<f64>) {
    let mut durations = lags
        .into_iter()
        .map(|milliseconds| Duration::from_secs_f64(milliseconds / 1000.0))
        .collect::<Vec<_>>();
    print_latency("confirmed periodic-save deadline lag", &mut durations);
}

async fn await_pre_drain(pre_drain: &mut mpsc::UnboundedReceiver<(usize, usize)>, players: usize) -> bool {
    let mut sent = 0;
    let mut echoed = 0;
    let mut healthy = true;
    let mut reports = 0;
    for _ in 0..players {
        let Ok(Some((client_sent, client_echoed))) = time::timeout(Duration::from_secs(10), pre_drain.recv()).await
        else {
            healthy = false;
            break;
        };
        reports += 1;
        sent += client_sent;
        echoed += client_echoed;
        healthy &= client_sent > 0 && client_sent == client_echoed;
    }
    println!(
        "pre-drain movement: reports={reports}/{players}, sent={sent}, matched_echoes={echoed}, unmatched={}",
        sent - echoed
    );
    healthy
}

async fn drain_world(world: &mut Running, pool: &PgPool, stopping: &AtomicBool) {
    let before_drain = revision_sum(pool).await;
    let drain_started = Instant::now();
    stopping.store(true, Ordering::SeqCst);
    world.stop().await;
    let drain_time = drain_started.elapsed();
    let after_drain = revision_sum(pool).await;
    println!(
        "controlled drain: elapsed={drain_time:.3?}, revisions_before={before_drain}, revisions_after={after_drain}"
    );
}

async fn verify_final_positions(pool: &PgPool, cells: &[(String, u8, u8, u8)]) {
    let rows: Vec<(String, i16, i16, i16, i16)> = sqlx::query_as(
        "SELECT name, map_number, position_x, position_y, facing_direction FROM characters ORDER BY name",
    )
    .fetch_all(pool)
    .await
    .expect("read final durable positions");
    for (name, x, y, facing) in cells {
        let row = rows.iter().find(|row| row.0 == *name).expect("find durable character");
        assert_eq!(
            (row.1, row.2, row.3, row.4),
            (0, i16::from(*x), i16::from(*y), i16::from(*facing)),
            "final position mismatch"
        );
    }
    println!("final durable positions verified: {}", cells.len());
}

async fn revision_sum(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT COALESCE(SUM(save_version), 0)::bigint FROM characters")
        .fetch_one(pool)
        .await
        .expect("read synthetic character revisions")
}

async fn observe_revisions(pool: PgPool, initial: i64, mut stop: watch::Receiver<bool>) -> RevisionSamples {
    let started = Instant::now();
    let mut observations = Vec::new();
    let mut ticks = time::interval_at(started + Duration::from_secs(1), Duration::from_secs(1));
    loop {
        tokio::select! {
            changed = stop.changed() => {
                changed.expect("revision observer stop channel remains open");
                if *stop.borrow_and_update() { break; }
            }
            _ = ticks.tick() => {
                observations.push((started.elapsed(), revision_sum(&pool).await));
            }
        }
    }
    let final_revision = revision_sum(&pool).await;
    RevisionSamples {
        initial,
        final_revision,
        observations,
        elapsed: started.elapsed(),
    }
}

struct RevisionSamples {
    initial: i64,
    final_revision: i64,
    observations: Vec<(Duration, i64)>,
    elapsed: Duration,
}

fn report_revisions(players: usize, samples: RevisionSamples) {
    let changed = samples.final_revision - samples.initial;
    let window_seconds = samples.elapsed.as_secs_f64();
    println!(
        "periodic database revisions: readers={players}, baseline={}, final={}, confirmed_delta={changed}, \
         observer_window={window_seconds:.3}s, confirmed_saves_per_second={:.3}, samples={}",
        samples.initial,
        samples.final_revision,
        changed.to_string().parse::<f64>().expect("revision count is numeric") / window_seconds,
        samples.observations.len(),
    );
    let mut bins = BTreeMap::<u64, i64>::new();
    let mut previous = samples.initial;
    for (elapsed, revision) in samples.observations {
        let bin = elapsed.as_secs() / 30;
        *bins.entry(bin).or_default() += revision - previous;
        previous = revision;
    }
    *bins.entry(samples.elapsed.as_secs() / 30).or_default() += samples.final_revision - previous;
    println!("confirmed revision increments per 30-second observer bin: {bins:?}");
}

async fn warmup(
    address: SocketAddr,
    characters: Vec<Character>,
    scenario: Scenario,
    gate: watch::Receiver<Option<Instant>>,
    control: WalkControl,
) -> (JoinSet<(Mode, Walks)>, Entries) {
    let (ready, mut entries) = mpsc::channel(scenario.players);
    let workers = Arc::new(Semaphore::new(WARMUP_CONCURRENCY));
    let mut tasks = JoinSet::new();
    for (index, character) in characters.into_iter().enumerate() {
        let worker = Arc::clone(&workers);
        let control = control.clone();
        let name = character.name.clone();
        let ready = ready.clone();
        let start = gate.clone();
        let mode = if index < scenario.nonreading {
            Mode::Nonreading
        } else {
            Mode::Reading
        };
        tasks.spawn(async move {
            let permit = worker.acquire().await.expect("warmup semaphore is open");
            let (handshake, result) = Player::enter(address, character, mode).await;
            drop(permit);
            let walks = match result {
                Ok((player, entry)) => {
                    ready.send((handshake, Ok(entry))).await.expect("record the entry");
                    walking(
                        player,
                        start,
                        WalkPlan {
                            mode,
                            index,
                            steps: scenario.steps,
                            name,
                            control,
                        },
                    )
                    .await
                }
                Err(problem) => {
                    ready
                        .send((handshake, Err(problem)))
                        .await
                        .expect("record the failed entry");
                    Walks::default()
                }
            };
            (mode, walks)
        });
    }
    drop(ready);
    let entries = time::timeout(WARMUP, read_entries(&mut entries, scenario.players))
        .await
        .expect("the bounded walking warmup completed");
    (tasks, entries)
}

async fn read_entries(ready: &mut mpsc::Receiver<EntryReport>, clients: usize) -> Entries {
    let mut entries = Entries::default();
    // Waiting for the channel to close would also wait for the still-running walking tasks.
    for _ in 0..clients {
        entries.record(ready.recv().await.expect("warmup client reported an entry result"));
    }
    entries
}

fn invalid_clients(address: SocketAddr, clients: usize, start: Instant) -> JoinSet<bool> {
    let mut tasks = JoinSet::new();
    for _ in 0..clients {
        tasks.spawn(async move {
            time::sleep_until(start).await;
            invalid_header(address).await
        });
    }
    tasks
}

async fn collect_walks(tasks: &mut JoinSet<(Mode, Walks)>, invalid: &mut JoinSet<bool>) -> Observed {
    let mut observed = Observed::default();
    while let Some(outcome) = tasks.join_next().await {
        let (mode, walks) = outcome.expect("walk client task completed");
        match mode {
            Mode::Reading => observed.reading.merge(walks),
            Mode::Nonreading => observed.nonreading.merge(walks),
        }
    }
    while let Some(closed) = invalid.join_next().await {
        observed.invalid_closed += usize::from(closed.expect("invalid-input client task completed"));
    }
    observed
}

fn report_walks(scenario: Scenario, observed: &mut Observed) {
    let walk = &mut observed.reading;
    println!(
        "Lorencia requested={}, entered={}, readers_requested={}, readers_entered={}, \
         scheduled_steps_per_player={}, reading_steps_sent={}, \
         reading_echoes={}, reading_without_matching_echo={}, reading_disconnects={}, peer_walks={}, monster_walks={}, appearances={}",
        scenario.players,
        observed.entered,
        scenario.players - scenario.nonreading,
        walk.entered,
        scenario.steps,
        walk.sent,
        walk.echoes.len(),
        walk.sent - walk.echoes.len(),
        walk.disconnected,
        walk.peer_walks,
        walk.monster_walks,
        walk.appearances,
    );
    print_latency("walk to its matching echo", &mut walk.echoes);
    println!(
        "nonreading_requested={}, nonreading_entered={}, steps_sent={}, client_observed_disconnects={}; \
         invalid headers={}, connections_closed={}",
        scenario.nonreading,
        observed.nonreading.entered,
        observed.nonreading.sent,
        observed.nonreading.disconnected,
        scenario.invalid,
        observed.invalid_closed,
    );
}

pub(super) async fn burst_case(pool: PgPool, clients: usize) -> usize {
    let url = fixture::isolated_url(&pool);
    let database = fixture::open(&url).await;
    let characters = fixture::seed(&database, clients, 0).await;
    let mut world = Running::start(&url, clients, None);
    world.wait_until_open(&database).await;
    let ((mut entries, connected, elapsed), resources) = measure(world.proc(), burst(world.address, characters)).await;
    println!(
        "simultaneous connect, login and world entry wall time={:.2} ms",
        milliseconds(elapsed)
    );
    entries.print(clients);
    resources.print("simultaneous entry window");
    println!("server closes before shutdown={:?}", world.closed_by_reason());
    world.stop().await;
    drop(connected);
    entries.enter.len()
}

async fn burst(address: SocketAddr, characters: Vec<Character>) -> (Entries, Vec<Player>, Duration) {
    let gate = Arc::new(Barrier::new(characters.len() + 1));
    let mut tasks = JoinSet::new();
    for character in characters {
        let gate = Arc::clone(&gate);
        tasks.spawn(async move {
            gate.wait().await;
            Player::enter(address, character, Mode::Reading).await
        });
    }
    let started = Instant::now();
    gate.wait().await;
    let mut entries = Entries::default();
    let mut connected = Vec::new();
    while let Some(outcome) = tasks.join_next().await {
        let (handshake, result) = outcome.expect("simultaneous entry client task completed");
        let entry = result.map(|(player, entry)| {
            connected.push(player);
            entry
        });
        entries.record((handshake, entry));
    }
    (entries, connected, started.elapsed())
}

pub(super) struct Resources {
    before: Sample,
    after: Sample,
    max_rss: u64,
}

impl Resources {
    pub(super) fn print(&self, phase: &str) {
        let wall = (self.after.at - self.before.at).as_secs_f64();
        let cpu = (self.after.cpu - self.before.cpu).as_secs_f64();
        println!(
            "{phase}: world_thread_cpu={:.2}% of one core, elapsed={wall:.3}s, \
             server_rss_start={} KiB, server_rss_peak_sampled={} KiB, server_rss_end={} KiB",
            cpu * 100.0 / wall,
            self.before.rss_kib,
            self.max_rss,
            self.after.rss_kib,
        );
    }
}

pub(super) async fn measure<T>(process: Proc, work: impl Future<Output = T>) -> (T, Resources) {
    let before = process.sample();
    let mut max_rss = before.rss_kib;
    let mut samples = time::interval(Duration::from_millis(250));
    tokio::pin!(work);
    let result = loop {
        tokio::select! {
            result = &mut work => break result,
            _ = samples.tick() => max_rss = max_rss.max(process.sample().rss_kib),
        }
    };
    let after = process.sample();
    max_rss = max_rss.max(after.rss_kib);
    (result, Resources { before, after, max_rss })
}

pub(super) fn print_latency(label: &str, samples: &mut [Duration]) {
    if samples.is_empty() {
        println!("{label}: 0 samples");
        return;
    }
    samples.sort_unstable();
    let percentile = |point: usize| milliseconds(samples[(samples.len() * point).div_ceil(100) - 1]);
    println!(
        "{label}: samples={}, p50={:.2} ms, p95={:.2} ms, p99={:.2} ms, max={:.2} ms",
        samples.len(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100)
    );
}

fn milliseconds(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use game::Cell;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpSocket};

    use super::*;
    use crate::player::Phase;

    #[test]
    fn missing_scheduled_steps_report_the_reader_and_step_counts() {
        assert_eq!(
            validate_sent_steps(11, 3, 4).unwrap_err(),
            "movement steps sent=11, expected=12 (3 readers × 4 scheduled steps each)"
        );
        assert!(validate_sent_steps(12, 3, 4).is_ok());
    }

    #[tokio::test]
    async fn missing_echo_is_reported_as_unhealthy_before_drain() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        sender.send((1, 0)).unwrap();
        assert!(!await_pre_drain(&mut receiver, 1).await);
    }

    fn character() -> Character {
        Character {
            name: "Load0000".to_owned(),
            cell: Cell { x: 133, y: 127 },
            map: game::MapNumber(0),
        }
    }

    #[tokio::test]
    async fn a_refused_connection_contributes_no_handshake_samples() {
        let reserved = TcpSocket::new_v4().unwrap();
        reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let (entries, _, _) = burst(reserved.local_addr().unwrap(), vec![character()]).await;
        assert_eq!(entries.failures.get(&Failure::Connection), Some(&1));
        assert!(entries.connect.is_empty());
        assert!(entries.greeting.is_empty());
    }

    #[tokio::test]
    async fn a_close_before_the_greeting_only_contributes_a_tcp_sample() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = burst(listener.local_addr().unwrap(), vec![character()]);
        let ((entries, _, _), ()) = tokio::join!(client, async {
            drop(listener.accept().await.unwrap());
        });
        assert_eq!(entries.failures.get(&Failure::Greeting), Some(&1));
        assert_eq!(entries.connect.len(), 1);
        assert!(entries.greeting.is_empty());
    }

    #[tokio::test]
    async fn a_greeting_deadline_reports_its_phase_and_keeps_the_tcp_sample() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = burst(listener.local_addr().unwrap(), vec![character()]);
        let ((entries, _, _), _silent_peer) = tokio::join!(client, async {
            let (stream, _) = listener.accept().await.unwrap();
            time::pause();
            stream
        });
        assert_eq!(entries.failures.get(&Failure::Deadline(Phase::Greeting)), Some(&1));
        assert_eq!(entries.connect.len(), 1);
        assert!(entries.greeting.is_empty());
    }

    #[tokio::test]
    async fn the_wrong_version_does_not_count_as_a_verified_greeting() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = burst(listener.local_addr().unwrap(), vec![character()]);
        let ((entries, _, _), ()) = tokio::join!(client, async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let greeting = [0xc1, 12, 0xf1, 0, 1, 0x12, 0xc0, b'1', b'0', b'2', b'0', b'8'];
            stream.write_all(&greeting.map(|byte| byte ^ 0xaa)).await.unwrap();
        });
        assert!(entries.greeting.is_empty());
        assert_eq!(entries.failures.get(&Failure::Greeting), Some(&1));
    }

    #[tokio::test]
    async fn a_refused_login_keeps_both_tcp_and_greeting_samples() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = burst(listener.local_addr().unwrap(), vec![character()]);
        let ((entries, _, _), ()) = tokio::join!(client, async {
            let (mut stream, _) = listener.accept().await.unwrap();
            let greeting = [0xc1, 12, 0xf1, 0, 1, 0x12, 0xc0, b'1', b'0', b'2', b'0', b'9'];
            stream.write_all(&greeting.map(|byte| byte ^ 0xaa)).await.unwrap();
            let mut login = [0; 68];
            stream.read_exact(&mut login).await.unwrap();
            assert_eq!(login[..2], [0xc3, 68]);
            let refusal = [0xc1, 5, 0xf1, 1, 0];
            stream.write_all(&refusal.map(|byte| byte ^ 0xaa)).await.unwrap();
        });
        assert_eq!(entries.failures.get(&Failure::Refused(0)), Some(&1));
        assert_eq!(entries.connect.len(), 1);
        assert_eq!(entries.greeting.len(), 1);
        assert!(entries.login.is_empty());
        assert!(entries.enter.is_empty());
    }
}

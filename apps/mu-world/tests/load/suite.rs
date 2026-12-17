use std::collections::BTreeMap;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::sync::{Barrier, Semaphore, mpsc, watch};
use tokio::task::{self, JoinSet};
use tokio::time::{self, Instant};

use super::fixture::{self, Character};
use super::player::{Entry, Failure, Handshake, Mode, Player, invalid_header};
use super::process::{Proc, Running, Sample};
use super::walk::{GRACE, STEP, Walks, walking};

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
    let (mut tasks, mut entries) = warmup(world.address, characters, scenario, gate).await;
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

async fn warmup(
    address: SocketAddr,
    characters: Vec<Character>,
    scenario: Scenario,
    gate: watch::Receiver<Option<Instant>>,
) -> (JoinSet<(Mode, Walks)>, Entries) {
    let (ready, mut entries) = mpsc::channel(scenario.players);
    let workers = Arc::new(Semaphore::new(WARMUP_CONCURRENCY));
    let mut tasks = JoinSet::new();
    for (index, character) in characters.into_iter().enumerate() {
        let worker = Arc::clone(&workers);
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
                    walking(player, start, mode, index, scenario.steps).await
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
         reading_echoes={}, reading_without_matching_echo={}, reading_disconnects={}, peer_walks={}, appearances={}",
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

struct Resources {
    before: Sample,
    after: Sample,
    max_rss: u64,
}

impl Resources {
    fn print(&self, phase: &str) {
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

async fn measure<T>(process: Proc, work: impl Future<Output = T>) -> (T, Resources) {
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

fn print_latency(label: &str, samples: &mut [Duration]) {
    if samples.is_empty() {
        println!("{label}: 0 samples");
        return;
    }
    samples.sort_unstable();
    let percentile = |point: usize| milliseconds(samples[(samples.len() * point).div_ceil(100) - 1]);
    println!(
        "{label}: samples={}, p50={:.2} ms, p99={:.2} ms, max={:.2} ms",
        samples.len(),
        percentile(50),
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

    fn character() -> Character {
        Character {
            name: "Load0000".to_owned(),
            cell: Cell { x: 133, y: 127 },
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

use std::time::Duration;

use protocol::Packet;
use sqlx::{ConnectOptions, PgPool};
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{sleep, timeout};
use tokio_util::task::AbortOnDropHandle;

use super::{FIRST_POSITION, WALKED_POSITION, assert_version, position, wait_for_position, walk};
use crate::login::{VERSION, greet, log_text};
use crate::program::{Running, spawn};
use crate::support::{PASSWORD, WAIT, config_text, database_of, session_count, wait_for_listed};
use crate::world::{OPEN_CELL, Player, seed};

const SETTINGS: &str = "
[registry]
renew_seconds = 1
close_after_seconds = 2
[presence]
world_stale_seconds = 5
save_interval_seconds = 1
[log]
directory = \"logs\"
";

struct World {
    process: Running,
    connected: watch::Sender<bool>,
    _relay: AbortOnDropHandle<()>,
}

impl World {
    async fn start(pool: &PgPool, label: &str, id: u8) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let options = pool.connect_options();
        let url = options.as_ref().clone().host("127.0.0.1").port(port).to_url_lossy();
        let destination = (options.get_host().to_owned(), options.get_port());
        let (connected, state) = watch::channel(true);
        let relay = AbortOnDropHandle::new(tokio::spawn(forward_database(listener, destination, state)));
        let process = spawn(label, Some(url.as_str()), |address| {
            let config = crate::support::delay_resources(config_text(address))
                .replace("id = 0", &format!("id = {id}"))
                .replace("Main", label);
            format!("{config}\n{SETTINGS}")
        });
        let world = Self {
            process,
            connected,
            _relay: relay,
        };
        world.wait_for("listening for game clients").await;
        world
    }

    async fn wait_for(&self, event: &str) {
        timeout(WAIT, async {
            while !self.process.scratch.join("logs").is_dir() || !log_text(&self.process).contains(event) {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("missing event: {event}"));
    }

    fn disconnect_database(&self) {
        self.connected.send(false).unwrap();
    }

    async fn resume(&self) {
        self.connected.send(true).unwrap();
        self.wait_for("admissions resumed").await;
    }

    async fn expect_busy(&self) {
        let mut client = greet(&self.process).await;
        client.login("Player", PASSWORD, VERSION, true).await;
        client.expect_login_result(3).await;
    }
}

// Each world can lose its existing connections and all retries without interrupting the observer.
async fn forward_database(listener: TcpListener, destination: (String, u16), mut connected: watch::Receiver<bool>) {
    let mut connections = JoinSet::<()>::new();
    loop {
        tokio::select! {
            changed = connected.changed() => {
                if changed.is_err() {
                    return;
                }
                if !*connected.borrow() {
                    connections.shutdown().await;
                }
            }
            Some(result) = connections.join_next() => result.unwrap(),
            incoming = listener.accept() => {
                let (mut client, _) = incoming.unwrap();
                if !*connected.borrow() {
                    continue;
                }
                let address = destination.clone();
                connections.spawn(async move {
                    let mut database = TcpStream::connect(address).await.unwrap();
                    let _ = copy_bidirectional(&mut client, &mut database).await;
                });
            }
        }
    }
}

async fn two_worlds(pool: &PgPool, label: &str) -> (World, World, Player) {
    seed(pool, "Player", "Knight", OPEN_CELL).await;
    let first = World::start(pool, &format!("{label}A"), 0).await;
    let second = World::start(pool, &format!("{label}B"), 1).await;
    let mut player = Player::login(&first.process, "Player", false).await;
    player.enter("Knight", OPEN_CELL).await;
    second.expect_busy().await;
    (first, second, player)
}

async fn walk_offline(pool: &PgPool, world: &World, player: &mut Player) {
    world.disconnect_database();
    world.wait_for("admissions paused").await;
    walk(player).await;
    world.wait_for("cannot save position, retrying").await;
    // Five seconds of healthy observation plus two one-second polling periods.
    wait_for_listed(&database_of(pool).await, |row| {
        row.seconds_since_seen.is_some_and(|age| age >= 7)
    })
    .await;
    assert_eq!(position(pool).await, FIRST_POSITION);
}

#[sqlx::test]
async fn a_healthy_world_takes_over_and_the_old_world_discards_its_walk(pool: PgPool) {
    let (first, second, mut old) = two_worlds(&pool, "Isolated").await;
    walk_offline(&pool, &first, &mut old).await;
    let mut current = Player::login(&second.process, "Player", false).await;
    current.enter("Knight", OPEN_CELL).await;
    assert_eq!(session_count(&pool).await, 0);

    first.resume().await;
    old.client.expect_closed(WAIT).await;
    assert_eq!(position(&pool).await, FIRST_POSITION);
    assert_version(&pool, 0).await;

    let turn = Packet::short(0xd3, &[OPEN_CELL[0], OPEN_CELL[1], 0x30]).unwrap();
    current.client.send(turn).await;
    current.sees_move(current.key, OPEN_CELL, 0x30).await;
    wait_for_position(&pool, (0, 178, 116, 3)).await;
    assert_version(&pool, 1).await;
}

#[sqlx::test]
async fn the_first_world_to_recover_from_a_shared_outage_respects_the_other_session(pool: PgPool) {
    let (first, second, mut player) = two_worlds(&pool, "Shared").await;
    second.disconnect_database();
    walk_offline(&pool, &first, &mut player).await;
    second.wait_for("admissions paused").await;
    second.resume().await;
    second.expect_busy().await;

    first.resume().await;
    assert_eq!(position(&pool).await, WALKED_POSITION);
    assert_version(&pool, 1).await;
    assert_eq!(session_count(&pool).await, 1);
    second.expect_busy().await;
    player.step_east(super::NEXT, false).await;
    player.sees_move(player.key, [180, 116], 0x70).await;
}

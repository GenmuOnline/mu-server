//! The listening socket closes before the countdown. Connected players stay until it ends.

use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use protocol::{ClientLayer, Plain, TextEncoding};
use runtime::{Connections, Limits, Service, Stats, Transport};
use tokio::net::{TcpListener, TcpSocket};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{error, info};

use crate::config::{Config, countdown_notice};
use crate::protocol_trace;
use crate::session::{Clients, Services};

pub(super) struct Server {
    clients: Clients,
    trace: Option<protocol_trace::Console>,
    pub(super) presence: crate::presence::Presence,
    accepting: CancellationToken,
    shutdown: CancellationToken,
    listener: Option<JoinHandle<Connections>>,
    draining: Option<Connections>,
    write_timeout: Duration,
    database_timeout: Duration,
}

fn listen(address: SocketAddr, backlog: NonZeroU32) -> std::io::Result<TcpListener> {
    let socket = match address {
        SocketAddr::V4(_) => TcpSocket::new_v4()?,
        SocketAddr::V6(_) => TcpSocket::new_v6()?,
    };
    // On Windows SO_REUSEADDR can also take over an active listener.
    #[cfg(not(windows))]
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    socket.listen(backlog.get())
}

impl Server {
    pub(super) fn start(config: &Config, services: Services, stats: Stats) -> std::io::Result<Self> {
        let socket = listen(config.client.listen, config.limits.listen_backlog)?;
        let trace = protocol_trace::Console::new(config);
        let clients = Clients::new(trace.is_some());
        let accepting = services.accepting.clone();
        let shutdown = CancellationToken::new();
        let services = Arc::new(services);
        let presence = services.presence.clone();
        let connected = clients.clone();
        let service = Service {
            transport: Transport {
                layer: layer(config.client.obfuscation),
                encrypted: true,
            },
            limits: Limits::from(&config.limits),
            stats,
        };
        let listener = tokio::spawn(runtime::accept_until(
            socket,
            service,
            move |address, outbox| connected.connect(address.ip(), outbox, services.clone()),
            accepting.clone(),
            shutdown.clone(),
        ));
        info!(
            address = %config.client.listen,
            requested_backlog = config.limits.listen_backlog.get(),
            "listening for game clients"
        );
        Ok(Self {
            clients,
            trace,
            presence,
            accepting,
            shutdown,
            listener: Some(listener),
            draining: None,
            write_timeout: Duration::from_secs(config.limits.write_seconds),
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
        })
    }

    pub(super) async fn trace(&mut self, order: protocol_trace::Command) -> String {
        match &mut self.trace {
            Some(console) => console.execute(order, &self.clients).await,
            None => "protocol trace is disabled; configure [protocol_trace] and restart".to_owned(),
        }
    }

    pub(super) async fn stop_accepting(&mut self) {
        self.accepting.cancel();
        if let Some(task) = self.listener.take() {
            match task.await {
                Ok(connections) => self.draining = Some(connections),
                Err(problem) => error!(%problem, "the world listener stopped unexpectedly"),
            }
        }
    }

    pub(super) fn announce(&self, template: &str, seconds: u64, encoding: TextEncoding) {
        match countdown_notice(template, seconds).write(encoding) {
            Ok(packet) => {
                for outbox in self.clients.outboxes() {
                    let _ = outbox.push(packet.clone());
                }
            }
            Err(problem) => error!(%problem, "cannot send the shutdown notice"),
        }
    }

    pub(super) async fn stop(mut self, timeout: Duration) {
        self.stop_accepting().await;
        for outbox in self.clients.outboxes() {
            outbox.close();
        }
        if let Some(connections) = self.draining.take() {
            let drained = connections.wait();
            tokio::pin!(drained);
            let before_cleanup = timeout.saturating_sub(self.database_timeout);
            if tokio::time::timeout(before_cleanup.min(self.write_timeout), &mut drained)
                .await
                .is_err()
            {
                self.shutdown.cancel();
                drained.await;
            }
        }
        self.presence.shutdown().await;
        self.close_trace().await;
    }

    async fn close_trace(&self) {
        if let Some(trace) = &self.trace
            && tokio::time::timeout(self.write_timeout, trace.close()).await.is_err()
        {
            tracing::warn!("protocol trace did not flush before shutdown");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shutdown.cancel();
    }
}

#[cfg(feature = "obfuscation")]
fn layer(enabled: bool) -> Arc<dyn ClientLayer> {
    if enabled {
        Arc::new(obfuscation::GameLayer)
    } else {
        Arc::new(Plain)
    }
}

#[cfg(not(feature = "obfuscation"))]
fn layer(_enabled: bool) -> Arc<dyn ClientLayer> {
    Arc::new(Plain)
}

#[cfg(all(test, feature = "obfuscation"))]
pub(crate) mod tests {
    pub(crate) mod entry;

    use std::time::Duration;

    use storage::Database;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpStream;

    use super::*;
    use crate::config;

    #[sqlx::test]
    async fn a_blocked_writer_leaves_time_for_the_registry_to_clean_up(pool: sqlx::PgPool) {
        let mut config = example().unwrap();
        config.shutdown.timeout_seconds = 1.try_into().unwrap();
        check_cleanup_time(pool, config.shutdown.timeout_seconds.get(), config)
            .await
            .unwrap();
    }

    #[sqlx::test]
    async fn a_blocked_writer_leaves_time_for_cleanup_with_a_shorter_crash_deadline(pool: sqlx::PgPool) {
        let mut config = example().unwrap();
        config.supervision.crash_drain_seconds = 1.try_into().unwrap();
        check_cleanup_time(pool, config.supervision.crash_drain_seconds.get(), config)
            .await
            .unwrap();
    }

    fn example() -> Result<Config, config::ConfigError> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        config::load(&file)
    }

    pub(crate) async fn announced_world(
        pool: &sqlx::PgPool,
        config: &Config,
    ) -> Result<(Database, storage::RunId), Box<dyn std::error::Error>> {
        let base = std::env::var("DATABASE_URL")?;
        let (server, _) = base.rsplit_once('/').ok_or("invalid test database URL")?;
        let url = format!(
            "{server}/{}",
            pool.connect_options()
                .get_database()
                .ok_or("missing test database name")?
        );
        let database = Database::connect(&url, (&config.database).into()).await?;
        database.migrate().await?;
        let storage::Announcement::Started(run) =
            database.announce_world(&config.into(), Duration::from_secs(30)).await?
        else {
            panic!("a fresh world must be announced");
        };
        Ok((database, run))
    }

    async fn check_cleanup_time(
        pool: sqlx::PgPool,
        seconds: u64,
        mut config: Config,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let address = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?;
        config.client.listen = address;
        config.client.obfuscation = false;
        config.limits.outbox_bytes = 16 * 1024 * 1024;
        let (database, run) = announced_world(&pool, &config).await?;
        let mut generation = config.load_generation()?;
        let rules = crate::session::GameServices::prepare_rules(&config, &generation)?;
        let simulation = crate::simulation::Simulation::start(&config, &mut generation, rules.experience_rule())?;
        let game = Arc::new(crate::session::GameServices::new(
            &config,
            &generation,
            database.clone(),
            simulation.handle.clone(),
            rules,
        )?);
        let services = Services::new(
            &config,
            tokio::sync::watch::channel(crate::registry::Presence::CLOSED).0,
            database,
            (simulation.handle.clone(), run),
            game,
        );
        let server = Server::start(&config, services, Stats::default())?;
        let mut client = TcpStream::connect(address).await?;
        client.read_exact(&mut [0; 12]).await?;
        let packet =
            protocol::profiles::custom_1_02_09::game::Notice { text: "x".repeat(240) }.write(TextEncoding::Ascii)?;
        let outbox = server.clients.outboxes().pop().ok_or("missing client after greeting")?;
        for _ in 0..40_000 {
            outbox.push(packet.clone())?;
        }
        let stopped = tokio::time::timeout(Duration::from_millis(500), server.stop(Duration::from_secs(seconds))).await;
        assert!(
            stopped.is_ok(),
            "a pending write used the time reserved for the database"
        );
        assert!(outbox.is_closed());
        Ok(())
    }
}

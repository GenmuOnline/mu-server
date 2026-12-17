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
use crate::session::{Clients, Services};

pub(super) struct Server {
    clients: Clients,
    pub(super) presence: crate::presence::Presence,
    accepting: CancellationToken,
    shutdown: CancellationToken,
    listener: Option<JoinHandle<Connections>>,
    draining: Option<Connections>,
    drain_timeout: Duration,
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
        let clients = Clients::new();
        let accepting = CancellationToken::new();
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
        let before_cleanup = config
            .shutdown
            .timeout_seconds
            .get()
            .saturating_sub(config.database.acquire_seconds.get());
        Ok(Self {
            clients,
            presence,
            accepting,
            shutdown,
            listener: Some(listener),
            draining: None,
            drain_timeout: Duration::from_secs(before_cleanup.min(config.limits.write_seconds)),
        })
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

    pub(super) async fn stop(mut self) {
        self.stop_accepting().await;
        for outbox in self.clients.outboxes() {
            outbox.close();
        }
        if let Some(connections) = self.draining.take() {
            let drained = connections.wait();
            tokio::pin!(drained);
            if tokio::time::timeout(self.drain_timeout, &mut drained).await.is_err() {
                self.shutdown.cancel();
                drained.await;
            }
        }
        self.presence.shutdown().await;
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
mod tests {
    use std::time::Duration;

    use storage::Database;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpStream;

    use super::*;
    use crate::config;

    #[sqlx::test]
    async fn a_blocked_writer_leaves_time_for_the_registry_to_clean_up(pool: sqlx::PgPool) {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        let mut config = config::load(&file).unwrap();
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        config.client.listen = address;
        config.client.obfuscation = false;
        config.shutdown.timeout_seconds = 1.try_into().unwrap();
        config.limits.outbox_bytes = 16 * 1024 * 1024;
        let base = std::env::var("DATABASE_URL").unwrap();
        let (server, _) = base.rsplit_once('/').unwrap();
        let url = format!("{server}/{}", pool.connect_options().get_database().unwrap());
        let database = Database::connect(&url, (&config.database).into()).await.unwrap();
        database.migrate().await.unwrap();
        let storage::Announcement::Started(run) = database
            .announce_world(&(&config).into(), Duration::from_secs(30))
            .await
            .unwrap()
        else {
            panic!("a fresh world must be announced");
        };
        let mut generation = config.load_generation().unwrap();
        let simulation = crate::simulation::Simulation::start(&config, &mut generation);
        let game = Arc::new(
            crate::session::GameServices::new(&config, &generation, database.clone(), simulation.handle.clone())
                .unwrap(),
        );
        let services = Services::new(
            &config,
            tokio::sync::watch::channel(crate::registry::Presence::CLOSED).0,
            database,
            (simulation.handle.clone(), run),
            game,
        );
        let server = Server::start(&config, services, Stats::default()).unwrap();
        let mut client = TcpStream::connect(address).await.unwrap();
        client.read_exact(&mut [0; 12]).await.unwrap();
        let packet = protocol::profiles::webzen_1_02i::game::Notice { text: "x".repeat(240) }
            .write(TextEncoding::Ascii)
            .unwrap();
        let outbox = server.clients.outboxes().pop().unwrap();
        for _ in 0..40_000 {
            outbox.push(packet.clone()).unwrap();
        }
        let stopped = tokio::time::timeout(Duration::from_millis(500), server.stop()).await;
        assert!(
            stopped.is_ok(),
            "a pending write used the time reserved for the database"
        );
        assert!(outbox.is_closed());
    }
}

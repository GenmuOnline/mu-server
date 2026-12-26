//! A short, operator-selected record of messages from one playing connection.

use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::ClientMessage;
use runtime::{CloseReason, ObserveOutput, WriteReport};
use serde::Deserialize;

use crate::config::Config;
use crate::session::Clients;

mod file;
mod message;

use file::Capture;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Settings {
    pub(crate) directory: PathBuf,
    pub(crate) seconds: NonZeroU32,
    pub(crate) max_bytes: NonZeroUsize,
    pub(crate) waiting_lines: NonZeroUsize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Start(String),
    Status,
    Stop,
}

#[derive(Clone)]
struct Labels {
    world: i16,
    profile: String,
    client_version: String,
}

impl Labels {
    fn header(&self) -> String {
        let build = option_env!("MU_BUILD_REVISION").unwrap_or(env!("CARGO_PKG_VERSION"));
        format!(
            "# world={} game_profile={:?} protocol=custom_1_02_09 client_version={:?} build={build:?}\n\
             elapsed_us\tdirection\tstatus\theader\topcode\tlength\tmessage\tfields\n",
            self.world, self.profile, self.client_version,
        )
    }
}

pub(super) struct Console {
    settings: Settings,
    labels: Labels,
    latest: Option<Arc<Capture>>,
}

impl Console {
    pub(super) fn new(config: &Config) -> Option<Self> {
        Some(Self {
            settings: config.protocol_trace.clone()?,
            labels: Labels {
                world: config.world.id,
                profile: config.world.game_profile.clone(),
                client_version: config.client.version.clone(),
            },
            latest: None,
        })
    }

    pub(super) async fn execute(&mut self, command: Command, clients: &Clients) -> String {
        match command {
            Command::Start(name) => self.start(&name, clients).await,
            Command::Status => self.status(),
            Command::Stop => {
                if let Some(capture) = &self.latest {
                    capture.stop("stopped by operator");
                }
                self.status()
            }
        }
    }

    pub(super) async fn close(&self) {
        if let Some(capture) = &self.latest {
            capture.stop("world stopped");
            capture.wait().await;
        }
    }

    fn status(&self) -> String {
        self.latest
            .as_ref()
            .map_or_else(|| "protocol trace idle".to_owned(), |capture| capture.status())
    }

    async fn start(&mut self, name: &str, clients: &Clients) -> String {
        if self.latest.as_ref().is_some_and(|capture| !capture.finished()) {
            return self.status();
        }
        let Some((peer, entry)) = clients.trace_target(name) else {
            return "no playing character by that name".to_owned();
        };
        let settings = self.settings.clone();
        let labels = self.labels.clone();
        let opened = tokio::task::spawn_blocking(move || Capture::start(&settings, &labels)).await;
        let capture = match opened {
            Ok(Ok(capture)) => capture,
            Ok(Err(error)) => return format!("cannot start protocol trace: {error}"),
            Err(error) => return format!("protocol trace setup ended: {error}"),
        };
        if !peer.attach(entry, Arc::clone(&capture)) {
            capture.stop("character left before the trace started");
        }
        self.latest = Some(capture);
        self.status()
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        if let Some(capture) = &self.latest {
            capture.stop("world stopped");
        }
    }
}

#[derive(Default)]
pub(super) struct Peer(Mutex<Player>);

#[derive(Default)]
struct Player {
    name: Option<String>,
    entry: u64,
    capture: Option<Arc<Capture>>,
}

impl Peer {
    fn player(&self) -> MutexGuard<'_, Player> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn entered(&self, name: &str) {
        let mut player = self.player();
        player.entry = player.entry.wrapping_add(1);
        player.name = Some(name.to_owned());
    }

    pub(super) fn left(&self, reason: &'static str) {
        let mut player = self.player();
        player.name = None;
        if let Some(capture) = player.capture.take() {
            capture.stop(reason);
        }
    }

    pub(super) fn entry_for(&self, name: &str) -> Option<u64> {
        let player = self.player();
        player
            .name
            .as_ref()
            .filter(|playing| playing.eq_ignore_ascii_case(name))?;
        Some(player.entry)
    }

    fn attach(&self, entry: u64, capture: Arc<Capture>) -> bool {
        let mut player = self.player();
        if player.name.is_none() || player.entry != entry {
            return false;
        }
        player.capture = Some(capture);
        true
    }

    fn capture(&self) -> Option<Arc<Capture>> {
        self.player()
            .capture
            .as_ref()
            .filter(|capture| capture.running())
            .cloned()
    }

    pub(super) fn received(&self, packet: &Packet, message: &ClientMessage, ignored: bool) {
        if let Some(capture) = self.capture()
            && let Some(message) = message::incoming(packet, message)
        {
            let elapsed = capture.started.elapsed().as_micros();
            let status = if ignored { "ignored" } else { "received" };
            capture.record(message.row(elapsed, "rx", status));
        }
    }
    pub(super) fn read_error(&self, packet: &Packet) {
        if let Some(capture) = self.capture()
            && let Some(message) = message::read_error(packet)
        {
            let elapsed = capture.started.elapsed().as_micros();
            capture.record(message.row(elapsed, "rx", "bad packet"));
        }
    }
}

impl ObserveOutput for Peer {
    fn writing(&self, packets: &[Packet]) -> Option<WriteReport> {
        let capture = self.capture()?;
        let writing_at = Instant::now();
        let messages: Vec<_> = packets.iter().filter_map(message::outgoing).collect();
        if messages.is_empty() {
            return None;
        }
        Some(Box::new(move |result: Result<(), CloseReason>| {
            let elapsed = writing_at.duration_since(capture.started).as_micros();
            let status = match result {
                Ok(()) => format!("written+{}us", writing_at.elapsed().as_micros()),
                Err(reason) => format!("write-failed:{}", reason.name()),
            };
            for message in messages {
                capture.record(message.row(elapsed, "tx", &status));
            }
        }))
    }
}

#[cfg(test)]
mod tests;

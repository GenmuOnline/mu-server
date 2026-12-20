//! What `mu-login` answers to each request of one client.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::connect::{
    ClientMessage, Hello, LauncherAccepted, LauncherVersion as OfferedLauncher, SelectWorld, WorldAddress, WorldList,
    WorldListWorld, read,
};
use protocol::{Packet, WorldCode};
use runtime::{CloseReason, Flow, Session};
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use crate::config::LauncherVersion;
use crate::directory::{Directory, Selection};

#[derive(Clone, Copy)]
struct ConnectionId(u64);

impl ConnectionId {
    fn next() -> Self {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        Self(NEXT_ID.fetch_add(1, Ordering::Relaxed))
    }
}

impl fmt::Display for ConnectionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

struct Loads<'a>(&'a [WorldListWorld]);

impl fmt::Display for Loads<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.0.is_empty() {
            return f.write_str("empty");
        }
        for (index, world) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_str(", ")?;
            }
            write!(f, "{}={}", world.code.number(), world.load)?;
        }
        Ok(())
    }
}

pub struct LoginSession {
    connection_id: ConnectionId,
    requests: u64,
    startup: Option<CancellationToken>,
    #[cfg(feature = "panel")]
    traffic: Option<crate::panel::Traffic>,
    directory: watch::Receiver<Arc<Directory>>,
    launcher: LauncherVersion,
}

impl LoginSession {
    pub fn new(directory: watch::Receiver<Arc<Directory>>, launcher: LauncherVersion) -> Self {
        Self {
            connection_id: ConnectionId::next(),
            requests: 0,
            startup: None,
            #[cfg(feature = "panel")]
            traffic: None,
            directory,
            launcher,
        }
    }

    #[cfg(feature = "panel")]
    pub(crate) fn with_traffic(mut self, traffic: crate::panel::Traffic) -> Self {
        self.traffic = Some(traffic);
        self
    }

    pub(crate) fn with_startup(mut self, ready: Option<CancellationToken>) -> Self {
        self.startup = ready;
        self
    }

    async fn answer(&mut self, request: ClientMessage) -> Flow {
        match request {
            ClientMessage::LauncherVersion(offered) => self.check_launcher(&offered),
            ClientMessage::WorldListRequest(_) => {
                self.requests = self.requests.saturating_add(1);
                if let Some(ready) = self.startup.take().filter(|ready| !ready.is_cancelled()) {
                    self.note_pending();
                    ready.cancelled().await;
                }
                self.list_worlds()
            }
            ClientMessage::SelectWorld(choice) => self.select_world(&choice),
        }
    }

    fn check_launcher(&self, offered: &OfferedLauncher) -> Flow {
        let OfferedLauncher { major, minor, patch } = *offered;
        if (LauncherVersion { major, minor, patch }) == self.launcher {
            reply(LauncherAccepted.write())
        } else {
            debug!(major, minor, patch, "another launcher version");
            Flow::Close(CloseReason::Refused)
        }
    }

    fn note_pending(&self) {
        debug!(
            connection_id = self.connection_id.0,
            request = self.requests,
            "world list pending"
        );
        #[cfg(feature = "panel")]
        if let Some(traffic) = &self.traffic {
            traffic.record("F4 02", || format!("#{}/{} pending", self.connection_id, self.requests));
        }
    }

    fn list_worlds(&self) -> Flow {
        let directory = Arc::clone(&self.directory.borrow());
        let worlds = directory.entries();
        let loads = std::cell::LazyCell::new(|| Loads(&worlds).to_string());
        debug!(
            connection_id = self.connection_id.0,
            request = self.requests,
            age_ms = directory.age_ms(),
            loads = %*loads,
            "world list requested"
        );
        #[cfg(feature = "panel")]
        if let Some(traffic) = &self.traffic {
            traffic.record("F4 02", || {
                format!("#{}/{} {}", self.connection_id, self.requests, *loads)
            });
        }
        reply(WorldList { worlds }.write())
    }

    fn select_world(&self, choice: &SelectWorld) -> Flow {
        let selection = self.directory.borrow().select(choice.code);
        #[cfg(feature = "panel")]
        if let Some(traffic) = &self.traffic {
            traffic.record("F4 03", || {
                let result = match selection {
                    Selection::Address { .. } => "ready",
                    Selection::Unavailable => "unavailable",
                };
                format!("#{} {} {result}", self.connection_id, choice.code.number())
            });
        }
        answer_selection(self.connection_id, choice.code, selection)
    }
}

fn answer_selection(connection_id: ConnectionId, code: WorldCode, selection: Selection) -> Flow {
    match selection {
        Selection::Address { host, port } => give_address(connection_id, code, host, port),
        Selection::Unavailable => ignore_unavailable(connection_id, code),
    }
}

fn give_address(connection_id: ConnectionId, code: WorldCode, host: String, port: u16) -> Flow {
    debug!(
        connection_id = connection_id.0,
        world = code.number(),
        "gave the address of the world"
    );
    reply(WorldAddress { host, port }.write())
}

fn ignore_unavailable(connection_id: ConnectionId, code: WorldCode) -> Flow {
    debug!(
        connection_id = connection_id.0,
        world = code.number(),
        "the world cannot be chosen"
    );
    Flow::Ignore
}

// The configuration rejects every reply that cannot be written, so a failure here is a bug.
fn reply(written: Result<Packet, WriteError>) -> Flow {
    match written {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(error) => {
            warn!(%error, "cannot write a reply");
            Flow::Ignore
        }
    }
}

impl Session for LoginSession {
    fn cancel_on_disconnect(&self) -> bool {
        self.startup.as_ref().is_some_and(|ready| !ready.is_cancelled())
    }

    fn greeting(&mut self) -> Vec<Packet> {
        Hello.write().into_iter().collect()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        match read(&packet) {
            Ok(Some(request)) => self.answer(request).await,
            Ok(None) => Flow::Ignore,
            Err(error) => {
                debug!(%error, "bad packet");
                Flow::Close(CloseReason::BadPacket)
            }
        }
    }
}

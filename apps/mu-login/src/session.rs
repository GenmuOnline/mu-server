//! What `mu-login` answers to each request of one client.

use std::sync::Arc;

use protocol::Packet;
use protocol::login::{Reply, Request, read_request, write_reply};
use runtime::{CloseReason, Flow, Session};
use tokio::sync::watch;
use tracing::debug;

use crate::config::LauncherVersion;
use crate::directory::{Directory, Selection};

pub struct LoginSession {
    directory: watch::Receiver<Arc<Directory>>,
    launcher: LauncherVersion,
}

impl LoginSession {
    pub fn new(directory: watch::Receiver<Arc<Directory>>, launcher: LauncherVersion) -> Self {
        Self { directory, launcher }
    }

    fn answer(&self, request: Request) -> Flow {
        match request {
            Request::LauncherVersion { major, minor, patch } => self.check_launcher(major, minor, patch),
            Request::WorldList => self.list_worlds(),
            Request::SelectWorld { code } => self.select_world(code),
        }
    }

    fn check_launcher(&self, major: u8, minor: u8, patch: u8) -> Flow {
        let offered = LauncherVersion { major, minor, patch };
        if offered == self.launcher {
            reply(&Reply::LauncherAccepted)
        } else {
            Flow::Close(CloseReason::LauncherVersion)
        }
    }

    fn list_worlds(&self) -> Flow {
        let entries = self.directory.borrow().entries();
        if entries.is_empty() {
            return Flow::Ignore;
        }
        reply(&Reply::WorldList(entries))
    }

    fn select_world(&self, code: u16) -> Flow {
        let selection = self.directory.borrow().select(code);
        match selection {
            Selection::Address { host, port } => {
                debug!(world = code, "gave the address of the world");
                reply(&Reply::WorldAddress { host, port })
            }
            Selection::Unavailable => {
                debug!(world = code, "the world cannot be chosen");
                Flow::Ignore
            }
        }
    }
}

// Only a host over 15 bytes can fail to be written, and the configuration rejects it.
fn reply(reply: &Reply) -> Flow {
    write_reply(reply).map_or(Flow::Ignore, |packet| Flow::Reply(vec![packet]))
}

impl Session for LoginSession {
    fn greeting(&mut self) -> Vec<Packet> {
        write_reply(&Reply::Hello).into_iter().collect()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        match read_request(&packet) {
            Ok(Some(request)) => self.answer(request),
            Ok(None) => Flow::Ignore,
            Err(_) => Flow::Close(CloseReason::BadPacket),
        }
    }
}

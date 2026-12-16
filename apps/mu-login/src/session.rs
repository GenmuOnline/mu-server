//! What `mu-login` answers to each request of one client.

use std::sync::Arc;

use protocol::Packet;
use protocol::login::{Reply, Request, read_request, write_reply};
use runtime::{CloseReason, Flow, Session};
use tokio::sync::watch;
use tracing::{debug, warn};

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
            debug!(major, minor, patch, "another launcher version");
            Flow::Close(CloseReason::Refused)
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
        answer_selection(code, selection)
    }
}

fn answer_selection(code: u16, selection: Selection) -> Flow {
    match selection {
        Selection::Address { host, port } => give_address(code, host, port),
        Selection::Unavailable => ignore_unavailable(code),
    }
}

fn give_address(code: u16, host: String, port: u16) -> Flow {
    debug!(world = code, "gave the address of the world");
    reply(&Reply::WorldAddress { host, port })
}

fn ignore_unavailable(code: u16) -> Flow {
    debug!(world = code, "the world cannot be chosen");
    Flow::Ignore
}

// The configuration rejects every reply that cannot be written, so a failure here is a bug.
fn reply(reply: &Reply) -> Flow {
    match write_reply(reply) {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(error) => {
            warn!(%error, "cannot write a reply");
            Flow::Ignore
        }
    }
}

impl Session for LoginSession {
    fn greeting(&mut self) -> Vec<Packet> {
        write_reply(&Reply::Hello).into_iter().collect()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        match read_request(&packet) {
            Ok(Some(request)) => self.answer(request),
            Ok(None) => Flow::Ignore,
            Err(error) => {
                debug!(%error, "bad packet");
                Flow::Close(CloseReason::BadPacket)
            }
        }
    }
}

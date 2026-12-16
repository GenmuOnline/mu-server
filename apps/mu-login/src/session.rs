//! What `mu-login` answers to each request of one client.

use std::sync::Arc;

use protocol::profiles::WriteError;
use protocol::profiles::webzen_1_02i::connect::{
    ClientMessage, Hello, LauncherAccepted, LauncherVersion as OfferedLauncher, SelectWorld, WorldAddress, WorldList,
    read,
};
use protocol::{Packet, WorldCode};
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

    fn answer(&self, request: ClientMessage) -> Flow {
        match request {
            ClientMessage::LauncherVersion(offered) => self.check_launcher(&offered),
            ClientMessage::WorldListRequest(_) => self.list_worlds(),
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

    fn list_worlds(&self) -> Flow {
        let worlds = self.directory.borrow().entries();
        if worlds.is_empty() {
            return Flow::Ignore;
        }
        reply(WorldList { worlds }.write())
    }

    fn select_world(&self, choice: &SelectWorld) -> Flow {
        let selection = self.directory.borrow().select(choice.code);
        answer_selection(choice.code, selection)
    }
}

fn answer_selection(code: WorldCode, selection: Selection) -> Flow {
    match selection {
        Selection::Address { host, port } => give_address(code, host, port),
        Selection::Unavailable => ignore_unavailable(code),
    }
}

fn give_address(code: WorldCode, host: String, port: u16) -> Flow {
    debug!(world = code.number(), "gave the address of the world");
    reply(WorldAddress { host, port }.write())
}

fn ignore_unavailable(code: WorldCode) -> Flow {
    debug!(world = code.number(), "the world cannot be chosen");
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
    fn greeting(&mut self) -> Vec<Packet> {
        Hello.write().into_iter().collect()
    }

    async fn handle(&mut self, packet: Packet) -> Flow {
        match read(&packet) {
            Ok(Some(request)) => self.answer(request),
            Ok(None) => Flow::Ignore,
            Err(error) => {
                debug!(%error, "bad packet");
                Flow::Close(CloseReason::BadPacket)
            }
        }
    }
}

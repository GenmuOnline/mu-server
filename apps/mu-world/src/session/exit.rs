use protocol::profiles::webzen_1_02i::game::{ClientMessage, CloseResult};
use runtime::{CloseReason, Flow};
use tokio::time::Instant;
use tracing::error;

use super::{GameSession, State};

#[derive(Default)]
pub(super) enum Exit {
    #[default]
    None,
    Pending {
        deadline: Instant,
        mode: u8,
    },
    Returning,
}

impl Exit {
    pub(super) fn deadline(&self) -> Option<Instant> {
        match self {
            Self::Pending { deadline, .. } => Some(*deadline),
            _ => None,
        }
    }

    pub(super) fn in_flight(&self, message: &ClientMessage) -> bool {
        matches!(self, Self::Returning)
            && matches!(
                message,
                ClientMessage::Walk(_) | ClientMessage::CloseRequest(_) | ClientMessage::SaveClientSettings(_)
            )
    }
}

impl GameSession {
    pub(super) fn request_exit(&mut self, mode: u8) -> Flow {
        if !matches!(self.state, State::LoggedIn(_, _, Some(_))) || mode > 2 {
            return Flow::Close(CloseReason::BadPacket);
        }
        if self.exit.deadline().is_none() {
            self.exit = Exit::Pending {
                deadline: Instant::now() + self.services.leave_delay,
                mode,
            };
        }
        Flow::Reply(Vec::new())
    }

    pub(super) async fn complete_exit(&mut self) -> Flow {
        let Exit::Pending { mode, .. } = std::mem::take(&mut self.exit) else {
            return Flow::Ignore;
        };
        let State::LoggedIn(presence, _, playing) = &mut self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let Ok(response) = (CloseResult { result: mode }).write() else {
            return Flow::Close(CloseReason::CannotSend);
        };
        let keep_session = mode == 1;
        match presence.leave_world(response, keep_session).await {
            Ok(true) if keep_session => {
                *playing = None;
                self.exit = Exit::Returning;
                Flow::Reply(Vec::new())
            }
            Ok(true) => {
                self.outbox.close();
                Flow::Close(CloseReason::Ended)
            }
            Ok(false) => Flow::Close(CloseReason::Refused),
            Err(problem) => {
                error!(%problem, "cannot finish leaving the world");
                if let Ok(notice) = self.services.login.database_notice() {
                    let _ = self.outbox.push(notice);
                }
                Flow::Close(CloseReason::Refused)
            }
        }
    }
}

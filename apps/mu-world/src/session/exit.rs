use protocol::profiles::webzen_1_02i::game::CloseResult;
use runtime::{CloseReason, Flow};
use tokio::time::Instant;
use tracing::error;

use super::{GameSession, State};

pub(super) struct PendingExit {
    pub(super) deadline: Instant,
    mode: u8,
}

impl GameSession {
    pub(super) fn request_exit(&mut self, mode: u8) -> Flow {
        if !matches!(self.state, State::LoggedIn(_, _, Some(_))) || mode > 2 {
            return Flow::Close(CloseReason::BadPacket);
        }
        self.exit.get_or_insert_with(|| PendingExit {
            deadline: Instant::now() + self.services.leave_delay,
            mode,
        });
        Flow::Reply(Vec::new())
    }

    pub(super) async fn complete_exit(&mut self) -> Flow {
        let Some(exit) = self.exit.take() else {
            return Flow::Ignore;
        };
        let State::LoggedIn(presence, _, playing) = &mut self.state else {
            return Flow::Close(CloseReason::BadPacket);
        };
        let Ok(response) = (CloseResult { result: exit.mode }).write() else {
            return Flow::Close(CloseReason::CannotSend);
        };
        if exit.mode == 1 {
            match presence.leave_world().await {
                Ok(true) => {
                    *playing = None;
                    return Flow::Reply(vec![response]);
                }
                Ok(false) => return Flow::Close(CloseReason::Refused),
                Err(problem) => {
                    error!(%problem, "cannot return to character selection");
                    return Flow::Close(CloseReason::Refused);
                }
            }
        }
        presence.end_session().await;
        if self.outbox.push(response).is_err() {
            return Flow::Close(CloseReason::CannotSend);
        }
        self.outbox.close();
        Flow::Close(CloseReason::Ended)
    }
}

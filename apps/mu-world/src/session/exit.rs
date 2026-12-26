use std::sync::Arc;
use std::time::Duration;

use protocol::TextEncoding;
use protocol::profiles::custom_1_02_09::game::{ClientMessage, CloseResult};
use runtime::{CloseReason, Flow, Outbox};
use tokio::time::{Instant, sleep_until};
use tokio_util::task::AbortOnDropHandle;
use tracing::error;

use super::{GameSession, Services, State};
use crate::config::countdown_notice;

#[derive(Default)]
pub(super) enum Exit {
    #[default]
    None,
    Pending {
        deadline: Instant,
        mode: u8,
        _notices: AbortOnDropHandle<()>,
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
                ClientMessage::ActionRequest(_)
                    | ClientMessage::Attack(_)
                    | ClientMessage::SkillAttack(_)
                    | ClientMessage::AreaSkill(_)
                    | ClientMessage::AreaSkillHits(_)
                    | ClientMessage::MoveItem(_)
                    | ClientMessage::UseItem(_)
                    | ClientMessage::DropItem(_)
                    | ClientMessage::AddStatPoint(_)
                    | ClientMessage::PickUpItem(_)
                    | ClientMessage::Walk(_)
                    | ClientMessage::Teleport(_)
                    | ClientMessage::CloseRequest(_)
                    | ClientMessage::SaveClientSettings(_)
            )
    }
}

impl GameSession {
    pub(super) fn request_exit(&mut self, mode: u8) -> Flow {
        if !matches!(self.state, State::LoggedIn(_, _, Some(_))) || mode > 2 {
            return Flow::Close(CloseReason::BadPacket);
        }
        if self.exit.deadline().is_some() {
            return Flow::Reply(Vec::new());
        }
        let seconds = self.services.leave_delay.as_secs();
        let deadline = Instant::now() + self.services.leave_delay;
        if !send_notice(
            &self.outbox,
            &self.services.leave_notice,
            self.services.encoding,
            seconds,
        ) {
            return Flow::Close(CloseReason::CannotSend);
        }
        let notices = AbortOnDropHandle::new(tokio::spawn(announce_remaining(
            self.outbox.clone(),
            Arc::clone(&self.services),
            deadline,
            seconds,
        )));
        self.exit = Exit::Pending {
            deadline,
            mode,
            _notices: notices,
        };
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
        let _request = presence.handling_character_request();
        match presence.leave_world(response, keep_session).await {
            Ok(true) if keep_session => {
                *playing = None;
                if let Some(peer) = &self.trace {
                    peer.left("character left");
                }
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

async fn announce_remaining(outbox: Outbox, services: Arc<Services>, deadline: Instant, mut seconds: u64) {
    // Let the countdown advance even while the session is saving client settings.
    while seconds > 1 {
        sleep_until(deadline - Duration::from_secs(seconds - 1)).await;
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() != 0);
        if !send_notice(&outbox, &services.leave_notice, services.encoding, seconds) {
            break;
        }
    }
}

fn send_notice(outbox: &Outbox, template: &str, encoding: TextEncoding, seconds: u64) -> bool {
    match countdown_notice(template, seconds).write(encoding) {
        Ok(packet) => outbox.push(packet).is_ok(),
        Err(problem) => {
            error!(%problem, "cannot send the exit countdown");
            false
        }
    }
}

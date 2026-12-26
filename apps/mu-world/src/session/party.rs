//! Turns the party requests of a playing character into orders for the world.

use protocol::profiles::custom_1_02_09::game::ClientMessage;
use runtime::Flow;

use super::{GameSession, State};
use crate::world_thread::PartyAction;

impl GameSession {
    /// The world answers on its own, so the session has nothing to reply.
    pub(super) fn party_message(&self, message: &ClientMessage) -> Flow {
        let action = match message {
            ClientMessage::PartyRequest(request) => PartyAction::Invite(request.target),
            ClientMessage::PartyAnswer(request) if request.answer <= 1 => PartyAction::Answer {
                inviter: request.inviter,
                accept: request.answer == 1,
            },
            ClientMessage::PartyListRequest(_) => PartyAction::List,
            ClientMessage::PartyLeave(request) => PartyAction::Leave(request.slot),
            _ => return Flow::Ignore,
        };
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let commits = matches!(
            action,
            PartyAction::Invite(_) | PartyAction::Answer { accept: true, .. }
        );
        if commits && self.exit.deadline().is_some() {
            return Flow::Ignore;
        }
        let world = &self.services.game.playing.world;
        // It only fails once the world has stopped, which closes the connection anyway.
        let _ = world.party(playing.player, slot.index(), self.outbox.clone(), action);
        Flow::Ignore
    }
}

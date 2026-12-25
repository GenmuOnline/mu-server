//! Turns the party requests of a playing character into orders for the world.

use protocol::profiles::custom_1_02_09::game::ClientMessage;
use runtime::{CloseReason, Flow};

use super::{GameSession, State};
use crate::world_thread::PartyAction;

impl GameSession {
    /// Takes what no other dispatch claimed: a message that is not about parties closes the connection.
    ///
    /// The world answers on its own, so the session has nothing to reply.
    pub(super) fn party_message(&self, message: &ClientMessage) -> Flow {
        let action = match message {
            ClientMessage::PartyRequest(request) => PartyAction::Invite(request.target),
            ClientMessage::PartyAnswer(request) if request.answer <= 1 => PartyAction::Answer {
                inviter: request.inviter,
                accept: request.answer == 1,
            },
            ClientMessage::PartyAnswer(_) => return Flow::Ignore,
            ClientMessage::PartyListRequest(_) => PartyAction::List,
            ClientMessage::PartyLeave(request) => PartyAction::Leave(request.slot),
            _ => return Flow::Close(CloseReason::BadPacket),
        };
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let world = &self.services.game.playing.world;
        // It only fails once the world has stopped, which closes the connection anyway.
        let _ = world.party(playing.player, slot.index(), self.outbox.clone(), action);
        Flow::Ignore
    }
}

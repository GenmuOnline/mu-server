//! Turns the party requests of a playing character into orders for the world.

use protocol::profiles::custom_1_02_09::game::ClientMessage;
use runtime::Flow;

use super::{GameSession, State};
use crate::world_thread::PartyAction;

impl GameSession {
    /// The world answers on its own, so the session has nothing to reply.
    pub(super) async fn party_message(&self, message: ClientMessage) -> Flow {
        let (State::LoggedIn(_, _, Some(playing)), Some(slot)) = (&self.state, &self.slot) else {
            return Flow::Ignore;
        };
        let Some(action) = action_of(&message) else {
            return Flow::Ignore;
        };
        let world = &self.services.game.playing.world;
        // It only fails once the world has stopped, which closes the connection anyway.
        let _ = world
            .party(playing.player, slot.index(), self.outbox.clone(), action)
            .await;
        Flow::Ignore
    }
}

fn action_of(message: &ClientMessage) -> Option<PartyAction> {
    match message {
        ClientMessage::PartyRequest(request) => Some(PartyAction::Invite(request.target)),
        ClientMessage::PartyAnswer(request) if request.answer <= 1 => Some(PartyAction::Answer {
            inviter: request.inviter,
            accept: request.answer == 1,
        }),
        ClientMessage::PartyListRequest(_) => Some(PartyAction::List),
        ClientMessage::PartyLeave(request) => Some(PartyAction::Leave(request.slot)),
        _ => None,
    }
}

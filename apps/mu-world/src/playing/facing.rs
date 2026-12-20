use protocol::profiles::custom_1_02_09::game::ActionRequest;
use runtime::{CloseReason, Flow};

use super::{Playing, PlayingService};
use crate::presence::PresenceSession;
use crate::profile::{STANDING_TURN_ACTION, direction};
use crate::world_thread::ToWorld;

impl PlayingService {
    pub(crate) async fn turn(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        request: ActionRequest,
    ) -> Flow {
        if request.action != STANDING_TURN_ACTION {
            return Flow::Ignore;
        }
        let Some(facing) = direction(request.facing) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        if !presence.admit_turn(playing.player).await {
            return Flow::Ignore;
        }
        tracing::debug!(
            player_index = index,
            facing = request.facing,
            "received standing turn request"
        );
        match self.world.send(ToWorld::TurnFrom {
            player: playing.player,
            player_index: index,
            facing,
        }) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }
}

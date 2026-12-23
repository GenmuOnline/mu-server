use std::time::Instant;

use protocol::profiles::custom_1_02_09::game::Attack;
use runtime::{CloseReason, Flow};

use super::{Playing, PlayingService};
use crate::presence::PresenceSession;
use crate::profile::direction;
use crate::world_thread::{AttackRequest, ToWorld};

/// The action the 1.02i client sends with every basic attack.
const ATTACK_ACTION: u8 = 0x78;

impl PlayingService {
    pub(crate) async fn attack(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        request: Attack,
    ) -> Flow {
        // Before any wait, so that the pace measures arrivals.
        let received = Instant::now();
        if request.action != ATTACK_ACTION {
            return Flow::Ignore;
        }
        let Some(facing) = direction(request.facing) else {
            return Flow::Close(CloseReason::BadPacket);
        };
        // An attack turns the player, so it needs what a standing turn needs.
        if !presence.admit_turn(playing.player).await {
            return Flow::Ignore;
        }
        let world = self.world.clone();
        let attack = AttackRequest {
            player: playing.player,
            player_index: index,
            target: request.target,
            action: request.action,
            facing,
            received,
            aimed: None,
            emptied: None,
        };
        let swing = move |aimed, emptied| {
            world.send(ToWorld::Attack(AttackRequest {
                aimed,
                emptied,
                ..attack
            }))
        };
        match presence.shoot(index, request.target, swing).await {
            Some(Err(_)) => Flow::Close(CloseReason::Shutdown),
            Some(Ok(())) | None => Flow::Reply(Vec::new()),
        }
    }
}

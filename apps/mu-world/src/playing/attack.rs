use std::time::Instant;

use game::Cell;
use game::skills::SkillKey;
use protocol::profiles::custom_1_02_09::game::{AreaSkill, AreaSkillHits, Attack, SkillAttack};
use runtime::{CloseReason, Flow};

use super::{Playing, PlayingService};
use crate::presence::PresenceSession;
use crate::profile::direction;
use crate::world_thread::{AreaOrder, AreaRequest, AttackRequest, CastRequest, ToWorld};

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

    /// The world decides whether the skill can be cast; a refusal tells the client nothing.
    pub(crate) async fn cast(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        request: SkillAttack,
    ) -> Flow {
        // Before any wait, so that the pace measures arrivals.
        let received = Instant::now();
        if !presence.admit_turn(playing.player).await {
            return Flow::Ignore;
        }
        let cast = CastRequest {
            player: playing.player,
            player_index: index,
            skill: self.skill_key(request.skill),
            target: request.target,
            received,
        };
        self.send_skill(ToWorld::Cast(cast))
    }

    pub(crate) async fn announce_area(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        request: AreaSkill,
    ) -> Flow {
        let order = AreaOrder::Announce {
            skill: self.skill_key(request.skill),
            cell: Cell {
                x: request.x,
                y: request.y,
            },
            heading: request.heading,
        };
        self.area_order(presence, (playing, index), order).await
    }

    pub(crate) async fn area_hits(
        &self,
        presence: &PresenceSession,
        playing: &Playing,
        index: u16,
        request: AreaSkillHits,
    ) -> Flow {
        let order = AreaOrder::Hits {
            skill: self.skill_key(request.skill),
            targets: request.targets.iter().map(|target| target.key).collect(),
        };
        self.area_order(presence, (playing, index), order).await
    }

    async fn area_order(
        &self,
        presence: &PresenceSession,
        (playing, index): (&Playing, u16),
        order: AreaOrder,
    ) -> Flow {
        // Before any wait, so that the pace measures arrivals.
        let received = Instant::now();
        if !presence.admit_turn(playing.player).await {
            return Flow::Ignore;
        }
        self.send_skill(ToWorld::Area(AreaRequest {
            player: playing.player,
            player_index: index,
            order,
            received,
        }))
    }

    /// The client's number stops here; the world only hears the key.
    fn skill_key(&self, number: u8) -> Option<SkillKey> {
        let skill = self.intro.skills.catalog.by_client_number(number);
        skill.map(|kind| kind.key.clone())
    }

    fn send_skill(&self, message: ToWorld) -> Flow {
        match self.world.send(message) {
            Ok(()) => Flow::Reply(Vec::new()),
            Err(_) => Flow::Close(CloseReason::Shutdown),
        }
    }
}

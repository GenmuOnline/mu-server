use std::time::Instant;

use game::skills::SkillKey;
use game::{Cell, PlayerId, WeaponReach};
use protocol::profiles::custom_1_02_09::game::{AreaSkill, AreaSkillHits, Attack, SkillAttack};
use runtime::{CloseReason, Flow};

use super::{Playing, PlayingService};
use crate::presence::PresenceSession;
use crate::profile::direction;
use crate::world_thread::{
    AreaOrder, AreaRequest, Arming, AttackRequest, CastRequest, LooseRequest, ToWorld, WorldGone, WorldHandle,
};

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
        let (world, after) = (self.world.clone(), self.world.clone());
        let player = playing.player;
        let attack = AttackRequest {
            player: playing.player,
            player_index: index,
            target: request.target,
            action: request.action,
            facing,
            received,
            aimed: None,
            weapon: WeaponReach::Hand,
            projectile: None,
            hold: None,
            emptied: None,
        };
        let swing = move |aimed, (weapon, projectile), emptied, hold| {
            world.send(ToWorld::Attack(AttackRequest {
                aimed,
                weapon,
                projectile,
                emptied,
                hold,
                ..attack
            }))
        };
        let loose = move |projectile, emptied| {
            after.send(ToWorld::Loose(LooseRequest {
                player,
                player_index: index,
                emptied,
                projectile,
                announced: false,
            }))
        };
        match presence.shoot(index, request.target, swing, loose).await {
            Some(Err(_)) => Flow::Close(CloseReason::Shutdown),
            Some(Ok(())) | None => Flow::Reply(Vec::new()),
        }
    }

    /// The world checks the cast and shows a failed attempt when player combat rules refuse it.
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
        let send = move |world: &WorldHandle, arming: Arming| match arming.shot {
            Ok(None) => world.send(ToWorld::Cast(cast)),
            _ => world.send(ToWorld::ArmedCast { request: cast, arming }),
        };
        self.send_skill(presence, (playing.player, index), false, send).await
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
        let player = playing.player;
        let announced = matches!(order, AreaOrder::Announce { .. });
        let send = move |world: &WorldHandle, arming: Arming| {
            // Only an announcement spends; a list just tells what the hands hold.
            let held = arming.held.filter(|_| announced);
            world.send(ToWorld::Area(AreaRequest {
                player,
                player_index: index,
                order,
                arming: Arming { held, ..arming },
                received,
            }))
        };
        self.send_skill(presence, (player, index), announced, send).await
    }

    async fn send_skill(
        &self,
        presence: &PresenceSession,
        (player, index): (PlayerId, u16),
        announced: bool,
        send: impl FnOnce(&WorldHandle, Arming) -> Result<(), WorldGone> + Send + 'static,
    ) -> Flow {
        let (world, after) = (self.world.clone(), self.world.clone());
        let loose = move |projectile, emptied| {
            after.send(ToWorld::Loose(LooseRequest {
                player,
                player_index: index,
                emptied,
                projectile,
                announced,
            }))
        };
        match presence
            .shoot_skill(index, move |arming| send(&world, arming), loose)
            .await
        {
            Some(Err(_)) => Flow::Close(CloseReason::Shutdown),
            Some(Ok(())) | None => Flow::Reply(Vec::new()),
        }
    }

    /// The client's number stops here; the world only hears the key.
    fn skill_key(&self, number: u8) -> Option<SkillKey> {
        let skill = self.intro.skills.catalog.by_client_number(number);
        skill.map(|kind| kind.key.clone())
    }
}

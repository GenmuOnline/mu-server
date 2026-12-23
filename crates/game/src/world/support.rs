//! Support skills cast from one player on another.

use std::time::Duration;

use thiserror::Error;

use super::viewport::Subject;
use super::{PlayerId, World};
use crate::items::Requirements;
use crate::{Buff, Buffs, ClassKey, Support};

/// One support cast, with what the caller knows about the caster.
#[derive(Clone, Copy, Debug)]
pub struct SupportCast<'a> {
    /// Who casts.
    pub caster: PlayerId,
    /// Who receives; the caster themselves or another player.
    pub receiver: PlayerId,
    /// The skill's support.
    pub support: &'a Support,
    /// Stats of the caster.
    pub stats: Requirements,
    /// Level of the skill.
    pub skill_level: u8,
    /// Maximum life of the receiver from class, level and vitality alone, without gear or buffs.
    pub receiver_base_health: f32,
}

/// What an accepted support cast gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Aid {
    /// Life the caller has to give back to the receiver.
    Heal(u32),
    /// A buff now runs on the receiver, whose attributes have to be calculated again.
    Buffed,
}

/// Why a support cast did nothing, so that nothing is spent.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum SupportRefusal {
    /// The caster is dead or gone.
    #[error("the caster cannot act")]
    CasterDead,
    /// The receiver is dead.
    #[error("the receiver is dead")]
    ReceiverDead,
    /// The receiver is not on the caster's screen.
    #[error("the receiver is out of view")]
    OutOfView,
    /// The base health cannot be used.
    #[error("the base health is not a positive number")]
    NoBaseHealth,
    /// This support is only for the caster.
    #[error("the support is only for its caster")]
    OnlyOnSelf,
}

impl World {
    /// Checks who may receive the support, puts what lasts and says what it gives.
    pub fn support(&mut self, cast: SupportCast<'_>, now: Duration) -> Result<Aid, SupportRefusal> {
        let class = self.check_receiver(cast.caster, cast.receiver)?.clone();
        if cast.caster != cast.receiver && cast.support.only_on_self() {
            return Err(SupportRefusal::OnlyOnSelf);
        }
        match cast.support {
            Support::Heal(growth) => Ok(Aid::Heal(growth.truncated(cast.stats, cast.skill_level))),
            Support::RaiseDefense(raise) => {
                let points = raise.defense(cast.stats, cast.skill_level, &class);
                self.buff(cast.receiver, Buff::Defense(points), now.saturating_add(raise.lasting))
            }
            Support::RaiseDamage(raise) => {
                let points = raise.damage(cast.stats, cast.skill_level, &class);
                self.buff(cast.receiver, Buff::Damage(points), now.saturating_add(raise.lasting))
            }
            Support::Fortitude(fortitude) => {
                if !(cast.receiver_base_health.is_finite() && cast.receiver_base_health > 0.0) {
                    return Err(SupportRefusal::NoBaseHealth);
                }
                let points = fortitude.points(cast.stats, cast.receiver_base_health);
                let until = now.saturating_add(fortitude.lasting(cast.stats));
                self.buff(cast.receiver, Buff::Life(points), until)
            }
            Support::Barrier(barrier) => {
                let until = now.saturating_add(barrier.lasting(cast.stats));
                self.buff(cast.receiver, barrier.buff(cast.stats), until)
            }
            Support::Halving(halving) => {
                let buff = Buff::Halving(halving.damage_percent.into());
                self.buff(cast.receiver, buff, now.saturating_add(halving.lasting))
            }
            Support::CriticalIncrease(increase) => {
                let buff = Buff::LeftMaximum(increase.left_max_percent.into());
                self.buff(cast.receiver, buff, now.saturating_add(increase.lasting))
            }
        }
    }

    /// What is active on a player in the world.
    pub fn buffs(&self, player: PlayerId) -> Option<&Buffs> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        Some(&map.players.get(player)?.buffs)
    }

    /// Ends what is over on a player; true when their attributes changed.
    pub fn expire_buffs(&mut self, player: PlayerId, now: Duration) -> bool {
        self.player_mut(player).is_some_and(|player| player.buffs.expire(now))
    }

    fn buff(&mut self, receiver: PlayerId, buff: Buff, until: Duration) -> Result<Aid, SupportRefusal> {
        let player = self.player_mut(receiver).ok_or(SupportRefusal::OutOfView)?;
        player.buffs.put(buff, until);
        Ok(Aid::Buffed)
    }

    fn check_receiver(&self, caster: PlayerId, receiver: PlayerId) -> Result<&ClassKey, SupportRefusal> {
        let map = self
            .player_maps
            .get(caster)
            .and_then(|number| self.maps.get(number))
            .ok_or(SupportRefusal::CasterDead)?;
        let casting = map
            .players
            .get(caster)
            .filter(|player| !player.fallen)
            .ok_or(SupportRefusal::CasterDead)?;
        if caster != receiver && !casting.view.contains(Subject::Player(receiver)) {
            return Err(SupportRefusal::OutOfView);
        }
        let target = map.players.get(receiver).ok_or(SupportRefusal::OutOfView)?;
        if target.fallen {
            return Err(SupportRefusal::ReceiverDead);
        }
        Ok(&target.class)
    }
}

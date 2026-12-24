//! Support skills cast from one player on another.

use std::time::Duration;

use thiserror::Error;

use super::viewport::Subject;
use super::{PlayerId, World};
use crate::combat::buffs::Buff;
use crate::inventory::equipment::EquipmentItem;
use crate::items::Requirements;
use crate::{Buffs, ClassKey, Support};

/// One support cast, with what the caller knows about the caster.
#[derive(Clone, Copy, Debug)]
pub struct SupportCast<'a> {
    /// Who casts.
    pub caster: PlayerId,
    /// Who receives; the caster themselves or another player.
    pub receiver: PlayerId,
    /// Number of the skill, by which its end is told.
    pub skill: u8,
    /// The skill's support.
    pub support: &'a Support,
    /// Stats of the caster.
    pub stats: Requirements,
    /// Level of the skill.
    pub skill_level: u8,
    /// Maximum life of the receiver from class, level and vitality alone, without gear or buffs.
    pub receiver_base_health: f32,
    /// What the caster wears in the left hand, which the shield defense asks for.
    pub left_hand: Option<EquipmentItem<'a>>,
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
    /// The caster has no connection.
    #[error("the caster is disconnected")]
    CasterDisconnected,
    /// The receiver has no connection.
    #[error("the receiver is disconnected")]
    ReceiverDisconnected,
    /// The buff would be over as it starts.
    #[error("the support would last no time")]
    NoDuration,
    /// The shield defense needs a shield with its skill.
    #[error("the left hand holds no shield that can guard")]
    NoShield,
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
        let aid = match gift(&cast, &class)? {
            Gift::Heal(points) => Aid::Heal(points),
            Gift::Lasting(buff, lasting) => self.buff(&cast, buff, now, lasting)?,
        };
        if cast.support.ends_guard()
            && let Some(caster) = self.player_mut(cast.caster)
        {
            caster.buffs.end_guard();
        }
        Ok(aid)
    }

    /// What is active on a player in the world.
    pub fn buffs(&self, player: PlayerId) -> Option<&Buffs> {
        let map = self.maps.get(self.player_maps.get(player)?)?;
        Some(&map.players.get(player)?.buffs)
    }

    /// Ends what is over on a player and returns the skills that ended, so their attributes change.
    pub fn expire_buffs(&mut self, player: PlayerId, now: Duration) -> Vec<u8> {
        self.player_mut(player)
            .map_or_else(Vec::new, |player| player.buffs.expire(now))
    }

    fn buff(
        &mut self,
        cast: &SupportCast<'_>,
        buff: Buff,
        now: Duration,
        lasting: Duration,
    ) -> Result<Aid, SupportRefusal> {
        let until = now.checked_add(lasting).filter(|&until| until > now);
        let until = until.ok_or(SupportRefusal::NoDuration)?;
        let player = self.player_mut(cast.receiver).ok_or(SupportRefusal::OutOfView)?;
        player.buffs.put(cast.skill, buff, until);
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
        if !casting.connected {
            return Err(SupportRefusal::CasterDisconnected);
        }
        if caster != receiver && !casting.view.contains(Subject::Player(receiver)) {
            return Err(SupportRefusal::OutOfView);
        }
        let target = map.players.get(receiver).ok_or(SupportRefusal::OutOfView)?;
        if target.fallen {
            return Err(SupportRefusal::ReceiverDead);
        }
        if !target.connected {
            return Err(SupportRefusal::ReceiverDisconnected);
        }
        Ok(&target.class)
    }
}

/// What an admitted cast is worth, before anything changes.
enum Gift {
    Heal(u32),
    Lasting(Buff, Duration),
}

fn gift(cast: &SupportCast<'_>, receiver: &ClassKey) -> Result<Gift, SupportRefusal> {
    let (stats, level) = (cast.stats, cast.skill_level);
    Ok(match cast.support {
        Support::Heal(growth) => Gift::Heal(growth.truncated(stats, level)),
        Support::RaiseDefense(raise) => {
            Gift::Lasting(Buff::Defense(raise.defense(stats, level, receiver)), raise.lasting)
        }
        Support::RaiseDamage(raise) => Gift::Lasting(Buff::Damage(raise.damage(stats, level, receiver)), raise.lasting),
        Support::Fortitude(fortitude) => {
            let base = cast.receiver_base_health;
            if !(base.is_finite() && base > 0.0) {
                return Err(SupportRefusal::NoBaseHealth);
            }
            Gift::Lasting(Buff::Life(fortitude.points(stats, base)), fortitude.lasting(stats))
        }
        Support::Barrier(barrier) => Gift::Lasting(barrier.buff(stats), barrier.lasting(stats)),
        Support::Halving(halving) => {
            if !halving.admits(cast.left_hand) {
                return Err(SupportRefusal::NoShield);
            }
            Gift::Lasting(Buff::Halving(halving.damage_percent.into()), halving.lasting)
        }
        Support::CriticalIncrease(increase) => {
            Gift::Lasting(Buff::LeftMaximum(increase.left_max_percent.into()), increase.lasting)
        }
    })
}

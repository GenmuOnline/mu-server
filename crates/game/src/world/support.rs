//! Support skills cast from one player on another.

use std::time::Duration;

use thiserror::Error;

use super::viewport::Subject;
use super::{PlayerId, World};
use crate::combat::buffs::{Buff, CasterStats};
use crate::inventory::equipment::EquipmentItem;
use crate::items::Requirements;
use crate::skills::SkillKey;
use crate::{Buffs, ClassKey, Halving, Support};

/// One support cast, with what the caller knows about the caster.
#[derive(Clone, Copy, Debug)]
pub struct SupportCast<'a> {
    /// Who casts.
    pub caster: PlayerId,
    /// Who receives; the caster themselves or another player.
    pub receiver: PlayerId,
    /// Which skill, by which its end is told.
    pub skill: &'a SkillKey,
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
        let (casting, receiving) = self.check_receiver(cast.caster, cast.receiver)?;
        let (casting, receiving) = (casting.clone(), receiving.clone());
        if cast.caster != cast.receiver && cast.support.only_on_self() {
            return Err(SupportRefusal::OnlyOnSelf);
        }
        let caster = CasterStats {
            class: &casting,
            stats: cast.stats,
            skill_level: cast.skill_level,
        };
        let aid = match gift(&cast, &caster, &receiving)? {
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
    pub fn expire_buffs(&mut self, player: PlayerId, now: Duration) -> Vec<SkillKey> {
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
        player.buffs.put(cast.skill.clone(), buff, until);
        Ok(Aid::Buffed)
    }

    fn check_receiver(&self, caster: PlayerId, receiver: PlayerId) -> Result<(&ClassKey, &ClassKey), SupportRefusal> {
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
        Ok((&casting.class, &target.class))
    }
}

/// What an admitted cast is worth, before anything changes.
enum Gift {
    Heal(u32),
    Lasting(Buff, Duration),
}

fn gift(cast: &SupportCast<'_>, caster: &CasterStats<'_>, receiver: &ClassKey) -> Result<Gift, SupportRefusal> {
    Ok(match cast.support {
        Support::Heal(amount) => Gift::Heal(caster.value(amount)),
        Support::RaiseDefense(raise) => Gift::Lasting(
            Buff::Defense(raise.defense(caster, receiver)),
            caster.lasting(&raise.seconds),
        ),
        Support::RaiseDamage(raise) => Gift::Lasting(
            Buff::Damage(raise.damage(caster, receiver)),
            caster.lasting(&raise.seconds),
        ),
        Support::Fortitude(fortitude) => {
            let base = cast.receiver_base_health;
            if !(base.is_finite() && base > 0.0) {
                return Err(SupportRefusal::NoBaseHealth);
            }
            let life = Buff::Life(fortitude.points(caster, base));
            Gift::Lasting(life, caster.lasting(&fortitude.seconds))
        }
        Support::Barrier(barrier) => Gift::Lasting(barrier.buff(caster), caster.lasting(&barrier.seconds)),
        Support::Halving(halving) => {
            if !Halving::admits(cast.left_hand, cast.skill) {
                return Err(SupportRefusal::NoShield);
            }
            let kept = 100_u32.saturating_sub(caster.value(&halving.percent));
            Gift::Lasting(Buff::Halving(kept), caster.lasting(&halving.seconds))
        }
        Support::CriticalIncrease(increase) => Gift::Lasting(
            Buff::LeftMaximum(caster.value(&increase.percent)),
            caster.lasting(&increase.seconds),
        ),
    })
}

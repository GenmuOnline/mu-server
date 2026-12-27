//! Support skills cast from one player on another.

use std::time::Duration;

use thiserror::Error;

use super::cast::{TENTHS_PER_CELL, Turn};
use super::viewport::Subject;
use super::{AttackRefusal, CastRefusal, Caster, PlayerId, SwingPace, World};
use crate::combat::buffs::{Buff, CasterStats};
use crate::inventory::equipment::EquipmentItem;
use crate::items::Requirements;
use crate::recovery::Vitals;
use crate::skills::{Quantity, SkillAction, SkillKey};
use crate::{Buffs, CastTarget, ClassKey, Fact, Halving, Support};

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

/// A player as named at one moment, which a death, a lost connection or another map leaves behind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PlayerTarget {
    /// Who was named.
    pub player: PlayerId,
    departures: u32,
}

/// A support skill a player asks to use.
#[derive(Clone, Copy, Debug)]
pub struct SupportOrder<'a> {
    /// Who casts.
    pub player: PlayerId,
    /// Skill the player asked for.
    pub skill: &'a SkillKey,
    /// Who receives, as named when the request arrived.
    pub receiver: PlayerTarget,
    /// Instant the skill is resolved.
    pub now: Duration,
}

/// What only the caller knows about the two players of a support.
#[derive(Clone, Copy, Debug)]
pub struct Bearer<'a> {
    /// Stats of the caster.
    pub stats: Requirements,
    /// Maximum life of the receiver from class, level and vitality alone.
    pub receiver_base_health: f32,
    /// What the caster wears in the left hand.
    pub left_hand: Option<EquipmentItem<'a>>,
}

/// An accepted support, paid and shown.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Aided {
    /// What the receiver gets.
    pub aid: Aid,
    /// What the caster has left once it is paid.
    pub paid: Vitals,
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
    /// A hidden caster cannot send a support animation to another player.
    #[error("the caster is hidden")]
    HiddenCaster,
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
    /// The receiver died, lost the connection or changed map after being named.
    #[error("the receiver is no longer the one named")]
    ReceiverChanged,
    /// This support is only for the caster.
    #[error("the support is only for its caster")]
    OnlyOnSelf,
}

impl World {
    /// Checks who may receive the support, puts what lasts and says what it gives.
    pub fn support(&mut self, cast: SupportCast<'_>, now: Duration) -> Result<Aid, SupportRefusal> {
        let gift = self.weigh(&cast, now)?;
        Ok(self.give(&cast, gift))
    }

    /// Uses a support the player holds; a refusal costs nothing, except that a shortage takes the turn.
    pub fn cast_support(
        &mut self,
        order: SupportOrder<'_>,
        (caster, bearer): (&Caster<'_>, Bearer<'_>),
        (pace, facts): (&mut dyn SwingPace, &mut Vec<Fact>),
    ) -> Result<Aided, CastRefusal> {
        let skill = caster.held(order.skill)?;
        let SkillAction::Support(support) = &skill.action else {
            return Err(CastRefusal::NotTargeted);
        };
        self.map_of_player(order.player)?.1.class_for(order.player, skill)?;
        let receiver = self.still_named(order.receiver)?;
        let cast = SupportCast {
            caster: order.player,
            receiver,
            skill: order.skill,
            support,
            stats: bearer.stats,
            skill_level: caster.level_of(order.skill),
            receiver_base_health: bearer.receiver_base_health,
            left_hand: bearer.left_hand,
        };
        let gift = self.weigh(&cast, order.now)?;
        self.check_reach(order.player, receiver, skill.range)?;
        let turn = Turn {
            player: order.player,
            now: order.now,
            pace,
        };
        let charge = self.map_of_player(order.player)?.1.charge(turn, skill, caster)?;
        let aid = self.give(&cast, gift);
        self.show_support(order, receiver, facts);
        Ok(Aided { aid, paid: charge.paid })
    }

    /// The player that number names to an observer whose connection has `own`, when they can be helped.
    pub fn player_at(&self, observer: PlayerId, own: u16, number: u16) -> Option<PlayerTarget> {
        let map = self.maps.get(self.player_maps.get(observer)?)?;
        let view = &map.players.get(observer)?.view;
        let seen = view.entries().filter_map(|subject| match subject {
            Subject::Player(player) => Some(player),
            _ => None,
        });
        // Others keep seeing the number the observer entered with, which no longer names them to themselves.
        let player = if number == own {
            observer
        } else {
            let mut others = seen;
            others.find(|&player| map.players.get(player).is_some_and(|other| other.index == number))?
        };
        let named = map.players.get(player)?;
        (named.connected && !named.fallen).then_some(PlayerTarget {
            player,
            departures: named.departures,
        })
    }

    fn still_named(&self, target: PlayerTarget) -> Result<PlayerId, SupportRefusal> {
        let map = self
            .player_maps
            .get(target.player)
            .and_then(|number| self.maps.get(number));
        map.and_then(|map| map.players.get(target.player))
            .filter(|player| player.departures == target.departures)
            .map(|_| target.player)
            .ok_or(SupportRefusal::ReceiverChanged)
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

    /// What the support would give, before anything changes.
    fn weigh(&self, cast: &SupportCast<'_>, now: Duration) -> Result<Gift, SupportRefusal> {
        let (casting, receiving) = self.check_receiver(cast.caster, cast.receiver)?;
        if cast.caster != cast.receiver && cast.support.only_on_self() {
            return Err(SupportRefusal::OnlyOnSelf);
        }
        let caster = CasterStats {
            class: casting,
            stats: cast.stats,
            skill_level: cast.skill_level,
        };
        gift(cast, &caster, receiving, now)
    }

    fn give(&mut self, cast: &SupportCast<'_>, gift: Gift) -> Aid {
        let aid = match gift {
            Gift::Heal(points) => Aid::Heal(points),
            Gift::Lasting(buff, until) => {
                if let Some(receiver) = self.player_mut(cast.receiver) {
                    receiver.buffs.put(cast.skill.clone(), buff, until);
                }
                Aid::Buffed
            }
        };
        if cast.support.ends_guard() {
            self.end_guard(cast.caster);
        }
        aid
    }

    /// The receiver's object number, when it stands within the reach of the skill.
    fn check_reach(&self, caster: PlayerId, receiver: PlayerId, range: u8) -> Result<(), CastRefusal> {
        let map = self.player_maps.get(caster).and_then(|number| self.maps.get(number));
        let players = map.map(|map| (map.players.get(caster), map.players.get(receiver)));
        let Some((Some(caster), Some(receiver))) = players else {
            return Err(SupportRefusal::OutOfView.into());
        };
        let reach = range.saturating_mul(TENTHS_PER_CELL);
        if !receiver.cell.within_tenths(caster.cell, reach) {
            return Err(AttackRefusal::OutOfRange.into());
        }
        Ok(())
    }

    fn show_support(&self, order: SupportOrder<'_>, receiver: PlayerId, facts: &mut Vec<Fact>) {
        let mut observers = self.player_observers(order.player);
        if receiver != order.player && !observers.contains(&receiver) {
            observers.push(receiver);
        }
        for to in std::iter::once(order.player).chain(observers) {
            facts.push(Fact::SkillCast {
                to,
                who: order.player,
                skill: order.skill.clone(),
                target: CastTarget::Player(receiver),
                succeeded: true,
            });
        }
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
        if caster != receiver && casting.is_hidden() {
            return Err(SupportRefusal::HiddenCaster);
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
    /// A buff and the instant it ends.
    Lasting(Buff, Duration),
}

fn gift(
    cast: &SupportCast<'_>,
    caster: &CasterStats<'_>,
    receiver: &ClassKey,
    now: Duration,
) -> Result<Gift, SupportRefusal> {
    let lasting = |buff: Buff, seconds: &Quantity| -> Result<Gift, SupportRefusal> {
        let until = now.checked_add(caster.lasting(seconds)).filter(|&until| until > now);
        let until = until.ok_or(SupportRefusal::NoDuration)?;
        Ok(Gift::Lasting(buff, until))
    };
    match cast.support {
        Support::Heal(amount) => Ok(Gift::Heal(caster.value(amount))),
        Support::RaiseDefense(raise) => lasting(Buff::Defense(raise.defense(caster, receiver)), &raise.seconds),
        Support::RaiseDamage(raise) => lasting(Buff::Damage(raise.damage(caster, receiver)), &raise.seconds),
        Support::Fortitude(fortitude) => {
            let base = cast.receiver_base_health;
            if !(base.is_finite() && base > 0.0) {
                return Err(SupportRefusal::NoBaseHealth);
            }
            let life = Buff::Life(fortitude.points(caster, base));
            lasting(life, &fortitude.seconds)
        }
        Support::Barrier(barrier) => lasting(barrier.buff(caster), &barrier.seconds),
        Support::Halving(halving) => {
            if !Halving::admits(cast.left_hand, cast.skill) {
                return Err(SupportRefusal::NoShield);
            }
            let kept = 100_u32.saturating_sub(caster.value(&halving.percent));
            lasting(Buff::Halving(kept), &halving.seconds)
        }
        Support::CriticalIncrease(increase) => {
            lasting(Buff::LeftMaximum(caster.value(&increase.percent)), &increase.seconds)
        }
    }
}

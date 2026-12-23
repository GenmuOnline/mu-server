//! Support skills cast from one player on another.

use thiserror::Error;

use super::viewport::Subject;
use super::{PlayerId, World};
use crate::Support;
use crate::items::Requirements;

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
}

/// What an accepted support cast gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Aid {
    /// Life the caller has to give back to the receiver.
    Heal(u32),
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
}

impl World {
    /// Checks who may receive the support and says what it gives.
    pub fn support(&mut self, cast: SupportCast<'_>) -> Result<Aid, SupportRefusal> {
        self.check_receiver(cast.caster, cast.receiver)?;
        match cast.support {
            Support::Heal(growth) => Ok(Aid::Heal(growth.truncated(cast.stats, cast.skill_level))),
        }
    }

    fn check_receiver(&self, caster: PlayerId, receiver: PlayerId) -> Result<(), SupportRefusal> {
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
        Ok(())
    }
}

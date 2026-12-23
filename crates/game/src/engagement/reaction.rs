//! What being hit does to a monster.

use std::num::NonZeroU32;

use super::{Candidate, Hunter, Mind, Mood, Surroundings, reaches, sight};
use crate::{Attribute, Dice, PlayerId};

const HIT_TURNS: u8 = 10;
const FLIGHT_TURNS: u8 = 2;
const NEVER_REACTS: Attribute = Attribute(0);
const NEVER_FLEES: Attribute = Attribute(2);
const COIN: NonZeroU32 = NonZeroU32::MIN.saturating_add(1);

/// A hit the monster survived.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    /// The player who landed it.
    pub attacker: PlayerId,
    /// Life left when the monster reacts.
    pub life: u32,
    /// Its full life.
    pub max_life: NonZeroU32,
}

impl Mind {
    /// Reacts to a hit, on the first decision pulse after the reaction delay has passed.
    pub fn react(&mut self, hunter: &Hunter<'_>, around: &Surroundings<'_>, blow: &Blow, dice: &mut dyn Dice) {
        if hunter.kind.attribute == NEVER_REACTS {
            return;
        }
        let Some(attacker) = around.living(blow.attacker) else {
            return;
        };
        if matches!(self.mood, Mood::Calm | Mood::Alert { .. }) {
            self.mood = Mood::Alert { turns: HIT_TURNS };
        }
        if hunter.walking {
            // The original tosses its coin before looking at the route, which then rules out a change.
            dice.roll(COIN);
            self.lose_heart(hunter, blow);
        } else if self.target.is_none() && may_turn_on(hunter, around, attacker) {
            self.target = Some(attacker.player);
        }
    }

    fn lose_heart(&mut self, hunter: &Hunter<'_>, blow: &Blow) {
        if blow.life < blow.max_life.get() / 2 && hunter.kind.attribute != NEVER_FLEES {
            self.mood = Mood::Fleeing { turns: FLIGHT_TURNS };
        }
    }
}

/// An idle monster without a quarry only turns on someone out of reach, in the open and in clear sight.
fn may_turn_on(hunter: &Hunter<'_>, around: &Surroundings<'_>, attacker: Candidate) -> bool {
    !reaches(hunter, attacker.cell)
        && !around.terrain.is_safe(attacker.cell)
        && sight::no_obstacle(around.terrain, hunter.cell, attacker.cell)
}

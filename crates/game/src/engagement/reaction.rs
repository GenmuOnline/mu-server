//! What being hit does to a monster.

use std::num::NonZeroU32;

use super::{Candidate, Hunter, Mind, Mood, Quarry, Surroundings, reaches, sight};
use crate::monster::SUMMON;
use crate::{Attribute, Dice};

const NEVER_REACTS: Attribute = Attribute(0);
const NEVER_FLEES: Attribute = Attribute(2);
const COIN: NonZeroU32 = NonZeroU32::MIN.saturating_add(1);

/// A hit the monster survived.
#[derive(Clone, Copy, Debug)]
pub struct Blow {
    /// Who landed it.
    pub attacker: Quarry,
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
            self.mood = Mood::Alert {
                turns: self.rules.hit_turns.get(),
            };
        }
        if hunter.walking {
            // The original tosses its coin before looking at the route, which then rules out a change.
            dice.roll(COIN);
            self.lose_heart(hunter, blow);
        } else if reaches(hunter, attacker.cell) {
            if turns_on_neighbor(hunter, attacker.quarry, self.rules.summon_neighbor_one_in, dice) {
                self.target = Some(attacker.quarry);
            }
        } else if self.target.is_none() && may_turn_on(hunter, around, attacker) {
            self.target = Some(attacker.quarry);
        }
    }

    fn lose_heart(&mut self, hunter: &Hunter<'_>, blow: &Blow) {
        if blow.life < blow.max_life.get() / 2 && hunter.kind.attribute != NEVER_FLEES {
            self.mood = Mood::Fleeing {
                turns: self.rules.flee_turns.get(),
            };
        }
    }
}

/// Within reach only a monster draws the attention: always a summon's, and one time in three a summon's own.
fn turns_on_neighbor(hunter: &Hunter<'_>, attacker: Quarry, one_in: NonZeroU32, dice: &mut dyn Dice) -> bool {
    match attacker {
        Quarry::Player(_) | Quarry::Opponent(_) => false,
        Quarry::Monster(_) => hunter.kind.attribute != SUMMON || dice.roll(one_in) == 0,
    }
}

/// An idle monster without a quarry turns on someone out of reach only in the open and in clear sight.
fn may_turn_on(hunter: &Hunter<'_>, around: &Surroundings<'_>, attacker: Candidate) -> bool {
    !around.terrain.is_safe(attacker.cell) && sight::no_obstacle(around.terrain, hunter.cell, attacker.cell)
}

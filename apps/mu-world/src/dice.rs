use std::io;
use std::num::NonZeroU32;

use game::Dice;
use rand::rngs::{StdRng, SysRng};
use rand::{RngExt, SeedableRng};

pub(crate) struct SystemDice(StdRng);

impl SystemDice {
    pub(crate) fn from_system() -> io::Result<Self> {
        StdRng::try_from_rng(&mut SysRng)
            .map(Self)
            .map_err(|error| io::Error::other(format!("could not seed the world dice from the system: {error}")))
    }
}

impl Dice for SystemDice {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        self.0.random_range(0..sides.get())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use game::Dice;

    use super::SystemDice;

    #[test]
    fn system_dice_stays_below_the_number_of_sides() {
        let mut dice = SystemDice::from_system().unwrap();
        for sides in [1, 2, 32_768].map(|sides| NonZeroU32::new(sides).unwrap()) {
            for _ in 0..10_000 {
                let roll = dice.roll(sides);
                assert!(roll < sides.get(), "rolled {roll} with {sides} sides");
            }
        }
    }
}

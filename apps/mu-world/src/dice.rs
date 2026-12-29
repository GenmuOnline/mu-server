use std::io;
use std::num::NonZeroU32;

use game::Dice;
use rand::rngs::{StdRng, SysRng};
use rand::{RngExt, SeedableRng, TryRng};

pub(crate) struct SystemDice {
    source: StdRng,
    #[cfg(test)]
    script: Option<std::collections::VecDeque<(u32, u32)>>,
    #[cfg(test)]
    after_script: Option<Box<dyn FnOnce() + Send>>,
}

impl SystemDice {
    pub(crate) fn from_system() -> io::Result<Self> {
        Self::from_source(&mut SysRng)
    }

    pub(crate) fn fork(&mut self) -> Self {
        Self {
            source: self.source.fork(),
            #[cfg(test)]
            script: None,
            #[cfg(test)]
            after_script: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn script(&mut self, rolls: impl IntoIterator<Item = (u32, u32)>) {
        self.script = Some(rolls.into_iter().collect());
    }

    #[cfg(test)]
    pub(crate) fn after_script(&mut self, after: impl FnOnce() + Send + 'static) {
        self.after_script = Some(Box::new(after));
    }

    fn from_source<Source>(source: &mut Source) -> io::Result<Self>
    where
        Source: TryRng,
        Source::Error: Send + Sync + 'static,
    {
        StdRng::try_from_rng(source)
            .map(|source| Self {
                source,
                #[cfg(test)]
                script: None,
                #[cfg(test)]
                after_script: None,
            })
            .map_err(|error| io::Error::other(SystemDiceSeedError(error)))
    }
}

#[derive(Debug, thiserror::Error)]
#[error("could not seed the system dice: {0}")]
struct SystemDiceSeedError<Cause>(#[source] Cause);

impl Dice for SystemDice {
    fn roll(&mut self, sides: NonZeroU32) -> u32 {
        #[cfg(test)]
        if let Some(script) = &mut self.script {
            let (expected, roll) = script.pop_front().expect("an unexpected roll");
            assert_eq!(sides.get(), expected, "roll out of order");
            assert!(roll < sides.get(), "scripted roll must be below the number of sides");
            if script.is_empty()
                && let Some(after) = self.after_script.take()
            {
                after();
            }
            return roll;
        }
        self.source.random_range(0..sides.get())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::error::Error;
    use std::io;
    use std::num::NonZeroU32;

    use game::Dice;
    use rand::TryRng;

    use super::SystemDice;
    use crate::program::StartError;

    #[test]
    #[should_panic(expected = "scripted roll must be below the number of sides")]
    fn scripted_dice_reject_a_roll_equal_to_the_number_of_sides() {
        let mut dice = SystemDice::from_system().expect("system dice");
        dice.script([(2, 2)]);
        dice.roll(NonZeroU32::MIN.saturating_add(1));
    }

    #[test]
    fn system_dice_stay_below_the_number_of_sides() -> io::Result<()> {
        let mut dice = SystemDice::from_system()?;
        for sides in [1, 2, 100, 32_768] {
            let sides = NonZeroU32::new(sides).expect("the dice have at least one side");
            for _ in 0..10_000 {
                let roll = dice.roll(sides);
                assert!(roll < sides.get(), "rolled {roll} with {sides} sides");
            }
        }
        Ok(())
    }

    #[test]
    fn two_sided_system_dice_roll_both_sides() -> io::Result<()> {
        let mut dice = SystemDice::from_system()?;
        let sides = NonZeroU32::new(2).expect("the dice have two sides");
        let rolled: BTreeSet<_> = (0..10_000).map(|_| dice.roll(sides)).collect();
        assert_eq!(rolled, BTreeSet::from([0, 1]));
        Ok(())
    }

    #[test]
    fn hundred_sided_system_dice_roll_above_one() -> io::Result<()> {
        let mut dice = SystemDice::from_system()?;
        let sides = NonZeroU32::new(100).expect("the dice have 100 sides");
        assert!(
            (0..10_000).any(|_| dice.roll(sides) > 1),
            "100-sided dice never rolled above 1 in 10,000 rolls"
        );
        Ok(())
    }

    #[test]
    fn independently_seeded_dice_have_different_opening_rolls() -> io::Result<()> {
        let sides = NonZeroU32::new(32_768).expect("the dice have 32,768 sides");
        let mut first_dice = SystemDice::from_system()?;
        let mut second_dice = SystemDice::from_system()?;
        let first_rolls = [(); 4].map(|()| first_dice.roll(sides));
        let second_rolls = [(); 4].map(|()| second_dice.roll(sides));
        assert_ne!(first_rolls, second_rolls);
        Ok(())
    }

    #[derive(Debug, thiserror::Error)]
    #[error("entropy unavailable")]
    struct EntropyUnavailable;

    struct FailedEntropy;

    impl TryRng for FailedEntropy {
        type Error = EntropyUnavailable;

        fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
            Err(EntropyUnavailable)
        }

        fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
            Err(EntropyUnavailable)
        }

        fn try_fill_bytes(&mut self, _destination: &mut [u8]) -> Result<(), Self::Error> {
            Err(EntropyUnavailable)
        }
    }

    fn seed_error() -> io::Error {
        let Err(error) = SystemDice::from_source(&mut FailedEntropy) else {
            panic!("seeding should fail when entropy is unavailable");
        };
        error
    }

    #[test]
    fn a_seed_failure_names_the_system_dice_and_the_entropy_error() {
        let error = seed_error();
        assert_eq!(error.to_string(), "could not seed the system dice: entropy unavailable");
    }

    #[test]
    fn a_seed_failure_preserves_the_typed_entropy_error() {
        let error = seed_error();
        let cause = error.get_ref().and_then(|context| context.source());
        assert!(matches!(cause, Some(cause) if cause.is::<EntropyUnavailable>()));
    }

    #[test]
    fn world_start_error_reports_the_seed_failure_to_the_operator() {
        let error = StartError::WorldThread(seed_error());
        assert_eq!(
            error.to_string(),
            "cannot start the world thread: could not seed the system dice: entropy unavailable"
        );
    }

    #[test]
    fn world_start_error_preserves_the_typed_entropy_error() {
        let error = StartError::WorldThread(seed_error());
        let mut sources = std::iter::successors(error.source(), |&source| source.source());
        assert!(sources.any(<dyn Error>::is::<EntropyUnavailable>));
    }
}

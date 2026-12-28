//! The only place that replaces the revision in force: the start of a turn, before combat.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::oneshot;

use crate::revision::{GameRevision, Published};

/// What became of one publication.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Settled {
    Published {
        turn: u64,
        now: Duration,
    },
    /// Another revision replaced the one the candidate was prepared over.
    Stale,
    Cancelled,
}

/// Settled once, by whoever comes first: the world thread publishing or the program cancelling.
#[derive(Default)]
pub(crate) struct Decision(Mutex<Option<Settled>>);

impl Decision {
    pub(crate) fn settled(&self) -> Option<Settled> {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Cancels unless it was already settled, and tells how it ended.
    pub(crate) fn cancel(&self) -> Settled {
        self.settle(|| Settled::Cancelled)
    }

    fn settle(&self, how: impl FnOnce() -> Settled) -> Settled {
        *self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(how)
    }
}

/// A prepared revision waiting for the next turn.
pub struct Publication {
    pub(crate) base: u64,
    pub(crate) candidate: Arc<GameRevision>,
    pub(crate) published: Arc<Published>,
    pub(crate) decision: Arc<Decision>,
    pub(crate) done: oneshot::Sender<()>,
}

impl super::Simulation {
    pub(super) fn publish_rules(&mut self) {
        let Some(publication) = self.publication.take() else {
            return;
        };
        let turn = self.turns.load(std::sync::atomic::Ordering::Acquire) + 1;
        publication.decision.settle(|| {
            if publication.published.current().number != publication.base {
                return Settled::Stale;
            }
            self.world.set_kill_rates(publication.candidate.rates);
            if let Some(experience) = &mut self.experience {
                experience.use_rule(Arc::clone(&publication.candidate.experience));
            }
            if let Some(progression) = &publication.candidate.progression {
                self.world.replace_progression_rules(progression.clone());
            }
            publication.published.replace(publication.candidate);
            Settled::Published { turn, now: self.now }
        });
        // The program may have stopped listening; the decision keeps the result.
        let _ = publication.done.send(());
    }
}

#[cfg(all(test, feature = "obfuscation"))]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use game::{KillRates, World};
    use tokio::sync::oneshot;

    use std::error::Error;

    use super::*;
    use crate::characters::classes::Classes;
    use crate::dice::SystemDice;
    use crate::monster_experience::tests::season_one;
    use crate::vault_fee::VaultFees;
    use crate::world_thread::{Features, Simulation, WorldLimits, simulation};

    type TestResult = Result<(), Box<dyn Error>>;

    fn revision(number: u64, experience: f64) -> Result<GameRevision, &'static str> {
        Ok(GameRevision {
            number,
            rates: KillRates::new(experience, 1.0, 1.0).ok_or("finite rates")?,
            sources: Vec::new(),
            classes: Classes::from(&[][..]),
            moves: None,
            vault_fees: VaultFees::Default,
            experience: Arc::new(season_one()),
            progression: None,
        })
    }

    fn world() -> Result<Simulation, Box<dyn Error>> {
        let limits = WorldLimits {
            pending_messages_per_player: std::num::NonZeroUsize::MIN,
            messages_per_player_per_turn: std::num::NonZeroUsize::MIN,
            text_encoding: protocol::TextEncoding::Windows1252,
            trade_invite_duration: Duration::from_secs(30),
        };
        let dice = SystemDice::from_system()?;
        Ok(simulation(
            World::new(
                Default::default(),
                crate::test_monsters::HIT_RULES,
                crate::test_monsters::engagement_rules(),
            ),
            limits,
            dice,
            Features::default(),
        )
        .1)
    }

    fn publication(
        published: &Arc<Published>,
        base: u64,
        experience: f64,
    ) -> Result<(Publication, Arc<Decision>), &'static str> {
        let decision = Arc::new(Decision::default());
        let publication = Publication {
            candidate: Arc::new(revision(base + 1, experience)?),
            base,
            published: Arc::clone(published),
            decision: Arc::clone(&decision),
            done: oneshot::channel().0,
        };
        Ok((publication, decision))
    }

    fn experience(rates: KillRates) -> f64 {
        rates.monster_experience_multiplier()
    }

    #[test]
    fn the_next_turn_publishes_and_tells_which_one_it_was() -> TestResult {
        let mut world = world()?;
        for turn in 0..41 {
            world.turn(Duration::from_millis(turn * 50));
        }
        let published = Published::new(revision(1, 1.5)?);
        let (publication, decision) = publication(&published, 1, 5.0)?;

        world.publication = Some(publication);
        assert_eq!(decision.settled(), None);
        world.turn(Duration::from_millis(2100));

        assert_eq!(
            decision.settled(),
            Some(Settled::Published {
                turn: 42,
                now: Duration::from_millis(2100)
            })
        );
        assert!((experience(world.world.kill_rates()) - 5.0).abs() < f64::EPSILON);
        assert_eq!(published.current().number, 2);
        Ok(())
    }

    #[test]
    fn a_candidate_over_an_older_revision_is_discarded() -> TestResult {
        let mut world = world()?;
        let published = Published::new(revision(3, 1.5)?);
        let (publication, decision) = publication(&published, 2, 5.0)?;

        world.publication = Some(publication);
        world.turn(Duration::from_millis(50));

        assert_eq!(decision.settled(), Some(Settled::Stale));
        assert_eq!(published.current().number, 3);
        assert!((experience(world.world.kill_rates()) - 1.0).abs() < f64::EPSILON);
        Ok(())
    }

    #[test]
    fn a_cancellation_that_comes_first_keeps_the_rules_in_force() -> TestResult {
        let mut world = world()?;
        let published = Published::new(revision(1, 1.5)?);
        let (publication, decision) = publication(&published, 1, 5.0)?;

        world.publication = Some(publication);
        assert_eq!(decision.cancel(), Settled::Cancelled);
        world.turn(Duration::from_millis(50));

        assert_eq!(published.current().number, 1);
        Ok(())
    }

    #[test]
    fn a_cancellation_that_comes_late_learns_the_publication() -> TestResult {
        let mut world = world()?;
        let published = Published::new(revision(1, 1.5)?);
        let (publication, decision) = publication(&published, 1, 5.0)?;

        world.publication = Some(publication);
        world.turn(Duration::from_millis(50));

        assert!(matches!(decision.cancel(), Settled::Published { turn: 1, .. }));
        Ok(())
    }
}

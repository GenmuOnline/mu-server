//! Life of one monster and the wait before it reappears.
use std::num::{NonZeroU8, NonZeroU32};
use std::time::Duration;

/// The timings and limits of death and return.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LifecycleRules {
    /// Time between two looks at the dead; zero never looks.
    pub state_pulse: Duration,
    /// Added to a monster's respawn period.
    pub respawn_grace: Duration,
    /// A contribution lapses once its last hit is older than this.
    pub contribution_lapse: Duration,
    /// Attackers a monster remembers at once.
    pub contribution_slots: NonZeroU8,
    /// Largest distance per axis at which an attacker still counts.
    pub contribution_reach: u8,
}

/// Timing and contribution limits from 1.02i. Each generation must supply its own values.
impl Default for LifecycleRules {
    fn default() -> Self {
        Self {
            state_pulse: Duration::from_secs(1),
            respawn_grace: Duration::from_secs(1),
            contribution_lapse: Duration::from_secs(20),
            contribution_slots: NonZeroU8::MIN.saturating_add(39),
            contribution_reach: 20,
        }
    }
}

impl LifecycleRules {
    /// The instant a monster that died (or failed to reappear) at `now` must exceed to be tried again.
    pub(crate) fn respawn_deadline(&self, now: Duration, period: Duration) -> Duration {
        now.saturating_add(period).saturating_add(self.respawn_grace)
    }
}

/// Remaining life out of a maximum; zero means dead.
#[derive(Debug)]
pub(crate) struct Life {
    max: NonZeroU32,
    left: u32,
    generation: u64,
}

impl Life {
    pub(crate) fn full(max: NonZeroU32) -> Self {
        Self {
            max,
            left: max.get(),
            generation: 0,
        }
    }

    pub(crate) fn max(&self) -> NonZeroU32 {
        self.max
    }

    pub(crate) fn left(&self) -> u32 {
        self.left
    }

    pub(crate) fn is_dead(&self) -> bool {
        self.left == 0
    }

    /// Takes damage and reports whether this blow killed; a dead monster cannot be killed again.
    pub(crate) fn hurt(&mut self, damage: u32) -> bool {
        if self.is_dead() {
            return false;
        }
        self.left = self.left.saturating_sub(damage);
        self.is_dead()
    }

    /// Which of its successive lives this is; a request for an earlier one must not reach it.
    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    pub(crate) fn restore(&mut self) {
        self.left = self.max.get();
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn life(max: u32) -> Life {
        Life::full(NonZeroU32::new(max).expect("positive"))
    }

    #[test]
    fn only_the_blow_that_empties_the_life_kills() {
        let mut life = life(10);
        assert!(!life.hurt(9));
        assert!(!life.is_dead());
        assert!(life.hurt(1));
        assert!(life.is_dead());
        assert!(!life.hurt(1), "a dead monster is not killed twice");
    }

    #[test]
    fn excess_damage_does_not_wrap_and_restoring_fills_the_life() {
        let mut life = life(10);
        assert!(life.hurt(u32::MAX));
        life.restore();
        assert!(!life.is_dead());
        assert!(!life.hurt(9));
        assert!(life.hurt(1));
    }

    #[test]
    fn a_damage_of_zero_never_kills() {
        assert!(!life(1).hurt(0));
    }

    #[test]
    fn each_restored_life_has_its_own_generation() {
        let mut life = life(1);
        assert_eq!(life.generation(), 0);
        life.hurt(1);
        assert_eq!(life.generation(), 0, "dying does not start a new life");
        life.restore();
        assert_eq!(life.generation(), 1);
    }

    #[test]
    fn the_wait_is_the_period_plus_the_configured_grace() {
        let (died, period) = (Duration::from_secs(5), Duration::from_secs(10));
        let original = LifecycleRules::default();
        assert_eq!(original.respawn_deadline(died, period), Duration::from_secs(16));
        let patient = LifecycleRules {
            respawn_grace: Duration::from_secs(7),
            ..original
        };
        assert_eq!(patient.respawn_deadline(died, period), Duration::from_secs(22));
        assert_eq!(original.respawn_deadline(Duration::MAX, period), Duration::MAX);
    }
}

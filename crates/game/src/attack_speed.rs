//! Attack pace kept as a token bucket on the time the server received each swing.

use std::num::NonZeroU8;
use std::time::Duration;

use thiserror::Error;

/// A rested character never has more than this many swings saved.
const MOST_CREDITS: u8 = 2;

/// Keeps the credit arithmetic far from overflow.
const LONGEST_BASE: Duration = Duration::from_millis(0xFFFF_FFFF);

/// What happens to a swing that has no credit left.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttackSpeedMode {
    /// The swing lands and the excess is reported.
    Observe,
    /// The swing is dropped, neither queued nor punished.
    Limit,
}

/// Why attack speed rules cannot be used.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum AttackSpeedError {
    /// More saved swings than a character may have.
    #[error("at most {MOST_CREDITS} attack credits can be saved, got {0}")]
    TooManyCredits(u8),
    /// An interval of zero would allow any number of swings.
    #[error("the minimum attack interval must be positive")]
    ZeroMinimum,
    /// The fastest character would wait longer than the slowest.
    #[error("the minimum attack interval ({minimum:?}) exceeds the base interval ({base:?})")]
    MinimumAboveBase {
        /// Shortest wait asked for.
        minimum: Duration,
        /// Wait of a character without speed.
        base: Duration,
    },
    /// Longer than any wait a game could ask for.
    #[error("the base attack interval ({0:?}) is too long")]
    BaseTooLong(Duration),
}

/// Attack pace of a world.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AttackSpeedRules {
    mode: AttackSpeedMode,
    credits: NonZeroU8,
    base: Duration,
    per_speed: Duration,
    minimum: Duration,
}

impl AttackSpeedRules {
    /// The interval is `base` less `per_speed` for each point of speed, never below `minimum`.
    pub fn new(
        mode: AttackSpeedMode,
        credits: NonZeroU8,
        base: Duration,
        per_speed: Duration,
        minimum: Duration,
    ) -> Result<Self, AttackSpeedError> {
        if credits.get() > MOST_CREDITS {
            return Err(AttackSpeedError::TooManyCredits(credits.get()));
        }
        if minimum.is_zero() {
            return Err(AttackSpeedError::ZeroMinimum);
        }
        if base > LONGEST_BASE {
            return Err(AttackSpeedError::BaseTooLong(base));
        }
        if minimum > base {
            return Err(AttackSpeedError::MinimumAboveBase { minimum, base });
        }
        Ok(Self {
            mode,
            credits,
            base,
            per_speed,
            minimum,
        })
    }

    /// Whether the profile observes excess swings or limits them.
    pub fn mode(&self) -> AttackSpeedMode {
        self.mode
    }

    /// Time that earns one swing at this speed, in whole milliseconds as the 1.02i computes it.
    pub fn interval(&self, speed: u32) -> Duration {
        let exact = self.base.saturating_sub(self.per_speed.saturating_mul(speed));
        let fraction = Duration::from_nanos(u64::from(exact.subsec_nanos() % 1_000_000));
        (exact - fraction).max(self.minimum)
    }

    fn capacity(&self, interval: Duration) -> u128 {
        interval.as_nanos() * u128::from(self.credits.get())
    }
}

/// Whether a swing had a credit to pay for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttackVerdict {
    /// A credit paid for the swing.
    Paid,
    /// No credit was left; the world only observes, so the swing still happens.
    ExcessAllowed,
    /// No credit was left and the world drops the swing.
    Refused,
}

impl AttackVerdict {
    /// Whether the swing goes on to be resolved.
    pub fn lands(self) -> bool {
        self != Self::Refused
    }
}

/// Swings a character has saved. A new one starts full.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AttackBudget {
    spent: Option<Balance>,
}

/// Credit is counted as earned time: one swing costs one interval, so no fraction is rounded away.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Balance {
    earned: u128,
    interval: Duration,
    at: Duration,
}

impl AttackBudget {
    /// Pays for a swing received at `now`, a monotonic server time.
    pub fn swing(&mut self, rules: &AttackSpeedRules, speed: u32, now: Duration) -> AttackVerdict {
        let interval = rules.interval(speed);
        self.retime(rules, speed, now);
        let mut balance = self.spent.unwrap_or(Balance {
            earned: rules.capacity(interval),
            interval,
            at: now,
        });
        let verdict = match balance.earned.checked_sub(interval.as_nanos()) {
            Some(left) => {
                balance.earned = left;
                AttackVerdict::Paid
            }
            None if rules.mode == AttackSpeedMode::Observe => AttackVerdict::ExcessAllowed,
            None => AttackVerdict::Refused,
        };
        self.spent = Some(balance);
        verdict
    }

    /// Call when speed or rules change: the wait so far counts at the old pace, and no credit appears.
    pub fn retime(&mut self, rules: &AttackSpeedRules, speed: u32, now: Duration) {
        let Some(balance) = &mut self.spent else {
            return;
        };
        let interval = rules.interval(speed);
        let waited = now.saturating_sub(balance.at).as_nanos();
        let earned = balance
            .earned
            .saturating_add(waited)
            .min(rules.capacity(balance.interval));
        balance.earned = earned * interval.as_nanos() / balance.interval.as_nanos();
        balance.interval = interval;
        balance.at = balance.at.max(now);
    }
}

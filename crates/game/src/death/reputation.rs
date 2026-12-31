use std::num::NonZeroU32;

use super::Reputation::{self, *};

/// Rules for earning and spending recovery points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReputationRecovery {
    /// Points per whole second of eligible play.
    pub points_per_second: u32,
    /// Points awarded to one eligible PvE finisher.
    pub points_per_pve_kill: u32,
    /// The cost of one step toward commoner.
    pub step_cost: NonZeroU32,
}

/// The confirmed rank, murder count and accumulated reputation points.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReputationState {
    /// Effective reputation grade.
    pub rank: Reputation,
    /// Players counted toward the current grade.
    pub murders: i32,
    /// Progress toward recovering reputation.
    pub progress: u32,
}

impl Reputation {
    /// The grade sent to the client.
    pub fn grade(self) -> u8 {
        match self {
            GreatHero => 1,
            Hero => 2,
            Commoner => 3,
            Warned => 4,
            Outlaw => 5,
            Murderer => 6,
        }
    }

    /// The name used by the character record.
    pub fn stored_name(self) -> &'static str {
        match self {
            GreatHero => "great_hero",
            Hero => "hero",
            Commoner => "commoner",
            Warned => "warned",
            Outlaw => "outlaw",
            Murderer => "murderer",
        }
    }
}

impl ReputationState {
    /// Checkpoints to save, in the order each recovery step is earned.
    pub fn recover(self, points: u64, cost: NonZeroU32) -> impl Iterator<Item = Self> {
        let cost = u128::from(cost.get());
        let mut balance = u128::from(self.progress) + u128::from(points);
        let mut next = (points > 0 && self.rank != Commoner).then_some(self);
        std::iter::from_fn(move || {
            let state = next.take()?;
            if balance < cost {
                return Some(Self {
                    progress: stored_balance(balance),
                    ..state
                });
            }
            balance -= cost;
            let recovered = state.toward_commoner(stored_balance(balance));
            if recovered.rank != Commoner && balance >= cost {
                next = Some(recovered);
            }
            Some(recovered)
        })
    }

    fn toward_commoner(self, progress: u32) -> Self {
        match self.rank {
            GreatHero => Self {
                rank: Hero,
                murders: -1,
                progress,
            },
            Murderer => Self {
                rank: Outlaw,
                murders: 2,
                progress,
            },
            Outlaw => Self {
                rank: Warned,
                murders: 1,
                progress,
            },
            Hero | Commoner | Warned => Self {
                rank: Commoner,
                murders: 0,
                progress: 0,
            },
        }
    }

    /// The next checkpoint after an ordinary PvP kill.
    pub fn after_kill(self, victim: Reputation, victim_level: u16) -> Option<Self> {
        let ordinary = self.rank.grade() <= 3;
        let murders = match victim {
            GreatHero | Hero | Commoner | Warned if ordinary => 1,
            GreatHero | Hero | Commoner | Warned => self.murders.saturating_add(1).min(100),
            Murderer if ordinary && victim_level > 20 => {
                if self.rank == Commoner && self.murders <= -3 {
                    return None;
                }
                self.murders.saturating_sub(1).max(-3)
            }
            Outlaw | Murderer => return None,
        };
        let (rank, progress) = match murders {
            ..=-3 => (GreatHero, 0),
            -2 | -1 => (self.rank, self.progress),
            0 => (Commoner, 0),
            1 => (Warned, 0),
            2 => (Outlaw, 0),
            _ => (Murderer, 0),
        };
        let next = Self {
            rank,
            murders,
            progress,
        };
        (next != self).then_some(next)
    }
}

fn stored_balance(balance: u128) -> u32 {
    let maximum = i32::MAX.unsigned_abs();
    u32::try_from(balance).unwrap_or(maximum).min(maximum)
}

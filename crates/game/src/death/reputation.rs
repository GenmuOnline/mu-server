use super::Reputation::{self, *};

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

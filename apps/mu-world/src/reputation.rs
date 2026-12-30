use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use game::{Reputation, ReputationState};
use storage::{StoredCharacter, StoredReputation};
use tokio::sync::Notify;

struct Pending {
    confirmed: ReputationState,
    stored: StoredReputation,
    kills: VecDeque<(Reputation, u16)>,
}

pub(crate) struct ReputationLedger {
    pending: Mutex<Pending>,
    pub(crate) writing: tokio::sync::Mutex<()>,
    pub(crate) arrived: Notify,
}

impl ReputationLedger {
    pub(crate) fn loaded(character: &StoredCharacter, rank: Reputation) -> Self {
        Self::new(
            StoredReputation {
                rank: character.reputation.clone(),
                murders: character.murder_count,
                progress: character.reputation_progress,
            },
            rank,
        )
    }

    fn new(stored: StoredReputation, rank: Reputation) -> Self {
        Self {
            pending: Mutex::new(Pending {
                confirmed: ReputationState {
                    rank,
                    murders: stored.murders,
                    progress: u32::try_from(stored.progress).unwrap_or_default(),
                },
                stored,
                kills: VecDeque::new(),
            }),
            writing: tokio::sync::Mutex::new(()),
            arrived: Notify::new(),
        }
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn confirmed(&self) -> ReputationState {
        self.pending().confirmed
    }

    pub(crate) fn killed(&self, victim: Reputation, level: u16) {
        self.pending().kills.push_back((victim, level));
        self.arrived.notify_one();
    }

    pub(crate) fn next(&self) -> Option<(StoredReputation, ReputationState)> {
        let mut pending = self.pending();
        while let Some(&(victim, level)) = pending.kills.front() {
            if let Some(next) = pending.confirmed.after_kill(victim, level) {
                return Some((pending.stored.clone(), next));
            }
            pending.kills.pop_front();
        }
        None
    }

    pub(crate) fn confirm(&self, stored: StoredReputation, next: ReputationState) {
        let mut pending = self.pending();
        pending.kills.pop_front();
        pending.stored = stored;
        pending.confirmed = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reputation_keeps_kills_in_order_and_retries_the_same_transition() {
        let initial = StoredReputation {
            rank: "commoner".into(),
            murders: 0,
            progress: 50,
        };
        let journal = ReputationLedger::new(initial.clone(), Reputation::Hero);
        journal.killed(Reputation::Commoner, 50);
        journal.killed(Reputation::Warned, 50);
        let first = ReputationState {
            rank: Reputation::Warned,
            murders: 1,
            progress: 0,
        };
        assert_eq!(journal.next(), Some((initial.clone(), first)));
        assert_eq!(journal.next(), Some((initial, first)));
        assert_eq!(journal.confirmed().rank, Reputation::Hero);
        let stored = StoredReputation {
            rank: "warned".into(),
            murders: 1,
            progress: 0,
        };
        journal.confirm(stored.clone(), first);
        let second = ReputationState {
            rank: Reputation::Outlaw,
            murders: 2,
            progress: 0,
        };
        assert_eq!(journal.next(), Some((stored, second)));
    }
}

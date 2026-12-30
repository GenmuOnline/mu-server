use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use game::{Reputation, ReputationState};
use storage::{StoredCharacter, StoredReputation};
use tokio::sync::Notify;

struct Pending {
    confirmed: ReputationState,
    stored: StoredReputation,
    transitions: VecDeque<ReputationState>,
    retired: bool,
}

#[derive(Default)]
pub(crate) struct ReputationWrite {
    pub(crate) uncertain: Option<StoredReputation>,
    pub(crate) rejected: Option<storage::SessionToken>,
}

pub(crate) struct ReputationLedger {
    pending: Mutex<Pending>,
    pub(crate) writing: tokio::sync::Mutex<ReputationWrite>,
    pub(crate) arrived: Notify,
    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) retiring: Notify,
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
                transitions: VecDeque::new(),
                retired: false,
            }),
            writing: tokio::sync::Mutex::default(),
            arrived: Notify::new(),
            #[cfg(all(test, feature = "obfuscation"))]
            retiring: Notify::new(),
        }
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn confirmed(&self) -> ReputationState {
        self.pending().confirmed
    }

    pub(crate) fn killed(&self, victim: Reputation, level: u16) {
        if self.queue_kill(victim, level) {
            self.arrived.notify_one();
        }
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) fn queue_kill_for_test(&self, victim: Reputation, level: u16) -> bool {
        self.queue_kill(victim, level)
    }

    fn queue_kill(&self, victim: Reputation, level: u16) -> bool {
        let mut pending = self.pending();
        if pending.retired {
            return false;
        }
        let projected = pending.transitions.back().copied().unwrap_or(pending.confirmed);
        if let Some(next) = projected.after_kill(victim, level) {
            pending.transitions.push_back(next);
            return true;
        }
        false
    }

    pub(crate) fn next(&self) -> Option<(StoredReputation, ReputationState)> {
        let pending = self.pending();
        let next = *pending.transitions.front()?;
        Some((pending.stored.clone(), next))
    }

    pub(crate) fn retire(&self) {
        let mut pending = self.pending();
        pending.transitions.clear();
        pending.retired = true;
    }

    pub(crate) fn confirm(&self, stored: StoredReputation, next: ReputationState) {
        let mut pending = self.pending();
        pending.transitions.pop_front();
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
        journal.killed(Reputation::Commoner, 50);
        for _ in 0..10_000 {
            journal.killed(Reputation::Outlaw, 50);
        }
        assert_eq!(journal.pending().transitions.len(), 3);
        assert_eq!(journal.confirmed().rank, Reputation::Hero);
        let mut before = initial;
        for (rank, murders) in [
            (Reputation::Warned, 1),
            (Reputation::Outlaw, 2),
            (Reputation::Murderer, 3),
        ] {
            let next = ReputationState {
                rank,
                murders,
                progress: 0,
            };
            let expected = Some((before, next));
            assert_eq!(journal.next(), expected);
            assert_eq!(journal.next(), expected);
            before = StoredReputation {
                rank: rank.stored_name().into(),
                murders,
                progress: 0,
            };
            journal.confirm(before.clone(), next);
            assert_eq!(journal.confirmed(), next);
        }
        assert_eq!(journal.next(), None);
    }

    #[test]
    fn even_inconsistent_loaded_grades_cannot_queue_more_than_106_transitions() {
        let stored = StoredReputation {
            rank: "murderer".into(),
            murders: -3,
            progress: 0,
        };
        let journal = ReputationLedger::new(stored, Reputation::Murderer);
        for _ in 0..3 {
            journal.killed(Reputation::Commoner, 50);
        }
        for _ in 0..3 {
            journal.killed(Reputation::Murderer, 50);
        }
        for _ in 0..10_000 {
            journal.killed(Reputation::Commoner, 50);
        }
        let pending = journal.pending();
        assert_eq!(pending.transitions.len(), 106);
        assert_eq!(pending.transitions.back().map(|state| state.murders), Some(100));
        assert_eq!(pending.confirmed.murders, -3);
    }
}

use std::collections::VecDeque;
use std::num::NonZeroU32;
use std::sync::{Mutex, MutexGuard, PoisonError};

use game::{Reputation, ReputationState};
use storage::{StoredCharacter, StoredReputation};
use tokio::sync::Notify;

// One uninterrupted PvP sequence can produce at most 106 checkpoints.
const RECOVERY_BACKLOG: usize = 106;

struct Pending {
    confirmed: ReputationState,
    stored: StoredReputation,
    transitions: VecDeque<ReputationState>,
    retired: bool,
    tail_is_credit: bool,
}

impl Pending {
    fn projected(&self) -> ReputationState {
        self.transitions.back().copied().unwrap_or(self.confirmed)
    }

    fn push_recovery(&mut self, next: ReputationState) {
        let previous = self.projected();
        let credit =
            (previous.rank, previous.murders) == (next.rank, next.murders) && next.progress > previous.progress;
        // The writer may already be persisting the head.
        if credit
            && self.tail_is_credit
            && self.transitions.len() > 1
            && let Some(tail) = self.transitions.back_mut()
        {
            *tail = next;
        } else {
            self.transitions.push_back(next);
        }
        self.tail_is_credit = credit;
    }
}

#[derive(Default)]
pub(crate) struct ReputationWrite {
    pub(crate) uncertain: Option<StoredReputation>,
    pub(crate) rejected: Option<storage::SessionToken>,
    pub(crate) retry_at: Option<tokio::time::Instant>,
}

pub(crate) struct ReputationLedger {
    pending: Mutex<Pending>,
    pub(crate) writing: tokio::sync::Mutex<ReputationWrite>,
    pub(crate) shared_retry: bool,
    pub(crate) arrived: Notify,
    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) retiring: Notify,
    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) final_write: Notify,
}

impl ReputationLedger {
    pub(crate) fn loaded(character: &StoredCharacter, rank: Reputation, shared_retry: bool) -> Self {
        let mut ledger = Self::new(
            StoredReputation {
                rank: character.reputation.clone(),
                murders: character.murder_count,
                progress: character.reputation_progress,
            },
            rank,
        );
        ledger.shared_retry = shared_retry;
        ledger
    }

    #[cfg(test)]
    pub(crate) fn warned_for_test() -> Self {
        Self::new(
            StoredReputation {
                rank: "warned".into(),
                murders: 1,
                progress: 0,
            },
            Reputation::Warned,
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
                tail_is_credit: false,
            }),
            writing: tokio::sync::Mutex::default(),
            shared_retry: false,
            arrived: Notify::new(),
            #[cfg(all(test, feature = "obfuscation"))]
            retiring: Notify::new(),
            #[cfg(all(test, feature = "obfuscation"))]
            final_write: Notify::new(),
        }
    }

    fn pending(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn confirmed(&self) -> ReputationState {
        self.pending().confirmed
    }

    pub(crate) fn effective_rank(&self, stored: &str) -> Reputation {
        let pending = self.pending();
        if pending.stored.rank == stored {
            pending.confirmed.rank
        } else {
            crate::death::reputation_of(stored)
        }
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
        let projected = pending.projected();
        if let Some(next) = projected.after_kill(victim, level) {
            pending.transitions.push_back(next);
            pending.tail_is_credit = false;
            return true;
        }
        false
    }

    pub(crate) fn is_recovering(&self) -> bool {
        let pending = self.pending();
        !pending.retired && pending.projected().rank != Reputation::Commoner
    }

    pub(crate) fn earn_recovery(&self, points: u64, cost: NonZeroU32) {
        let mut pending = self.pending();
        if pending.retired || pending.transitions.len() >= RECOVERY_BACKLOG {
            return;
        }
        let mut checkpoints = pending.projected().recover(points, cost).peekable();
        if checkpoints.peek().is_none() {
            return;
        }
        for checkpoint in checkpoints {
            pending.push_recovery(checkpoint);
        }
        self.arrived.notify_one();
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

pub(crate) fn service_refusal(service: game::ReputationService) -> &'static str {
    use game::ReputationService::{Shop, Travel, Vault};

    match service {
        Shop => "Your reputation bars you from this shop.",
        Vault => "Your reputation bars you from this vault.",
        Travel => "Your reputation bars you from command travel.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_pauses_while_the_writer_is_blocked_and_resumes_after_a_confirmation() {
        let mut before = StoredReputation {
            rank: "outlaw".into(),
            murders: 2,
            progress: 0,
        };
        let ledger = ReputationLedger::new(before.clone(), Reputation::Outlaw);
        let cost = NonZeroU32::new(1).unwrap();
        for _ in 0..(RECOVERY_BACKLOG / 2) {
            ledger.earn_recovery(1, cost);
            ledger.killed(Reputation::Commoner, 50);
        }
        ledger.earn_recovery(1, cost);
        assert_eq!(ledger.pending().transitions.len(), RECOVERY_BACKLOG);
        ledger.killed(Reputation::Commoner, 50);
        assert_eq!(ledger.pending().transitions.len(), RECOVERY_BACKLOG + 1);
        let head = ledger.next();
        for _ in 0..2 {
            let (_, next) = ledger.next().unwrap();
            before.rank = next.rank.stored_name().into();
            before.murders = next.murders;
            ledger.confirm(before.clone(), next);
        }
        assert_eq!(head.unwrap().1.rank, Reputation::Warned);
        ledger.earn_recovery(1, cost);
        assert_eq!(ledger.pending().transitions.len(), RECOVERY_BACKLOG);
        assert_eq!(ledger.pending().projected().rank, Reputation::Outlaw);
    }

    #[test]
    fn a_saturated_pvp_reset_keeps_its_checkpoint_before_new_credit() {
        let ledger = ReputationLedger::new(
            StoredReputation {
                rank: "murderer".into(),
                murders: 100,
                progress: 4,
            },
            Reputation::Murderer,
        );
        let cost = NonZeroU32::new(11).unwrap();
        ledger.earn_recovery(1, cost);
        let head = ledger.next();
        ledger.killed(Reputation::Commoner, 50);
        ledger.earn_recovery(1, cost);
        assert_eq!(ledger.next(), head);
        let pending = ledger.pending();
        let balances = pending
            .transitions
            .iter()
            .map(|state| state.progress)
            .collect::<Vec<_>>();
        assert_eq!(balances, [5, 0, 1]);
    }

    #[test]
    fn recovery_and_pvp_share_the_fifo_with_an_immutable_head() {
        let ledger = ReputationLedger::new(
            StoredReputation {
                rank: "outlaw".into(),
                murders: 2,
                progress: 0,
            },
            Reputation::Outlaw,
        );
        let cost = NonZeroU32::new(11).unwrap();
        ledger.earn_recovery(4, cost);
        let head = ledger.next();
        ledger.earn_recovery(7, cost);
        ledger.killed(Reputation::Commoner, 50);
        assert_eq!(ledger.next(), head);
        let queued = &ledger.pending().transitions;
        assert_eq!(
            queued
                .iter()
                .map(|state| (state.rank, state.murders, state.progress))
                .collect::<Vec<_>>(),
            [
                (Reputation::Outlaw, 2, 4),
                (Reputation::Warned, 1, 0),
                (Reputation::Outlaw, 2, 0),
            ]
        );
    }

    #[test]
    fn progress_only_updates_keep_one_pending_tail_behind_the_head() {
        let ledger = ReputationLedger::new(
            StoredReputation {
                rank: "warned".into(),
                murders: 1,
                progress: 0,
            },
            Reputation::Warned,
        );
        let cost = NonZeroU32::new(1_000).unwrap();
        ledger.earn_recovery(1, cost);
        let head = ledger.next();
        for _ in 0..100 {
            ledger.earn_recovery(1, cost);
        }
        assert_eq!(ledger.next(), head);
        let pending = ledger.pending();
        assert_eq!(pending.transitions.len(), 2);
        assert_eq!(pending.projected().progress, 101);
    }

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

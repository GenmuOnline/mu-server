use std::collections::BTreeMap;
use std::num::{NonZeroU64, NonZeroUsize};
use std::time::Duration;

use crate::PlayerId;

#[cfg(test)]
mod tests;

/// Lifetime and capacity of the temporary right to retaliate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SelfDefenseRules {
    /// Time the last eligible blow adds to the mark.
    pub duration: Duration,
    /// How often the world removes marks past their deadline.
    pub sweep_milliseconds: NonZeroU64,
    /// How many distinct victims one aggressor can mark.
    pub capacity: NonZeroUsize,
}

struct Mark {
    victim: PlayerId,
    deadline: Duration,
}

/// The victims entitled to retaliate, keyed by the character who attacked them.
pub struct SelfDefense {
    rules: SelfDefenseRules,
    swept_period: u128,
    aggressors: BTreeMap<PlayerId, Vec<Mark>>,
}

impl SelfDefense {
    /// Starts a list of marks in a world with the given rules.
    pub fn new(rules: SelfDefenseRules) -> Self {
        Self {
            rules,
            swept_period: 0,
            aggressors: BTreeMap::new(),
        }
    }

    /// Whether the killer can retaliate against the fallen aggressor.
    pub fn protects(&self, killer: PlayerId, fallen: PlayerId) -> bool {
        self.aggressors
            .get(&fallen)
            .is_some_and(|marks| marks.iter().any(|mark| mark.victim == killer))
    }

    /// Records an eligible direct blow, returning true only for a new mark.
    pub fn record(&mut self, aggressor: PlayerId, victim: PlayerId, now: Duration) -> bool {
        if aggressor == victim || self.protects(aggressor, victim) {
            return false;
        }
        let marks = self.aggressors.entry(aggressor).or_default();
        let deadline = now.saturating_add(self.rules.duration);
        if let Some(mark) = marks.iter_mut().find(|mark| mark.victim == victim) {
            mark.deadline = deadline;
            return false;
        }
        if marks.len() == self.rules.capacity.get() {
            return false;
        }
        marks.push(Mark { victim, deadline });
        true
    }

    /// Removes overdue marks once per period and returns their (aggressor, victim) pairs.
    pub fn sweep(&mut self, now: Duration) -> Vec<(PlayerId, PlayerId)> {
        let period = now.as_millis() / u128::from(self.rules.sweep_milliseconds.get());
        if period <= self.swept_period {
            return Vec::new();
        }
        self.swept_period = period;
        self.remove_matching(|mark| now > mark.deadline)
    }

    /// Respawning ends only the rights granted by the character's own aggression.
    pub fn clear_outgoing(&mut self, aggressor: PlayerId) -> Vec<(PlayerId, PlayerId)> {
        self.aggressors
            .remove(&aggressor)
            .into_iter()
            .flatten()
            .map(|mark| (aggressor, mark.victim))
            .collect()
    }

    /// A character leaving the world ends every mark naming that identity.
    pub fn remove_player(&mut self, player: PlayerId) -> Vec<(PlayerId, PlayerId)> {
        let mut removed = self.clear_outgoing(player);
        removed.extend(self.remove_matching(|mark| mark.victim == player));
        removed
    }

    fn remove_matching(&mut self, matches: impl Fn(&Mark) -> bool) -> Vec<(PlayerId, PlayerId)> {
        let mut removed = Vec::new();
        self.aggressors.retain(|&aggressor, marks| {
            for mark in marks.extract_if(.., |mark| matches(mark)) {
                removed.push((aggressor, mark.victim));
            }
            !marks.is_empty()
        });
        removed
    }
}

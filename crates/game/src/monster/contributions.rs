//! Who has damaged a monster: a bounded list of attackers, cleared of stale ones only when needed.
use std::num::NonZeroU32;
use std::time::Duration;

use super::LifecycleRules;
use crate::{Cell, PlayerId};

/// The damage one attacker has done, capped at the monster's maximum life.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Contribution {
    /// The attacker.
    pub player: PlayerId,
    /// Accumulated damage.
    pub damage: u32,
}

#[derive(Debug)]
struct Entry {
    contribution: Contribution,
    last_hit: Duration,
}

/// What decides whether an attacker still counts.
pub(crate) struct Moment<F> {
    pub(crate) now: Duration,
    /// The limits an attacker is held to.
    pub(crate) rules: LifecycleRules,
    /// Where the monster stands.
    pub(crate) monster: Cell,
    /// The cell of a player who is still in the world on the monster's map.
    pub(crate) whereabouts: F,
}

/// Slot order matters: a newcomer takes the first hole and ties go to the earliest slot.
#[derive(Debug, Default)]
pub(crate) struct Contributions {
    slots: Vec<Option<Entry>>,
}

impl Contributions {
    /// Adds the damage of one hit. A newcomer to a full list with nothing to prune is left out.
    pub(crate) fn record(
        &mut self,
        player: PlayerId,
        damage: u32,
        max_life: NonZeroU32,
        moment: &Moment<impl Fn(PlayerId) -> Option<Cell>>,
    ) {
        let listed = self
            .slots
            .iter_mut()
            .flatten()
            .find(|entry| entry.contribution.player == player);
        if let Some(entry) = listed {
            entry.contribution.damage = entry.contribution.damage.saturating_add(damage).min(max_life.get());
            entry.last_hit = moment.now;
            return;
        }
        let slot = self.slots.iter().position(Option::is_none).or_else(|| {
            if self.slots.len() < usize::from(moment.rules.contribution_slots.get()) {
                self.slots.push(None);
                Some(self.slots.len() - 1)
            } else {
                self.prune(moment)
            }
        });
        if let Some(slot) = slot {
            self.slots[slot] = Some(Entry {
                contribution: Contribution {
                    player,
                    damage: damage.min(max_life.get()),
                },
                last_hit: moment.now,
            });
        }
    }

    /// Empties the slots of attackers who no longer count and returns the last one freed.
    pub(crate) fn prune(&mut self, moment: &Moment<impl Fn(PlayerId) -> Option<Cell>>) -> Option<usize> {
        let mut freed = None;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let lapsed = slot.as_ref().is_some_and(|entry| {
                moment.now.saturating_sub(entry.last_hit) > moment.rules.contribution_lapse
                    || !(moment.whereabouts)(entry.contribution.player)
                        .is_some_and(|at| at.within(moment.monster, moment.rules.contribution_reach))
            });
            if lapsed {
                *slot = None;
                freed = Some(index);
            }
        }
        freed
    }

    pub(crate) fn listed(&self) -> Vec<Contribution> {
        self.slots.iter().flatten().map(|entry| entry.contribution).collect()
    }

    /// The largest positive damage, the earliest slot among equals.
    pub(crate) fn top(&self) -> Option<PlayerId> {
        let mut top: Option<Contribution> = None;
        for entry in self.slots.iter().flatten().map(|entry| entry.contribution) {
            if entry.damage > top.map_or(0, |best| best.damage) {
                top = Some(entry);
            }
        }
        top.map(|best| best.player)
    }

    pub(crate) fn clear(&mut self) {
        self.slots.clear();
    }
}

#[cfg(test)]
mod tests {
    use slotmap::SlotMap;

    use super::*;

    const AT: Cell = Cell { x: 100, y: 100 };

    fn players(count: usize) -> Vec<PlayerId> {
        let mut keys = SlotMap::<PlayerId, ()>::with_key();
        (0..count).map(|_| keys.insert(())).collect()
    }

    fn max(life: u32) -> NonZeroU32 {
        NonZeroU32::new(life).expect("positive")
    }

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn nearby(_: PlayerId) -> Option<Cell> {
        Some(AT)
    }

    fn at(now: Duration) -> Moment<fn(PlayerId) -> Option<Cell>> {
        Moment {
            now,
            rules: LifecycleRules::default(),
            monster: AT,
            whereabouts: nearby,
        }
    }

    fn seen_from<F: Fn(PlayerId) -> Option<Cell>>(now: Duration, whereabouts: F) -> Moment<F> {
        Moment {
            now,
            rules: LifecycleRules::default(),
            monster: AT,
            whereabouts,
        }
    }

    fn hit(list: &mut Contributions, player: PlayerId, damage: u32, now: Duration) {
        list.record(player, damage, max(1_000), &at(now));
    }

    fn names(list: &Contributions) -> Vec<PlayerId> {
        list.listed().iter().map(|entry| entry.player).collect()
    }

    #[test]
    fn hits_of_one_attacker_add_up_to_at_most_the_maximum_life() {
        let [a] = players(1)[..] else { unreachable!() };
        let mut list = Contributions::default();
        list.record(a, 7, max(10), &at(secs(0)));
        list.record(a, 7, max(10), &at(secs(1)));
        assert_eq!(list.listed(), [Contribution { player: a, damage: 10 }]);
        list.record(a, u32::MAX, max(10), &at(secs(2)));
        assert_eq!(list.listed()[0].damage, 10);
    }

    #[test]
    fn a_first_hit_larger_than_the_life_is_capped() {
        let [a] = players(1)[..] else { unreachable!() };
        let mut list = Contributions::default();
        list.record(a, 500, max(10), &at(secs(0)));
        assert_eq!(list.listed()[0].damage, 10);
    }

    #[test]
    fn the_forty_first_attacker_stays_out_while_the_forty_still_count() {
        let all = players(41);
        let mut list = Contributions::default();
        for &player in &all {
            hit(&mut list, player, 1, secs(0));
        }
        hit(&mut list, all[40], 999, secs(20));
        assert_eq!(names(&list), all[..40]);
    }

    #[test]
    fn a_listed_attacker_of_a_full_list_keeps_adding() {
        let all = players(40);
        let mut list = Contributions::default();
        for &player in &all {
            hit(&mut list, player, 1, secs(0));
        }
        hit(&mut list, all[39], 4, secs(1));
        assert_eq!(list.listed()[39].damage, 5);
    }

    #[test]
    fn a_full_list_gives_the_newcomer_the_last_slot_it_frees() {
        let all = players(41);
        let mut list = Contributions::default();
        for &player in &all[..40] {
            hit(&mut list, player, 1, secs(0));
        }
        for (slot, &player) in all[..40].iter().enumerate() {
            if slot != 3 && slot != 8 {
                hit(&mut list, player, 1, secs(15));
            }
        }
        hit(&mut list, all[40], 1, secs(21));
        let listed = names(&list);
        assert_eq!(listed.len(), 39);
        assert_eq!(listed[7], all[40], "slot 8, the last freed, after slot 3 left a hole");
    }

    #[test]
    fn pruning_needs_more_than_twenty_seconds_since_the_last_hit() {
        let [a] = players(1)[..] else { unreachable!() };
        let mut list = Contributions::default();
        hit(&mut list, a, 1, secs(1));
        assert_eq!(list.prune(&at(secs(21))), None);
        assert_eq!(list.prune(&at(secs(21) + Duration::from_millis(1))), Some(0));
        assert!(list.listed().is_empty());
    }

    #[test]
    fn pruning_drops_the_absent_and_those_beyond_twenty_cells_on_an_axis() {
        let [edge, far, gone] = players(3)[..] else {
            unreachable!()
        };
        let mut list = Contributions::default();
        for player in [edge, far, gone] {
            hit(&mut list, player, 1, secs(0));
        }
        list.prune(&seen_from(secs(1), |player| match player {
            player if player == edge => Some(Cell { x: 120, y: 80 }),
            player if player == far => Some(Cell { x: 100, y: 121 }),
            _ => None,
        }));
        assert_eq!(names(&list), [edge]);
    }

    #[test]
    fn a_hole_is_taken_before_the_list_grows() {
        let [a, b, c, d] = players(4)[..] else { unreachable!() };
        let mut list = Contributions::default();
        for player in [a, b, c] {
            hit(&mut list, player, 1, secs(0));
        }
        list.prune(&seen_from(secs(1), |player| (player != b).then_some(AT)));
        hit(&mut list, d, 1, secs(1));
        assert_eq!(names(&list), [a, d, c]);
    }

    #[test]
    fn the_top_damage_is_positive_and_ties_go_to_the_earliest_slot() {
        let [a, b, c] = players(3)[..] else { unreachable!() };
        let mut list = Contributions::default();
        hit(&mut list, a, 0, secs(0));
        assert_eq!(list.top(), None);
        hit(&mut list, b, 5, secs(0));
        hit(&mut list, c, 5, secs(0));
        assert_eq!(list.top(), Some(b));
        hit(&mut list, c, 1, secs(0));
        assert_eq!(list.top(), Some(c));
    }

    #[test]
    fn clearing_leaves_an_empty_list() {
        let [a] = players(1)[..] else { unreachable!() };
        let mut list = Contributions::default();
        hit(&mut list, a, 1, secs(0));
        list.clear();
        assert!(list.listed().is_empty());
        assert_eq!(list.top(), None);
    }
}

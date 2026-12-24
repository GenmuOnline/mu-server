//! What changes of a character while it is played, shared by the world and its session.

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use content::VipCatalog;
use storage::{StatPoints, StoredCharacter, VipWindow};
use tokio::sync::Notify;

/// Level, free points and VIP time of one character; only the world thread changes level and points.
pub(crate) struct LiveCharacter {
    state: Mutex<State>,
    /// Woken by what is saved without waiting for the next periodic save.
    pub(crate) level_reached: Notify,
}

struct State {
    level: u16,
    unspent_stat_points: u16,
    /// What changed since entering and is not yet confirmed as stored.
    unsaved: Option<StatPoints>,
    vip: Vec<Entitlement>,
}

struct Entitlement {
    package: String,
    overlap: bool,
    from: Instant,
    /// Absent when it ends later than the clock can say.
    until: Option<Instant>,
}

impl Entitlement {
    fn active_at(&self, at: Instant) -> bool {
        self.from <= at && self.until.is_none_or(|until| at < until)
    }
}

impl LiveCharacter {
    pub(crate) fn new(character: &StoredCharacter, vip: Vec<VipWindow>) -> Self {
        Self {
            state: Mutex::new(State {
                level: character.level,
                unspent_stat_points: character.unspent_stat_points,
                unsaved: None,
                vip: entitlements(vip),
            }),
            level_reached: Notify::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn level(&self) -> u16 {
        self.state().level
    }

    /// The loaded character with the level and free points it has now.
    pub(crate) fn current(&self, loaded: &StoredCharacter) -> StoredCharacter {
        let state = self.state();
        StoredCharacter {
            level: state.level,
            unspent_stat_points: state.unspent_stat_points,
            ..loaded.clone()
        }
    }

    /// Records a spent point, which its milestone stores.
    pub(crate) fn spend(&self, points: StatPoints) {
        let mut state = self.state();
        state.level = points.level;
        state.unspent_stat_points = points.unspent_stat_points;
        state.unsaved = Some(points);
    }

    /// Records a level and wakes the save that stores it.
    pub(crate) fn reach(&self, points: StatPoints) {
        self.spend(points);
        self.level_reached.notify_one();
    }

    /// Wakes the save for points that something kept from being stored.
    pub(crate) fn save_unsaved(&self) {
        if self.unsaved().is_some() {
            self.level_reached.notify_one();
        }
    }

    pub(crate) fn unsaved(&self) -> Option<StatPoints> {
        self.state().unsaved
    }

    /// A change made while its predecessor was being written stays unsaved.
    pub(crate) fn confirm(&self, written: Option<StatPoints>) {
        let mut state = self.state();
        if state.unsaved == written {
            state.unsaved = None;
        }
    }

    /// Replaces the grants with those read now, which include the ones given since entering.
    pub(crate) fn set_vip(&self, vip: Vec<VipWindow>) {
        self.state().vip = entitlements(vip);
    }

    pub(crate) fn experience_bonus_percent(&self, catalog: &VipCatalog) -> u32 {
        let now = Instant::now();
        let state = self.state();
        let active = state
            .vip
            .iter()
            .filter(|grant| grant.active_at(now))
            .map(|grant| (grant.package.as_str(), grant.overlap));
        catalog.bonuses(active).experience_bonus_percent
    }
}

fn entitlements(windows: Vec<VipWindow>) -> Vec<Entitlement> {
    let now = Instant::now();
    windows
        .into_iter()
        .filter_map(|window| {
            Some(Entitlement {
                from: now.checked_add(window.starts_in)?,
                until: now.checked_add(window.ends_in),
                package: window.package,
                overlap: window.overlap,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn window(package: &str, starts_in: u64, ends_in: u64) -> VipWindow {
        VipWindow {
            package: package.to_owned(),
            overlap: false,
            starts_in: Duration::from_secs(starts_in),
            ends_in: Duration::from_secs(ends_in),
        }
    }

    #[test]
    fn a_save_carries_the_level_only_until_it_is_confirmed() {
        let live = LiveCharacter {
            state: Mutex::new(State {
                level: 1,
                unspent_stat_points: 3,
                unsaved: None,
                vip: Vec::new(),
            }),
            level_reached: Notify::new(),
        };
        assert_eq!(live.unsaved(), None);
        let points = |level, unspent_stat_points| StatPoints {
            level,
            strength: 28,
            agility: 20,
            vitality: 25,
            energy: 10,
            command: 0,
            unspent_stat_points,
        };

        live.reach(points(2, 8));
        let written = live.unsaved();
        live.spend(points(2, 7));
        live.confirm(written);

        assert_eq!((live.level(), live.unsaved()), (2, Some(points(2, 7))));
        live.confirm(live.unsaved());
        assert_eq!(live.unsaved(), None);
    }

    #[test]
    fn a_grant_counts_only_between_its_start_and_its_end() {
        let now = Instant::now();
        let grants = entitlements(vec![
            window("running", 0, 60),
            window("later", 60, 120),
            window("over", 0, 0),
        ]);
        let later = Instant::now();

        let active = |at: Instant| {
            grants
                .iter()
                .filter(|grant| grant.active_at(at))
                .map(|grant| grant.package.as_str())
                .collect::<Vec<_>>()
        };

        assert_eq!(active(later), ["running"]);
        assert_eq!(active(now + Duration::from_secs(90)), ["later"]);
    }
}

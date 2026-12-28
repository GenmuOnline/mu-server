//! What changes of a character while it is played, shared by the world and its session.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use content::{VipBonuses, VipCatalog};
use storage::{StatPoints, StoredCharacter, VipWindow};
use tokio::sync::Notify;

/// The level, attributes and free points of a character, as they are stored.
pub(crate) fn stat_points_of(character: &StoredCharacter) -> StatPoints {
    StatPoints {
        level: character.level,
        strength: character.strength,
        agility: character.agility,
        vitality: character.vitality,
        energy: character.energy,
        command: character.command,
        unspent_stat_points: character.unspent_stat_points,
    }
}

/// Level, free points and VIP time of one character; only the world thread changes level and points.
pub(crate) struct LiveCharacter {
    state: Mutex<State>,
    /// Woken by what is saved without waiting for the next periodic save.
    pub(crate) level_reached: Notify,
    vip: EntryVip,
}

/// The grants of the account as one entry of a character may count them.
pub(crate) struct EntryVip {
    pub(crate) account: Arc<AccountVip>,
    /// The read the entry asked for: what older ones found does not count if it failed.
    pub(crate) since: VipRead,
}

struct State {
    level: u16,
    unspent_stat_points: u16,
    /// What changed since entering and is not yet confirmed as stored.
    unsaved: Option<StatPoints>,
}

/// The VIP grants of one account, as the newest read of them left it.
#[derive(Default)]
pub(crate) struct AccountVip {
    reads: AtomicU64,
    grants: Mutex<Grants>,
}

#[derive(Default)]
struct Grants {
    read: u64,
    entitlements: Vec<Entitlement>,
}

/// The order and monotonic start of one account read.
#[derive(Clone, Copy)]
pub(crate) struct VipRead {
    sequence: u64,
    started_at: Instant,
}

impl AccountVip {
    pub(crate) fn start_read(&self) -> VipRead {
        VipRead {
            sequence: self.reads.fetch_add(1, Ordering::Relaxed) + 1,
            started_at: Instant::now(),
        }
    }

    /// Ignores a read that answers after a later one, which may have seen less.
    pub(crate) fn apply(&self, read: VipRead, windows: Vec<VipWindow>) {
        let returned_at = Instant::now();
        let mut grants = self.grants();
        if read.sequence > grants.read {
            *grants = Grants {
                read: read.sequence,
                entitlements: entitlements(windows, read.started_at, returned_at),
            };
        }
    }

    fn grants(&self) -> MutexGuard<'_, Grants> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The grants found by `since` or by a later read.
    fn read_since(&self, since: VipRead) -> Option<MutexGuard<'_, Grants>> {
        Some(self.grants()).filter(|grants| grants.read >= since.sequence)
    }

    /// The bonuses of the packages active now, none if the grants were never read.
    fn bonuses(&self, since: VipRead, catalog: &VipCatalog) -> VipBonuses {
        let now = Instant::now();
        let Some(grants) = self.read_since(since) else {
            return VipBonuses::default();
        };
        let active = grants
            .entitlements
            .iter()
            .filter(|grant| grant.active_at(now))
            .map(|grant| (grant.package.as_str(), grant.overlap));
        catalog.bonuses(active)
    }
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
    /// With grants of its own, for a test that has no account.
    #[cfg(test)]
    pub(crate) fn new(character: &StoredCharacter, windows: Vec<VipWindow>) -> Self {
        let account = Arc::<AccountVip>::default();
        let since = account.start_read();
        account.apply(since, windows);
        Self::of_account(character, EntryVip { account, since })
    }

    pub(crate) fn of_account(character: &StoredCharacter, vip: EntryVip) -> Self {
        Self {
            state: Mutex::new(State {
                level: character.level,
                unspent_stat_points: character.unspent_stat_points,
                unsaved: None,
            }),
            level_reached: Notify::new(),
            vip,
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

    pub(crate) fn vip(&self) -> &AccountVip {
        &self.vip.account
    }

    pub(crate) fn experience_bonus_percent(&self, catalog: &VipCatalog) -> u32 {
        self.vip
            .account
            .bonuses(self.vip.since, catalog)
            .experience_bonus_percent
    }

    pub(crate) fn item_drop_bonus_percent(&self, catalog: &VipCatalog) -> u32 {
        self.vip
            .account
            .bonuses(self.vip.since, catalog)
            .item_drop_bonus_percent
    }
}

fn entitlements(windows: Vec<VipWindow>, started_at: Instant, returned_at: Instant) -> Vec<Entitlement> {
    windows
        .into_iter()
        .filter_map(|window| {
            Some(Entitlement {
                // The database sampled between these instants, so neither end grants latency as a bonus.
                from: returned_at.checked_add(window.starts_in)?,
                until: started_at.checked_add(window.ends_in),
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
        let account = Arc::<AccountVip>::default();
        let since = account.start_read();
        let live = LiveCharacter {
            state: Mutex::new(State {
                level: 1,
                unspent_stat_points: 3,
                unsaved: None,
            }),
            level_reached: Notify::new(),
            vip: EntryVip { account, since },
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
    fn a_read_that_answers_late_does_not_undo_a_later_one() {
        let vip = AccountVip::default();
        let before_the_grant = vip.start_read();
        let after_the_grant = vip.start_read();

        vip.apply(after_the_grant, vec![window("gold", 0, 60)]);
        vip.apply(before_the_grant, Vec::new());

        assert_eq!(vip.grants().entitlements.len(), 1);
    }

    #[test]
    fn an_entry_whose_read_failed_counts_only_what_is_read_from_then_on() {
        let vip = AccountVip::default();
        vip.apply(vip.start_read(), vec![window("gold", 0, 60)]);
        let previous = vip.start_read();
        vip.apply(previous, vec![window("gold", 0, 60)]);
        let failed = vip.start_read();

        assert!(vip.read_since(failed).is_none());
        assert!(vip.read_since(previous).is_some());

        vip.apply(vip.start_read(), vec![window("gold", 0, 60)]);
        assert!(vip.read_since(failed).is_some());
    }

    #[tokio::test]
    async fn a_delayed_read_cannot_extend_a_grant_past_its_expiry() {
        let vip = AccountVip::default();
        let read = vip.start_read();
        let remaining = Duration::from_millis(30);
        let answer = VipWindow {
            ends_in: remaining,
            ..window("gold", 0, 0)
        };

        tokio::time::sleep(remaining + Duration::from_millis(20)).await;
        let returned_at = Instant::now();
        vip.apply(read, vec![answer]);

        let grants = vip.grants();
        assert!(
            grants
                .entitlements
                .iter()
                .all(|grant| grant.until.is_some_and(|until| until <= returned_at))
        );
        assert!(!grants.entitlements.iter().any(|grant| grant.active_at(Instant::now())));
    }

    #[test]
    fn a_grant_counts_only_between_its_start_and_its_end() {
        let started_at = Instant::now();
        let returned_at = started_at + Duration::from_secs(20);
        let grants = entitlements(
            vec![window("running", 0, 60), window("later", 60, 120), window("over", 0, 0)],
            started_at,
            returned_at,
        );

        let active = |at: Instant| {
            grants
                .iter()
                .filter(|grant| grant.active_at(at))
                .map(|grant| grant.package.as_str())
                .collect::<Vec<_>>()
        };

        assert_eq!(active(returned_at), ["running"]);
        assert!(active(started_at + Duration::from_secs(60)).is_empty());
        assert_eq!(active(returned_at + Duration::from_secs(60)), ["later"]);
        assert_eq!(active(started_at + Duration::from_secs(90)), ["later"]);
        assert!(active(started_at + Duration::from_secs(120)).is_empty());
    }
}

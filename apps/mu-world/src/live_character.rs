//! What changes of a character while it is played, shared by the world and its session.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use content::VipCatalog;
use storage::{StoredCharacter, VipWindow};
use tokio::sync::Notify;

/// Level, free points and VIP time of one character, which the loaded row no longer says.
pub(crate) struct LiveCharacter {
    state: Mutex<State>,
    /// Woken by each level, which is saved without waiting for the next periodic save.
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

/// The place of one read among those of its account, taken before it asks.
#[derive(Clone, Copy)]
pub(crate) struct VipRead(u64);

impl AccountVip {
    pub(crate) fn start_read(&self) -> VipRead {
        VipRead(self.reads.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// Ignores a read that answers after a later one, which may have seen less.
    pub(crate) fn apply(&self, read: VipRead, windows: Vec<VipWindow>) {
        let mut grants = self.grants();
        if read.0 > grants.read {
            *grants = Grants {
                read: read.0,
                entitlements: entitlements(windows),
            };
        }
    }

    fn grants(&self) -> MutexGuard<'_, Grants> {
        self.grants.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The grants found by `since` or by a later read.
    fn read_since(&self, since: VipRead) -> Option<MutexGuard<'_, Grants>> {
        Some(self.grants()).filter(|grants| grants.read >= since.0)
    }

    fn experience_bonus_percent(&self, since: VipRead, catalog: &VipCatalog) -> u32 {
        let now = Instant::now();
        let Some(grants) = self.read_since(since) else {
            return 0;
        };
        let active = grants
            .entitlements
            .iter()
            .filter(|grant| grant.active_at(now))
            .map(|grant| (grant.package.as_str(), grant.overlap));
        catalog.bonuses(active).experience_bonus_percent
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

    pub(crate) fn reach(&self, level: u16, unspent_stat_points: u16) {
        let mut state = self.state();
        state.level = level;
        state.unspent_stat_points = unspent_stat_points;
        drop(state);
        self.level_reached.notify_one();
    }

    pub(crate) fn vip(&self) -> &AccountVip {
        &self.vip.account
    }

    pub(crate) fn experience_bonus_percent(&self, catalog: &VipCatalog) -> u32 {
        self.vip.account.experience_bonus_percent(self.vip.since, catalog)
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

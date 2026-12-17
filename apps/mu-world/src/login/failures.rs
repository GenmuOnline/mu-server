use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::IpAddr;
use std::time::Duration;

use tokio::time::Instant;

pub(super) struct Failures {
    accounts: History<String>,
    addresses: History<IpAddr>,
    window: Duration,
    cleaned_at: Instant,
}

impl Failures {
    pub(super) fn new(window: Duration, per_account: usize, per_address: usize) -> Self {
        Self {
            accounts: History::new(per_account),
            addresses: History::new(per_address),
            window,
            cleaned_at: Instant::now(),
        }
    }

    pub(super) fn reached(&mut self, account: &str, address: IpAddr) -> bool {
        let now = Instant::now();
        self.clean(now);
        self.accounts.reached(&account.to_ascii_lowercase(), now, self.window)
            || self.addresses.reached(&address.to_canonical(), now, self.window)
    }

    pub(super) fn record(&mut self, account: &str, address: IpAddr) {
        let now = Instant::now();
        self.clean(now);
        self.accounts.record(account.to_ascii_lowercase(), now);
        self.addresses.record(address.to_canonical(), now);
    }

    fn clean(&mut self, now: Instant) {
        if now.duration_since(self.cleaned_at) >= self.window {
            self.accounts.clean(now, self.window);
            self.addresses.clean(now, self.window);
            self.cleaned_at = now;
        }
    }
}

struct History<Key> {
    failures: HashMap<Key, VecDeque<Instant>>,
    limit: usize,
}

impl<Key: Eq + Hash> History<Key> {
    fn new(limit: usize) -> Self {
        Self {
            failures: HashMap::new(),
            limit,
        }
    }

    fn reached(&self, key: &Key, now: Instant, window: Duration) -> bool {
        self.failures.get(key).is_some_and(|times| {
            times.len() == self.limit && times.front().is_some_and(|time| now.duration_since(*time) < window)
        })
    }

    fn record(&mut self, key: Key, now: Instant) {
        let times = self.failures.entry(key).or_default();
        if times.len() == self.limit {
            times.pop_front();
        }
        times.push_back(now);
    }

    fn clean(&mut self, now: Instant, window: Duration) {
        self.failures
            .retain(|_, times| times.back().is_some_and(|time| now.duration_since(*time) < window));
    }
}

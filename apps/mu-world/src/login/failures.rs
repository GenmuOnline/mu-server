use std::collections::hash_map::Entry;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;

use super::LoginRefusal;

pub(super) struct Failures(Arc<Shared>);

struct Shared {
    state: Mutex<State>,
    updated: Notify,
    window: Duration,
}

struct State {
    accounts: History<String>,
    addresses: History<IpAddr>,
    cleaned_at: Instant,
}

impl Failures {
    pub(super) fn new(window: Duration, per_account: usize, per_address: usize) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::new(State {
                accounts: History::new(per_account),
                addresses: History::new(per_address),
                cleaned_at: Instant::now(),
            }),
            updated: Notify::new(),
            window,
        }))
    }

    pub(super) async fn reserve(&self, account: &str, address: IpAddr) -> Result<Attempt, LoginRefusal> {
        let account = account.to_ascii_lowercase();
        let address = address.to_canonical();
        loop {
            let updated = self.0.updated.notified();
            if self.0.try_reserve(&account, address)? {
                return Ok(Attempt {
                    failures: Arc::clone(&self.0),
                    account,
                    address,
                    failed: false,
                });
            }
            updated.await;
        }
    }
}

impl Shared {
    fn try_reserve(&self, account: &str, address: IpAddr) -> Result<bool, LoginRefusal> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        if now.duration_since(state.cleaned_at) >= self.window {
            state.accounts.clean(now, self.window);
            state.addresses.clean(now, self.window);
            state.cleaned_at = now;
        }
        let account_room = state.accounts.has_room(account, now, self.window)?;
        let address_room = state.addresses.has_room(&address, now, self.window)?;
        if account_room && address_room {
            state.accounts.reserve(account.to_owned());
            state.addresses.reserve(address);
            return Ok(true);
        }
        Ok(false)
    }
}

pub(super) struct Attempt {
    failures: Arc<Shared>,
    account: String,
    address: IpAddr,
    failed: bool,
}

impl Attempt {
    pub(super) fn fail(mut self) {
        self.failed = true;
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        let window = self.failures.window;
        let mut state = self.failures.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        state.accounts.release(&self.account, self.failed, now, window);
        state.addresses.release(&self.address, self.failed, now, window);
        drop(state);
        self.failures.updated.notify_waiters();
    }
}

struct History<Key> {
    entries: HashMap<Key, Attempts>,
    limit: usize,
}

#[derive(Default)]
struct Attempts {
    finished_failures: VecDeque<Instant>,
    pending: usize,
}

impl Attempts {
    fn expire(&mut self, now: Instant, window: Duration) {
        while self
            .finished_failures
            .front()
            .is_some_and(|time| now.duration_since(*time) >= window)
        {
            self.finished_failures.pop_front();
        }
    }

    fn is_empty(&self) -> bool {
        self.pending == 0 && self.finished_failures.is_empty()
    }
}

impl<Key: Eq + Hash> History<Key> {
    fn new(limit: usize) -> Self {
        Self {
            entries: HashMap::new(),
            limit,
        }
    }

    fn has_room<Q>(&self, key: &Q, now: Instant, window: Duration) -> Result<bool, LoginRefusal>
    where
        Key: std::borrow::Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let Some(attempts) = self.entries.get(key) else {
            return Ok(true);
        };
        let recent = attempts
            .finished_failures
            .iter()
            .rev()
            .take_while(|time| now.duration_since(**time) < window)
            .count();
        if recent >= self.limit {
            return Err(LoginRefusal::TooManyAttempts);
        }
        Ok(attempts.pending < self.limit - recent)
    }

    fn reserve(&mut self, key: Key) {
        self.entries.entry(key).or_default().pending += 1;
    }

    fn release(&mut self, key: &Key, failed: bool, now: Instant, window: Duration)
    where
        Key: Clone,
    {
        let Entry::Occupied(mut entry) = self.entries.entry(key.clone()) else {
            return;
        };
        let attempts = entry.get_mut();
        attempts.pending -= 1;
        attempts.expire(now, window);
        if failed {
            attempts.finished_failures.push_back(now);
        }
        if attempts.is_empty() {
            entry.remove();
        }
    }

    fn clean(&mut self, now: Instant, window: Duration) {
        self.entries.retain(|_, attempts| {
            attempts.expire(now, window);
            !attempts.is_empty()
        });
        self.entries.shrink_to_fit();
    }
}

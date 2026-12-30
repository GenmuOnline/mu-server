use std::collections::HashMap;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use crate::session::Place;
use game::PlayerId;
use protocol::Packet;
use runtime::Outbox;
use storage::{AccountId, SessionToken, StoredCharacter};
use tokio::sync::Mutex as AsyncMutex;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use super::Cut;
use super::probe::Probe;
use super::saves::Progress;
use crate::character_inventory::SharedInventory;
use crate::live_character::AccountVip;

#[derive(Default)]
pub(super) struct Accounts(Mutex<HashMap<AccountId, Weak<Account>>>);

impl Accounts {
    pub(super) fn live(&self) -> Vec<Arc<Account>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter_map(Weak::upgrade)
            .collect()
    }

    pub(super) fn get(self: &Arc<Self>, id: AccountId) -> Arc<Account> {
        let mut accounts = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(account) = accounts.get(&id).and_then(Weak::upgrade) {
            return account;
        }
        let account = Arc::new(Account {
            id,
            accounts: Arc::downgrade(self),
            owner: AsyncMutex::default(),
            vip: Arc::default(),
        });
        accounts.insert(id, Arc::downgrade(&account));
        account
    }
}

pub(super) struct Account {
    pub(super) id: AccountId,
    accounts: Weak<Accounts>,
    pub(super) owner: AsyncMutex<Option<Owner>>,
    /// Outlives the entry, so that a grant given during one is not lost.
    pub(super) vip: Arc<AccountVip>,
}

impl Drop for Account {
    fn drop(&mut self) {
        if let Some(accounts) = self.accounts.upgrade() {
            let mut accounts = accounts.0.lock().unwrap_or_else(PoisonError::into_inner);
            if accounts
                .get(&self.id)
                .is_some_and(|account| account.strong_count() == 0)
            {
                accounts.remove(&self.id);
            }
        }
    }
}

pub(super) struct Owner {
    pub(super) token: SessionToken,
    pub(super) permit: Place,
    pub(super) state: OwnerState,
}

pub(super) enum OwnerState {
    Online(Arc<Link>),
    Detached(Detached),
}

#[derive(Clone)]
pub(super) struct Played {
    /// Absent when the world has no death rules.
    pub(super) death: Option<std::sync::Arc<super::death::DeathSession>>,
    pub(super) player: PlayerId,
    pub(super) account: storage::AccountId,
    pub(super) character: Arc<StoredCharacter>,
    pub(super) inventory: SharedInventory,
    pub(super) progress: Arc<Progress>,
    pub(super) last_walk: Option<Instant>,
    pub(super) settings: CachedSettings,
}

impl Played {
    /// The character as loaded, with the level and free points it has now.
    pub(super) fn character_now(&self) -> StoredCharacter {
        let mut current = self.inventory.live.current(&self.character);
        if let Some(ledger) = self
            .death
            .as_ref()
            .and_then(|death| death.handle.reputation_ledger.as_ref())
        {
            let confirmed = ledger.confirmed();
            current.reputation = confirmed.rank.stored_name().into();
            current.murder_count = confirmed.murders;
            current.reputation_progress = i32::try_from(confirmed.progress).unwrap_or(i32::MAX);
        }
        current
    }
}

#[derive(Clone)]
pub(super) enum CachedSettings {
    Known(Option<Packet>),
    Uncertain,
}

impl CachedSettings {
    pub(super) fn packet(&self) -> Option<Packet> {
        match self {
            Self::Known(packet) => packet.clone(),
            Self::Uncertain => None,
        }
    }
}

pub(super) enum Playing {
    Active(Arc<Played>),
    Waiting(Detached),
}

impl Playing {
    pub(super) fn player(&self) -> PlayerId {
        self.played().player
    }

    pub(super) fn played(&self) -> &Arc<Played> {
        match self {
            Self::Active(played) => played,
            Self::Waiting(detached) => &detached.played,
        }
    }
}

pub(super) struct Detached {
    pub(super) played: Arc<Played>,
    pub(super) cut: Cut,
    pub(super) expires: Instant,
    pub(super) alarm: CancellationToken,
}

impl Detached {
    pub(super) fn new(played: Arc<Played>, cut: Cut, expires: Instant) -> Self {
        Self {
            played,
            cut,
            expires,
            alarm: CancellationToken::new(),
        }
    }

    pub(super) fn restart_alarm(&mut self) {
        self.alarm.cancel();
        self.alarm = CancellationToken::new();
    }

    pub(super) fn in_grace(&self) -> bool {
        !self.played.progress.stale.is_completed()
            && !self.played.progress.inventory_expired.is_completed()
            && grace_is_open(self.expires)
    }
}

pub(super) fn grace_is_open(expires: Instant) -> bool {
    expires > Instant::now()
}

impl Drop for Detached {
    fn drop(&mut self) {
        self.alarm.cancel();
    }
}

pub(super) struct Link {
    pub(super) outbox: Outbox,
    pub(super) player_index: u16,
    pub(super) playing: Arc<AsyncMutex<Option<Playing>>>,
    pub(super) probe: Probe,
    pub(super) gone: CancellationToken,
    last_message: AtomicU16,
    #[cfg(test)]
    pub(super) staff_role_reads: std::sync::atomic::AtomicUsize,
    #[cfg(test)]
    pub(super) fail_staff_role_reads: std::sync::atomic::AtomicBool,
    next_move_syntax_audit: Mutex<Option<Instant>>,
    cut: Mutex<Option<(Cut, Instant)>>,
}

impl Link {
    pub(super) fn new(outbox: Outbox, player_index: u16, retained: Option<Detached>) -> Self {
        Self {
            outbox,
            player_index,
            playing: Arc::new(AsyncMutex::new(retained.map(Playing::Waiting))),
            probe: Probe::default(),
            gone: CancellationToken::new(),
            last_message: AtomicU16::new(u16::MAX),
            #[cfg(test)]
            staff_role_reads: Default::default(),
            #[cfg(test)]
            fail_staff_role_reads: Default::default(),
            next_move_syntax_audit: Mutex::default(),
            cut: Mutex::default(),
        }
    }

    pub(super) fn allow_move_syntax_audit(&self, interval: Duration) -> bool {
        let now = Instant::now();
        let mut next = self
            .next_move_syntax_audit
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if next.is_some_and(|deadline| now < deadline) {
            return false;
        }
        *next = Some(now + interval);
        true
    }

    pub(super) fn received(&self, message: u8) {
        self.last_message.store(u16::from(message), Ordering::Relaxed);
    }

    pub(super) fn last_message(&self) -> Option<u8> {
        u8::try_from(self.last_message.load(Ordering::Relaxed)).ok()
    }

    pub(super) fn disconnect(&self, cut: Cut) -> bool {
        let mut disconnected = self.cut.lock().unwrap_or_else(PoisonError::into_inner);
        if disconnected.is_some() {
            return false;
        }
        *disconnected = Some((cut, Instant::now()));
        cut.log(self.player_index);
        self.gone.cancel();
        true
    }

    pub(super) fn cut(&self) -> Option<(Cut, Instant)> {
        *self.cut.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Quiet;

    impl runtime::Session for Quiet {
        fn greeting(&mut self) -> Vec<Packet> {
            Vec::new()
        }

        async fn handle(&mut self, _: Packet) -> runtime::Flow {
            runtime::Flow::Ignore
        }
    }

    async fn audit_links() -> (Link, Link) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (outboxes, mut accepted) = tokio::sync::mpsc::unbounded_channel();
        let shutdown = CancellationToken::new();
        let service = runtime::Service {
            transport: runtime::Transport {
                layer: Arc::new(protocol::Plain),
                encrypted: false,
            },
            limits: runtime::Limits {
                connections: 2,
                connections_per_address: 2,
                request_bytes: 4096,
                outbox_bytes: 4096,
                requests_per_second: 10,
                first_request: Duration::from_secs(60),
                idle: Duration::from_secs(60),
                write: Duration::from_secs(5),
            },
            stats: runtime::Stats::default(),
        };
        let server = tokio::spawn(runtime::serve(
            listener,
            service,
            move |_, outbox| {
                outboxes.send(outbox).unwrap();
                Quiet
            },
            shutdown.clone(),
        ));
        let a = tokio::net::TcpStream::connect(address).await.unwrap();
        let first = Link::new(accepted.recv().await.unwrap(), 1, None);
        let b = tokio::net::TcpStream::connect(address).await.unwrap();
        let second = Link::new(accepted.recv().await.unwrap(), 2, None);
        shutdown.cancel();
        drop((a, b));
        server.await.unwrap();
        (first, second)
    }

    #[tokio::test(start_paused = true)]
    async fn the_audit_interval_expires_at_its_boundary_and_is_per_connection() {
        let (first, second) = audit_links().await;
        let interval = Duration::from_secs(5);
        let millisecond = Duration::from_millis(1);
        assert!(first.allow_move_syntax_audit(interval));
        assert!(!first.allow_move_syntax_audit(interval));
        assert!(second.allow_move_syntax_audit(interval));
        tokio::time::advance(interval - millisecond).await;
        assert!(!first.allow_move_syntax_audit(interval));
        tokio::time::advance(millisecond).await;
        assert!(first.allow_move_syntax_audit(interval));
    }
}

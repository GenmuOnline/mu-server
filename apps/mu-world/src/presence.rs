mod ammunition;
mod consume;
mod creation;
mod cuts;
pub(crate) mod death;
mod gear;
mod ground;
mod ground_expiry;
mod ground_loot;
mod heartbeats;
mod inventory;
pub(crate) use inventory::matches_cursor as item_cursor_matches;
mod jobs;
mod learn;
mod owners;
mod probe;
mod reputation;
mod saves;
mod trade_settlement;
mod vault;
pub(crate) use saves::{TravelDestination, TravelError};
#[cfg(all(test, feature = "obfuscation"))]
pub(crate) use trade_settlement::TradeSubmission;
pub(crate) use vault::{VaultActionGuard, VaultPlayerUnavailable};
mod schedule;
pub(crate) mod shop;
mod staff_roles;
pub(crate) use staff_roles::StaffRoleGuard;
mod stats;

#[cfg(test)]
mod tests;

use std::num::NonZeroU32;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Once};
use std::time::Duration;

use game::PlayerId;
use protocol::Packet;
use protocol::profiles::custom_1_02_09::game::{ClientSettings, Ping};
use runtime::{CloseReason, Outbox};
use storage::{
    AccountId, AfterSave, CharacterId, CharacterRole, Database, Opening, RunId, Selection, SessionObservation,
    SessionToken, StorageError, StoredCharacter, Takeover, WorldId,
};
use tokio::sync::{Semaphore, watch};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::character_inventory::SharedInventory;
use crate::combat::PlayerCombat;
use crate::live_character::EntryVip;
use crate::registry::Presence as RegistryPresence;
use crate::session::Place;
use crate::world_thread::{Introduction, PlayerPosition, ReturningSession, ToWorld, WorldHandle, pending_introduction};

pub(crate) use self::consume::UseRules;
pub(crate) use self::creation::CreationFailure;
use self::cuts::Cuts;
pub(crate) use self::cuts::{Cut, CutCounts};
use self::heartbeats::Heartbeats;
use self::jobs::{Jobs, database_deadline, retry_close};
use self::owners::{Account, Accounts, CachedSettings, Detached, Link, Owner, OwnerState, Played, Playing};
use self::probe::Answer;

#[derive(Clone, Copy)]
pub(crate) struct PresenceLimits {
    pub(crate) staff_role_check: Duration,
    pub(crate) ground_lifetime: Duration,
    pub(crate) ping_wait: Duration,
    pub(crate) save_interval: Duration,
    pub(crate) world_stale_after: Duration,
    pub(crate) reconnect_grace: Duration,
    pub(crate) receipt_retention_floor: Duration,
    pub(crate) receipt_resend: Duration,
    pub(crate) safe_zone_grace: Duration,
    pub(crate) database_connections: NonZeroU32,
    pub(crate) database_timeout: Duration,
    pub(crate) retry_interval: Duration,
}

impl PresenceLimits {
    fn grace(self, in_safe_zone: bool) -> Duration {
        if in_safe_zone {
            self.safe_zone_grace
        } else {
            self.reconnect_grace
        }
    }
}

pub(crate) struct Candidate {
    pub(crate) outbox: Outbox,
    pub(crate) player_index: u16,
    pub(crate) notice: Packet,
    pub(crate) admit: Box<dyn Fn() -> Option<Place> + Send + Sync>,
}

pub(crate) enum OpenPresence {
    Opened(PresenceSession),
    AlreadyOpen,
    VipRequired,
    WorldTaken,
    Full,
    Cancelled,
}

enum Claim {
    Owned {
        token: SessionToken,
        previous: Option<Owner>,
        permit: Option<Place>,
    },
    Refused(OpenPresence),
    Changed,
}

enum Replacement {
    Ready(Place, Option<Detached>),
    NoPlace,
    SessionGone,
}

struct Attempt<'a> {
    candidate: &'a Candidate,
    cancelled: &'a CancellationToken,
}

struct WorldPresence {
    database: Database,
    world_id: WorldId,
    run: RunId,
    required_vip: Option<String>,
    travel_denied_ranks: Arc<[game::Reputation]>,
    world: WorldHandle,
    limits: PresenceLimits,
    registry: watch::Receiver<RegistryPresence>,
    accounts: Arc<Accounts>,
    cuts: Arc<Cuts>,
    jobs: Jobs,
    shutdown_writes: Semaphore,
    expiry_writes: Semaphore,
    heartbeats: Heartbeats,
    world_taken: Once,
    simulation_lost: CancellationToken,
    #[cfg(all(test, feature = "obfuscation"))]
    takeover_gate: tokio::sync::Mutex<Option<tests::TakeoverGate>>,
}

#[derive(Clone)]
pub(crate) struct Presence(Arc<WorldPresence>);

impl Presence {
    pub(crate) fn new(
        database: Database,
        (world_id, run, required_vip, travel_denied_ranks): (WorldId, RunId, Option<String>, Arc<[game::Reputation]>),
        world: WorldHandle,
        limits: PresenceLimits,
        registry: watch::Receiver<RegistryPresence>,
    ) -> Self {
        let jobs = Jobs::default();
        let connections = usize::try_from(limits.database_connections.get())
            .unwrap_or(Semaphore::MAX_PERMITS)
            .min(Semaphore::MAX_PERMITS);
        let presence = Self(Arc::new(WorldPresence {
            heartbeats: Heartbeats::watch(database.clone(), limits, &jobs),
            database,
            world_id,
            run,
            required_vip,
            travel_denied_ranks,
            world,
            limits,
            registry,
            accounts: Arc::default(),
            cuts: Arc::default(),
            jobs,
            shutdown_writes: Semaphore::new(connections),
            expiry_writes: Semaphore::new(1),
            world_taken: Once::new(),
            simulation_lost: CancellationToken::new(),
            #[cfg(all(test, feature = "obfuscation"))]
            takeover_gate: tokio::sync::Mutex::default(),
        }));
        presence.watch_staff_roles();
        presence
    }

    pub(crate) fn economy_open(&self) -> bool {
        self.0.registry.borrow().is_accepting_players
    }

    pub(crate) fn counts(&self) -> CutCounts {
        self.0.cuts.counts()
    }

    pub(crate) fn database_failure(&self) -> CancellationToken {
        self.0.jobs.failed.clone()
    }

    pub(crate) fn stop_reading_simulation(&self) {
        self.0.simulation_lost.cancel();
    }

    pub(crate) async fn shutdown(&self) {
        // Keep detached accounts alive when the grace timers are cancelled.
        let accounts = self.0.accounts.live();
        let draining = self.0.jobs.drain();
        if self.0.simulation_lost.is_cancelled() {
            return draining.await;
        }
        // A retrying exit owns just its own account, so other characters can finish now.
        tokio::join!(draining, self.flush_accounts(accounts));
    }

    pub(crate) async fn open(&self, account: AccountId, candidate: Candidate) -> Result<OpenPresence, StorageError> {
        let active = self.0.jobs.shutdown.child_token();
        let _cancel_when_dropped = active.clone().drop_guard();
        let presence = self.clone();
        // The tracked task can finish settling a transaction after the transport drops this future.
        let Some(opened) = self
            .0
            .jobs
            .spawn(async move { presence.open_account(account, candidate, &active).await })
        else {
            return Ok(OpenPresence::Cancelled);
        };
        match opened.await {
            Ok(result) => result,
            Err(error) => {
                warn!(%error, "session opening task stopped");
                Ok(OpenPresence::Cancelled)
            }
        }
    }

    async fn open_account(
        &self,
        id: AccountId,
        candidate: Candidate,
        cancelled: &CancellationToken,
    ) -> Result<OpenPresence, StorageError> {
        let account = self.0.accounts.get(id);
        // Serialize ownership changes for this account while its reply uses the independent probe.
        let mut current = tokio::select! {
            biased;
            () = cancelled.cancelled() => return Ok(OpenPresence::Cancelled),
            owner = account.owner.lock() => owner,
        };
        loop {
            self.settle(&account, &mut current).await;
            if cancelled.is_cancelled() {
                return Ok(OpenPresence::Cancelled);
            }
            if transfer_closed(current.as_ref()) {
                return Ok(OpenPresence::Full);
            }
            let attempt = Attempt {
                candidate: &candidate,
                cancelled,
            };
            let (token, previous, permit) = match self.claim(&account, &mut current, attempt).await? {
                Claim::Owned {
                    token,
                    previous,
                    permit,
                } => (token, previous, permit),
                Claim::Refused(result) => return Ok(result),
                Claim::Changed => continue,
            };
            let (permit, retained) = match self.replace(previous, permit, token).await? {
                Replacement::Ready(permit, retained) => (permit, retained),
                Replacement::NoPlace => {
                    self.close(token).await;
                    return Ok(OpenPresence::Full);
                }
                Replacement::SessionGone => return Ok(OpenPresence::Cancelled),
            };
            if let Some(detached) = &retained {
                self.arm(account.clone(), token, detached);
            }
            let link = Arc::new(Link::new(candidate.outbox, candidate.player_index, retained));
            *current = Some(Owner {
                token,
                permit,
                state: OwnerState::Online(link.clone()),
            });
            let session = PresenceSession {
                presence: self.clone(),
                account: account.clone(),
                token,
                link,
            };
            if cancelled.is_cancelled() {
                return Ok(OpenPresence::Cancelled);
            }
            return Ok(OpenPresence::Opened(session));
        }
    }

    async fn claim(
        &self,
        account: &Arc<Account>,
        current: &mut Option<Owner>,
        attempt: Attempt<'_>,
    ) -> Result<Claim, StorageError> {
        let opening = database_deadline(
            self.0.limits.database_timeout,
            "open_session",
            self.0.database.open_session_for_vip_run(
                account.id,
                self.0.world_id,
                self.0.run,
                self.0.required_vip.as_deref(),
            ),
        )
        .await?;
        match opening {
            Opening::WorldTaken => Ok(self.world_taken()),
            Opening::VipRequired => Ok(Claim::Refused(OpenPresence::VipRequired)),
            Opening::Opened(token) => {
                self.discard(current.take()).await;
                let permit = (attempt.candidate.admit)();
                Ok(Claim::Owned {
                    token,
                    previous: None,
                    permit,
                })
            }
            Opening::AlreadyOpen {
                world,
                world_seconds_since_seen,
                observation,
            } => {
                if current.as_ref().is_some_and(|owner| !observation.owns(owner.token)) {
                    self.discard(current.take()).await;
                }
                if world != self.0.world_id && !self.0.heartbeats.can_replace(world, world_seconds_since_seen) {
                    return Ok(Claim::Refused(OpenPresence::AlreadyOpen));
                }
                self.claim_open_session(account, current, attempt, &observation).await
            }
        }
    }

    async fn claim_open_session(
        &self,
        account: &Arc<Account>,
        current: &mut Option<Owner>,
        attempt: Attempt<'_>,
        observation: &SessionObservation,
    ) -> Result<Claim, StorageError> {
        let Attempt { candidate, cancelled } = attempt;
        match self.ask(current.as_ref(), &candidate.notice, cancelled).await {
            Answer::Alive => return Ok(Claim::Refused(OpenPresence::AlreadyOpen)),
            Answer::Cancelled => return Ok(Claim::Refused(OpenPresence::Cancelled)),
            Answer::Silent => self.settle(account, current).await,
        }
        if cancelled.is_cancelled() {
            return Ok(Claim::Refused(OpenPresence::Cancelled));
        }
        if transfer_closed(current.as_ref()) {
            return Ok(Claim::Refused(OpenPresence::Full));
        }
        if !self.vip_can_enter(account.id).await? {
            return Ok(Claim::Refused(OpenPresence::VipRequired));
        }
        if cancelled.is_cancelled() {
            return Ok(Claim::Refused(OpenPresence::Cancelled));
        }
        let permit = if current.is_none() {
            let Some(permit) = (candidate.admit)() else {
                return Ok(Claim::Refused(OpenPresence::Full));
            };
            Some(permit)
        } else {
            None
        };
        #[cfg(all(test, feature = "obfuscation"))]
        self.wait_at_takeover_gate().await;
        let takeover = database_deadline(
            self.0.limits.database_timeout,
            "take_over_session",
            self.0.database.take_over_for_vip_run(
                account.id,
                (self.0.world_id, self.0.run, self.0.required_vip.as_deref()),
                observation,
                || {
                    cancelled.is_cancelled()
                        || transfer_closed(current.as_ref())
                        || permit.as_ref().is_some_and(|place| !place.can_transfer())
                },
            ),
        )
        .await?;
        Ok(match takeover {
            Takeover::WorldTaken => self.world_taken(),
            Takeover::VipRequired => Claim::Refused(OpenPresence::VipRequired),
            Takeover::Changed => Claim::Changed,
            Takeover::Replaced(token) => Claim::Owned {
                token,
                previous: current.take(),
                permit,
            },
        })
    }

    async fn vip_can_enter(&self, account: AccountId) -> Result<bool, StorageError> {
        let Some(required) = self.0.required_vip.as_deref() else {
            return Ok(true);
        };
        database_deadline(
            self.0.limits.database_timeout,
            "vip_can_enter",
            self.0.database.vip_can_enter(account, self.0.world_id, required),
        )
        .await
    }

    fn world_taken(&self) -> Claim {
        self.0.world_taken.call_once(|| {
            warn!(
                world = self.0.world_id.number(),
                "refusing logins after another run took the world"
            );
        });
        Claim::Refused(OpenPresence::WorldTaken)
    }

    async fn discard(&self, owner: Option<Owner>) {
        let Some(owner) = owner else {
            return;
        };
        match owner.state {
            OwnerState::Online(link) => {
                self.displace(&link);
                let Some((cut, _)) = link.cut() else {
                    return;
                };
                self.0.cuts.count_cut(cut);
                if let Some(playing) = link.playing.lock().await.take() {
                    match playing {
                        Playing::Active(played) => self.remove_player(Some(played.player)),
                        Playing::Waiting(detached) => self.expire_retained(&detached),
                    }
                }
            }
            OwnerState::Detached(detached) => self.expire_retained(&detached),
        }
    }

    fn displace(&self, link: &Link) {
        link.disconnect(Cut::Replaced {
            last_message: link.last_message(),
        });
        link.outbox.close();
    }

    async fn ask(&self, current: Option<&Owner>, notice: &Packet, cancelled: &CancellationToken) -> Answer {
        let Some(Owner {
            state: OwnerState::Online(link),
            ..
        }) = current
        else {
            return Answer::Silent;
        };
        let Ok(ping) = Ping.write() else {
            return Answer::Cancelled;
        };
        let answer = link
            .probe
            .ask(self.0.limits.ping_wait, cancelled, &link.gone, || {
                link.outbox.push(ping.clone()).is_ok()
            })
            .await;
        if answer == Answer::Alive {
            let _ = link.outbox.push(notice.clone());
        }
        answer
    }

    async fn replace(
        &self,
        previous: Option<Owner>,
        permit: Option<Place>,
        token: SessionToken,
    ) -> Result<Replacement, StorageError> {
        let Some(previous) = previous else {
            return Ok(permit.map_or(Replacement::NoPlace, |permit| Replacement::Ready(permit, None)));
        };
        let mut retained = match previous.state {
            OwnerState::Online(link) => self.replace_link(&link, token).await,
            OwnerState::Detached(detached) if detached.in_grace() => Some(detached),
            OwnerState::Detached(detached) => {
                self.finish_position(&detached.played, token, AfterSave::ReturnToSelection)
                    .await;
                self.expire_retained(&detached);
                None
            }
        };
        if let Some(detached) = &mut retained {
            detached.restart_alarm();
        } else {
            match self.clear_player(token).await {
                Ok(true) => {}
                Ok(false) => return Ok(Replacement::SessionGone),
                Err(error) => {
                    self.close(token).await;
                    return Err(error);
                }
            }
        }
        Ok(Replacement::Ready(previous.permit, retained))
    }

    async fn replace_link(&self, link: &Link, token: SessionToken) -> Option<Detached> {
        self.displace(link);
        let (cut, cut_at) = link.cut()?;
        self.unplug(link, cut, cut_at, (token, AfterSave::ReturnToSelection))
            .await
    }

    async fn settle(&self, account: &Arc<Account>, current: &mut Option<Owner>) {
        let Some(owner) = current.as_mut() else {
            return;
        };
        match &owner.state {
            OwnerState::Online(link) => {
                let Some((cut, cut_at)) = link.cut() else {
                    self.check_online_selection(link.clone(), owner.token, current).await;
                    return;
                };
                if let Some(mut detached) = self
                    .unplug(link, cut, cut_at, (owner.token, AfterSave::CloseSession))
                    .await
                {
                    detached.restart_alarm();
                    self.arm(account.clone(), owner.token, &detached);
                    owner.state = OwnerState::Detached(detached);
                    return;
                }
                if !self.0.simulation_lost.is_cancelled() {
                    self.close(owner.token).await;
                }
                *current = None;
            }
            OwnerState::Detached(detached) if !detached.in_grace() => {
                if !self
                    .finish_position(&detached.played, owner.token, AfterSave::CloseSession)
                    .await
                {
                    self.close(owner.token).await;
                }
                self.expire_retained(detached);
                *current = None;
            }
            OwnerState::Detached(_) => {}
        }
    }

    async fn check_online_selection(&self, link: Arc<Link>, token: SessionToken, current: &mut Option<Owner>) {
        if self.expire_while_online(&link, token).await == RetainedSelection::ReleaseFailed {
            if let Some(Playing::Waiting(detached)) = link.playing.lock().await.take() {
                self.expire_retained(&detached);
            }
            self.close(token).await;
            *current = None;
        }
    }

    async fn unplug(
        &self,
        link: &Link,
        cut: Cut,
        cut_at: Instant,
        exit: (SessionToken, AfterSave),
    ) -> Option<Detached> {
        // A stalled entry may be holding this guard on the simulation thread.
        let Some(playing) = self
            .0
            .simulation_lost
            .run_until_cancelled(link.playing.lock())
            .await?
            .take()
        else {
            self.0.cuts.count_cut(cut);
            return None;
        };
        let played = playing.played().clone();
        let origin = match &playing {
            Playing::Waiting(detached) => {
                self.0.cuts.count_cut(cut);
                detached.cut
            }
            Playing::Active(_) => {
                if matches!(cut, Cut::Replaced { .. }) {
                    self.0.cuts.count_cut(cut);
                }
                cut
            }
        };
        if !played.progress.stopped.is_cancelled()
            && !(played.progress.stale.is_completed() && played.reputation_ledger().is_some())
            && (cut.retains_player() || matches!(cut, Cut::Replaced { .. }))
            && let Some(detached) = self.retain(playing, origin, cut_at).await
        {
            return Some(detached);
        }
        self.finish_position(&played, exit.0, exit.1).await;
        self.remove_player(Some(played.player));
        self.0.cuts.finish_retention(origin, false);
        None
    }

    async fn retain(&self, playing: Playing, origin: Cut, cut_at: Instant) -> Option<Detached> {
        // A reattachment may have reached the world before its socket was cancelled.
        let safe = self
            .0
            .jobs
            .shutdown
            .run_until_cancelled(self.0.world.detach(playing.player()))
            .await??;
        let detached = match playing {
            Playing::Active(played) => Detached::new(played, origin, cut_at + self.0.limits.grace(safe)),
            Playing::Waiting(detached) => detached,
        };
        detached.in_grace().then_some(detached)
    }

    async fn expire_while_online(&self, link: &Link, token: SessionToken) -> RetainedSelection {
        let Some(mut playing) = self.0.simulation_lost.run_until_cancelled(link.playing.lock()).await else {
            return RetainedSelection::Absent;
        };
        let Some(Playing::Waiting(detached)) = playing.as_ref() else {
            return RetainedSelection::Absent;
        };
        if detached.in_grace() {
            return RetainedSelection::Waiting;
        }
        if !self.release_selection(link, token, detached).await {
            return RetainedSelection::ReleaseFailed;
        }
        *playing = None;
        RetainedSelection::Absent
    }

    async fn release_waiting(&self, link: &Link, token: SessionToken) -> bool {
        let mut playing = link.playing.lock().await;
        if link.gone.is_cancelled() {
            return false;
        }
        if let Some(Playing::Waiting(detached)) = playing.as_ref() {
            if !self.release_selection(link, token, detached).await {
                return false;
            }
            *playing = None;
        }
        true
    }

    fn expire_retained(&self, detached: &Detached) {
        self.remove_player(Some(detached.played.player));
        self.0.cuts.finish_retention(detached.cut, false);
    }

    async fn release_selection(&self, link: &Link, token: SessionToken, detached: &Detached) -> bool {
        let saved = self
            .finish_position(&detached.played, token, AfterSave::ReturnToSelection)
            .await;
        if saved {
            self.expire_retained(detached);
            return true;
        }
        link.disconnect(Cut::Transport {
            reason: CloseReason::Refused,
            last_message: link.last_message(),
        });
        link.outbox.close();
        false
    }

    async fn clear_player(&self, token: SessionToken) -> Result<bool, StorageError> {
        let selection = database_deadline(
            self.0.limits.database_timeout,
            "stop_playing",
            self.0.database.stop_playing(token),
        )
        .await?;
        Ok(selection == Selection::Selected)
    }

    async fn select_player(
        &self,
        token: SessionToken,
        character: Option<CharacterId>,
    ) -> Result<Selection, StorageError> {
        database_deadline(
            self.0.limits.database_timeout,
            "play_character",
            self.0.database.play_character(token, character),
        )
        .await
    }

    async fn recover_settings(&self, played: &mut Arc<Played>, expires: Instant) {
        if !matches!(played.settings, CachedSettings::Uncertain) {
            return;
        }
        let character = played.character.id;
        let wait = database_wait(self.0.limits.database_timeout, Some(expires));
        if wait.is_zero() {
            return;
        }
        match database_deadline(wait, "client_settings", self.0.database.client_settings(character)).await {
            Ok(settings) => {
                let packet = settings.and_then(|settings| settings_packet(character, &settings));
                Arc::make_mut(played).settings = CachedSettings::Known(packet);
            }
            Err(problem) => warn!(?character, %problem, "cannot recover client settings"),
        }
    }

    fn arm(&self, account: Arc<Account>, token: SessionToken, detached: &Detached) {
        let alarm = detached.alarm.clone();
        let expires = detached.expires;
        let presence = self.clone();
        let shutdown = self.0.jobs.shutdown.clone();
        let _ = self.0.jobs.spawn(async move {
            tokio::select! {
                biased;
                () = shutdown.cancelled() => return,
                () = alarm.cancelled() => return,
                () = sleep_until(expires) => {}
            }
            presence.finish(account, token).await;
        });
    }

    async fn finish(&self, account: Arc<Account>, token: SessionToken) {
        let mut current = account.owner.lock().await;
        // A cut or grace timeout can finish after the new socket took ownership.
        if current.as_ref().is_some_and(|owner| owner.token == token) {
            self.settle(&account, &mut current).await;
        }
    }

    fn remove_player(&self, player: Option<PlayerId>) {
        if let Some(player) = player {
            let _ = self.0.world.send(ToWorld::Leave { player });
        }
    }

    async fn close(&self, token: SessionToken) {
        if let Err(error) = self.delete_token(token).await {
            warn!(%error, "cannot close account session");
            let presence = self.clone();
            let shutdown = self.0.jobs.shutdown.clone();
            let interval = self.0.limits.retry_interval;
            let pending = self.0.jobs.closing.token();
            let _ = self.0.jobs.spawn(async move {
                let _pending = pending;
                retry_close(interval, &shutdown, || presence.delete_token(token)).await;
            });
        }
    }

    async fn delete_token(&self, token: SessionToken) -> Result<(), StorageError> {
        database_deadline(
            self.0.limits.database_timeout,
            "close_session",
            self.0.database.close_session(token),
        )
        .await
    }
}

impl Cuts {
    fn count_cut(&self, cut: Cut) {
        if matches!(cut, Cut::Replaced { .. }) {
            self.replaced.fetch_add(1, Ordering::Relaxed);
        } else {
            self.finish_retention(cut, false);
        }
    }

    fn finish_retention(&self, cut: Cut, resumed: bool) {
        let counter = match cut {
            Cut::Replaced { .. } => return,
            cut if !cut.retains_player() => &self.left,
            _ if resumed => &self.reconnected,
            _ => &self.expired,
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) enum SaveSettings {
    Saved,
    TooLate,
    SessionGone,
}

#[derive(Clone)]
pub struct TradeLink(
    std::sync::Weak<Link>,
    SessionToken,
    std::sync::Weak<WorldPresence>,
    AccountId,
);

impl TradeLink {
    pub(crate) fn same_link(&self, other: &Self) -> bool {
        std::sync::Weak::ptr_eq(&self.0, &other.0) && self.1 == other.1
    }

    pub(crate) fn is_online(&self) -> bool {
        self.0.upgrade().is_some_and(|link| !link.gone.is_cancelled())
    }

    async fn owns_selection(&self, character: CharacterId, wait: Duration) -> bool {
        let Some(presence) = self.2.upgrade() else { return false };
        matches!(
            tokio::time::timeout(
                wait,
                presence.database.owns_selected_character(
                    storage::InventoryParticipant {
                        character,
                        run: presence.run,
                        token: self.1
                    },
                    presence.world_id,
                )
            )
            .await,
            Ok(Ok(true))
        )
    }
}

#[derive(Clone)]
pub(crate) struct TradePerson {
    pub(crate) name: String,
    pub(crate) level: u16,
}

#[derive(Default)]
pub(crate) struct TradeLease(std::sync::atomic::AtomicU8, #[cfg(test)] pub(crate) TradeRecoveryGate);

#[cfg(test)]
#[derive(Default)]
pub(crate) struct TradeRecoveryGate {
    pub(crate) uncertain: std::sync::atomic::AtomicBool,
    pub(crate) attempts: std::sync::atomic::AtomicUsize,
    pub(crate) first_retry: tokio::sync::Notify,
    pub(crate) release: tokio::sync::Notify,
}

impl TradeLease {
    pub(crate) fn cancel(&self) -> bool {
        self.0
            .compare_exchange(
                0,
                2,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
    }
    pub(crate) fn claim_publication(&self) -> bool {
        self.0
            .fetch_update(
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
                |state| (state != 2).then_some(1),
            )
            .is_ok()
    }
    pub(crate) fn seal(&self) -> bool {
        self.0
            .compare_exchange(
                0,
                1,
                std::sync::atomic::Ordering::AcqRel,
                std::sync::atomic::Ordering::Acquire,
            )
            .is_ok()
    }
}

pub struct TradeReservation {
    pub(crate) people: [TradePerson; 2],
    pub(crate) id: game::trade::TradeId,
    pub(crate) players: [game::PlayerId; 2],
    pub(crate) links: [TradeLink; 2],
    pub(crate) restore: [Option<(Packet, u32)>; 2],
    pub(crate) lease: Arc<TradeLease>,
    gates: [Arc<crate::character_inventory::TradeGate>; 2],
}

impl Drop for TradeReservation {
    fn drop(&mut self) {
        self.lease.cancel();
        for gate in &self.gates {
            gate.release(self.id);
        }
    }
}

impl crate::world_thread::TradePeers {
    fn current_links(&self) -> Option<(Arc<Link>, Arc<Link>)> {
        let [first, second] = &self.links;
        let a = first.0.upgrade()?;
        let b = second.0.upgrade()?;
        if Arc::ptr_eq(&a, &b) || first.1 == second.1 || !first.is_online() || !second.is_online() {
            return None;
        }
        Some((a, b))
    }

    pub async fn item_for_offer(
        &self,
        player: PlayerId,
        source_slot: u8,
        cursor: &[u8],
        wait: Duration,
    ) -> Option<crate::world_thread::TradeItemCandidate> {
        if !matches!(
            game::CharacterSlot::from_index(source_slot),
            Some(game::CharacterSlot::Backpack(_))
        ) {
            return None;
        }
        let side = self.players.iter().position(|&candidate| candidate == player)?;
        let link = self.links[side].0.upgrade()?;
        let playing = tokio::time::timeout(wait, link.playing.lock()).await.ok()?;
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        if played.player != player || !played.inventory.trade.owns(self.id) || link.gone.is_cancelled() {
            return None;
        }
        let state = played.inventory.state.lock().ok()?;
        if state.pending.is_some() || state.economic_operation_is_pending() {
            return None;
        }
        let item = state.slots.get(&source_slot)?;
        if played.owes_death_item(item.id) {
            return None;
        }
        state.backpack.get(item.id)?;
        let definition = state.catalog.validate_instance(&item.instance).ok()?;
        let bytes = crate::profile::items::inventory_bytes(crate::profile::items::Item {
            definition,
            instance: &item.instance,
        })
        .ok()?;
        if !inventory::matches_cursor(cursor, &bytes) {
            return None;
        }
        Some(crate::world_thread::TradeItemCandidate {
            id: item.id.as_u128(),
            snapshot: crate::world_thread::TradeItemSnapshot {
                source_slot,
                instance: item.instance.clone(),
                wire: bytes,
            },
            size: game::Size {
                width: definition.size[0],
                height: definition.size[1],
            },
            bytes,
            restore: (state.packet().ok()?, u32::try_from(state.zen).ok()?),
        })
    }

    pub async fn balance_for_offer(
        &self,
        player: PlayerId,
        wait: Duration,
    ) -> Option<crate::world_thread::TradeBalanceCandidate> {
        let side = self.players.iter().position(|&candidate| candidate == player)?;
        let link = self.links[side].0.upgrade()?;
        let playing = tokio::time::timeout(wait, link.playing.lock()).await.ok()?;
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return None;
        };
        if played.player != player || !played.inventory.trade.owns(self.id) || link.gone.is_cancelled() {
            return None;
        }
        let state = played.inventory.state.lock().ok()?;
        if state.pending.is_some() || state.economic_operation_is_pending() {
            return None;
        }
        Some(crate::world_thread::TradeBalanceCandidate {
            zen: u32::try_from(state.zen).ok()?,
            inventory: state.packet().ok()?,
        })
    }

    pub async fn reserve(self, wait: Duration) -> Option<TradeReservation> {
        let (a, b) = self.current_links()?;
        let [first, second] = &self.links;
        let (low, high, low_player, high_player, low_link, high_link) = if self.players[0] < self.players[1] {
            (&a, &b, self.players[0], self.players[1], first, second)
        } else {
            (&b, &a, self.players[1], self.players[0], second, first)
        };
        let low = tokio::time::timeout(wait, low.playing.lock()).await.ok()?;
        let high = tokio::time::timeout(wait, high.playing.lock()).await.ok()?;
        let (low_inventory, low_character, low_person) = reservable_selection(&low, low_player)?;
        let (high_inventory, high_character, high_person) = reservable_selection(&high, high_player)?;
        if !low_link.owns_selection(low_character, wait).await || !high_link.owns_selection(high_character, wait).await
        {
            return None;
        }
        if !first.is_online() || !second.is_online() {
            return None;
        }
        let gates = reserve_gates(self.id, low_inventory, high_inventory)?;
        let people = order_trade_people(self.players[0] == low_player, low_person, high_person);
        Some(TradeReservation {
            people,
            id: self.id,
            players: self.players,
            links: self.links,
            restore: [None, None],
            lease: Arc::new(TradeLease::default()),
            gates,
        })
    }
}

fn order_trade_people(low_first: bool, low: TradePerson, high: TradePerson) -> [TradePerson; 2] {
    if low_first { [low, high] } else { [high, low] }
}

fn reserve_gates(
    id: game::trade::TradeId,
    low: &crate::character_inventory::SharedInventory,
    high: &crate::character_inventory::SharedInventory,
) -> Option<[Arc<crate::character_inventory::TradeGate>; 2]> {
    let low_state = low.state.try_lock().ok()?;
    let high_state = high.state.try_lock().ok()?;
    if [&*low_state, &*high_state]
        .iter()
        .any(|state| state.pending.is_some() || state.economic_operation_is_pending())
        || !low.trade.reserve(id)
    {
        return None;
    }
    if high.trade.reserve(id) {
        return Some([low.trade.clone(), high.trade.clone()]);
    }
    low.trade.release(id);
    None
}

fn reservable_selection(
    state: &Option<Playing>,
    player: PlayerId,
) -> Option<(&crate::character_inventory::SharedInventory, CharacterId, TradePerson)> {
    let Some(Playing::Active(played)) = state else {
        return None;
    };
    if played.player != player || played.progress.stale.is_completed() || played.progress.stopped.is_cancelled() {
        return None;
    }
    let inventory = played.inventory.state.lock().ok()?;
    if inventory.pending.is_some() || inventory.economic_operation_is_pending() {
        return None;
    }
    Some((
        &played.inventory,
        played.character.id,
        TradePerson {
            name: played.character.name.clone(),
            level: played.inventory.live.level(),
        },
    ))
}

pub(crate) struct PresenceSession {
    presence: Presence,
    account: Arc<Account>,
    token: SessionToken,
    link: Arc<Link>,
}

pub(crate) enum Resume {
    Resumed(PlayerId, SharedInventory),
    Missing,
    Unavailable,
}

#[derive(PartialEq)]
pub(crate) enum RetainedSelection {
    Absent,
    Waiting,
    ReleaseFailed,
}

fn resume_inventory(inventory: &SharedInventory) -> Option<(Packet, u64)> {
    let state = inventory
        .state
        .lock()
        .inspect_err(|error| {
            warn!(character = ?inventory.character, %error, "cannot lock inventory for reconnection");
        })
        .ok()?;
    let packet = state
        .packet()
        .inspect_err(|error| {
            warn!(character = ?inventory.character, %error, "cannot send inventory on reconnection");
        })
        .ok()?;
    Some((packet, state.zen))
}

enum CharacterJobError {
    BeforeStart(StorageError),
    Interrupted(StorageError),
}

impl CharacterJobError {
    fn into_storage_error(self) -> StorageError {
        match self {
            Self::BeforeStart(error) | Self::Interrupted(error) => error,
        }
    }
}

impl PresenceSession {
    pub(crate) fn trade_timeout(&self) -> Duration {
        self.presence.0.limits.database_timeout
    }

    pub(crate) fn trade_link(&self) -> TradeLink {
        TradeLink(
            Arc::downgrade(&self.link),
            self.token,
            Arc::downgrade(&self.presence.0),
            self.account.id,
        )
    }

    pub(crate) fn account_id(&self) -> AccountId {
        self.account.id
    }

    pub(crate) fn world_id(&self) -> i16 {
        self.presence.0.world_id.number()
    }

    pub(crate) fn token(&self) -> SessionToken {
        self.token
    }

    pub(crate) fn run_id(&self) -> RunId {
        self.presence.0.run
    }

    pub(crate) fn allow_move_syntax_audit(&self) -> bool {
        self.link
            .allow_move_syntax_audit(self.presence.0.limits.database_timeout)
    }

    pub(crate) async fn staff_role(&self) -> Result<Option<CharacterRole>, StorageError> {
        #[cfg(test)]
        {
            self.link.staff_role_reads.fetch_add(1, Ordering::Relaxed);
            if self.link.fail_staff_role_reads.load(Ordering::Relaxed) {
                return Err(StorageError::Unavailable("injected staff role read failure".into()));
            }
        }
        let world = &self.presence.0;
        database_deadline(
            world.limits.database_timeout,
            "read character staff role",
            world
                .database
                .active_session_role(self.account_id(), world.world_id, world.run, self.token),
        )
        .await
        .map(Option::flatten)
    }

    pub(crate) async fn active_character_name(&self, player: PlayerId) -> Option<String> {
        let playing = self.link.playing.lock().await;
        match playing.as_ref() {
            Some(Playing::Active(played)) if played.player == player => Some(played.character.name.clone()),
            _ => None,
        }
    }

    pub(crate) async fn lock_staff_role(&self) -> Result<Option<storage::LockedSessionRole>, StorageError> {
        let world = &self.presence.0;
        database_deadline(
            world.limits.database_timeout,
            "lock character staff role",
            world
                .database
                .lock_active_session_role(self.account_id(), world.world_id, world.run, self.token),
        )
        .await
    }

    pub(crate) fn staff_role_deadline(&self) -> tokio::time::Instant {
        tokio::time::Instant::now() + self.presence.0.limits.database_timeout
    }

    /// Whether the selected character has a game master or administrator role.
    pub(crate) async fn is_game_master(&self) -> bool {
        game_master(self.staff_role().await)
    }

    pub(crate) async fn write_character<T: Send + 'static>(
        &self,
        write: impl Future<Output = Result<T, StorageError>> + Send + 'static,
    ) -> Result<T, StorageError> {
        self.character_job(move |deadline| async move {
            let remaining = deadline.saturating_duration_since(Instant::now());
            database_deadline(remaining, "write character", write).await
        })
        .await
        .map_err(CharacterJobError::into_storage_error)?
    }

    async fn character_job<T, Work>(
        &self,
        work: impl FnOnce(Instant) -> Work + Send + 'static,
    ) -> Result<T, CharacterJobError>
    where
        T: Send + 'static,
        Work: Future<Output = T> + Send + 'static,
    {
        let deadline = Instant::now() + self.presence.0.limits.database_timeout;
        // Unplug must not delete the session before the queued write can lock its account.
        let session = tokio::time::timeout_at(deadline, self.link.playing.clone().lock_owned())
            .await
            .map_err(|_| {
                CharacterJobError::BeforeStart(StorageError::Unavailable("lock character session: timed out".into()))
            })?;
        let task = self
            .presence
            .0
            .jobs
            .spawn(async move {
                let _session = session;
                work(deadline).await
            })
            .ok_or_else(|| CharacterJobError::BeforeStart(StorageError::Unavailable("the world is stopping".into())))?;
        task.await.map_err(|error| {
            CharacterJobError::Interrupted(StorageError::Unavailable(format!("character task stopped: {error}")))
        })
    }

    pub(crate) async fn resume(
        &self,
        name: &str,
        intro: impl FnOnce(&StoredCharacter, PlayerPosition, (Packet, u64), &PlayerCombat, bool) -> Option<Vec<Packet>>
        + Send
        + 'static,
    ) -> Resume {
        let mut playing = self.link.playing.clone().lock_owned().await;
        let Some(Playing::Waiting(detached)) = playing.as_mut() else {
            return Resume::Missing;
        };
        if detached.played.character.name.to_lowercase() != name.to_lowercase() {
            return Resume::Missing;
        }
        if !detached.in_grace() {
            return Resume::Missing;
        }
        let Some(session) = self.prepare_return(detached).await else {
            return Resume::Unavailable;
        };
        if !detached.in_grace() {
            return Resume::Missing;
        }
        let (cut, game_master) = (detached.cut, session.game_master);
        let played = detached.played.clone();
        let resumed = Resume::Resumed(played.player, played.inventory.clone());
        let cuts = self.presence.0.cuts.clone();
        let death = played.death.clone();
        // A cancelled request can still be preparing packets on the simulation thread.
        let cancelled = self.link.gone.child_token();
        let _cancel_on_drop = cancelled.clone().drop_guard();
        let position = self
            .presence
            .0
            .world
            .reattach_for_trade(
                played.player,
                (self.link.player_index, self.link.outbox.clone()),
                session,
                move |entry, outbox| {
                    let character = played.character_at_reentry(entry.reputation);
                    let (Some(packet), Some(combat)) = (resume_inventory(&played.inventory), entry.combat) else {
                        return false;
                    };
                    let Some(mut packets) = intro(&character, entry.position, packet, &combat, game_master) else {
                        return false;
                    };
                    packets.extend(played.settings.packet());
                    if cancelled.is_cancelled() || !matches!(&*playing, Some(Playing::Waiting(old)) if old.in_grace()) {
                        return false;
                    }
                    let confirmed = publish_entry(&mut playing, played, outbox, packets);
                    if confirmed {
                        cuts.finish_retention(cut, true);
                    }
                    confirmed
                },
            )
            .await;
        if position.is_none() {
            return Resume::Unavailable;
        }
        if let Some(death) = death {
            death.character_returned();
        }
        resumed
    }

    async fn prepare_return(&self, detached: &mut Detached) -> Option<ReturningSession> {
        // Selecting again would hide a lost selection, so any doubt about it is settled first.
        if self.link.gone.is_cancelled() || !self.presence.settle_doubt(&detached.played, self.token).await {
            return None;
        }
        if !matches!(
            self.presence
                .select_player(self.token, Some(detached.played.character.id))
                .await,
            Ok(Selection::Selected)
        ) || self.link.gone.is_cancelled()
        {
            return None;
        }
        if !self.presence.inventory_fits_return(&detached.played).await {
            return None;
        }
        // The list shown on return is the one in the world, so it must match the saved one first.
        let played = &detached.played;
        if played.progress.skills_unsynced.load(Ordering::Acquire)
            && self.presence.reload_book(played, None).await != Some(true)
        {
            return None;
        }
        self.presence
            .recover_settings(&mut detached.played, detached.expires)
            .await;
        let game_master = self.is_game_master().await;
        (!self.link.gone.is_cancelled()).then(|| ReturningSession {
            trade_link: self.trade_link(),
            game_master,
            identity: (self.world_id(), self.account_id()),
        })
    }

    /// The VIP time of this account on this world, read now and kept up to date for who plays.
    pub(crate) async fn read_vip(&self) -> EntryVip {
        let since = self
            .presence
            .refresh_vip(self.account.id, &self.account.vip, "entry")
            .await;
        EntryVip {
            account: Arc::clone(&self.account.vip),
            since,
        }
    }

    pub(crate) async fn release_expired(&self) -> RetainedSelection {
        self.supervised(|presence, link, token| async move { presence.expire_while_online(&link, token).await })
            .await
            .unwrap_or(RetainedSelection::ReleaseFailed)
    }

    pub(crate) async fn release_retained(&self) -> bool {
        self.supervised(|presence, link, token| async move { presence.release_waiting(&link, token).await })
            .await
            .unwrap_or(false)
    }

    /// Finishes a release even if the request that asked for it is dropped; `None` if it could not run.
    async fn supervised<T, Work>(&self, work: impl FnOnce(Presence, Arc<Link>, SessionToken) -> Work) -> Option<T>
    where
        T: Send + 'static,
        Work: Future<Output = T> + Send + 'static,
    {
        let work = work(self.presence.clone(), self.link.clone(), self.token);
        let task = self.presence.0.jobs.spawn(work)?;
        task.await
            .inspect_err(|error| warn!(%error, "release task stopped"))
            .ok()
    }

    pub(crate) async fn prepare_entry(
        &self,
        character: StoredCharacter,
        inventory: SharedInventory,
        (settings, death): (Option<Packet>, Option<Arc<death::DeathSession>>),
        packets: Vec<Packet>,
    ) -> (impl Drop + use<>, Introduction<PlayerId>) {
        // Take the guard here so the simulation never waits for the connection.
        let mut playing = self.link.playing.clone().lock_owned().await;
        let gone = self.link.gone.clone();
        let account = self.account.id;
        let (progress, confirmed) = self.prepare_position(&character, &inventory, death.clone());
        pending_introduction(move |player, outbox| {
            if gone.is_cancelled() || playing.is_some() {
                return false;
            }
            let played = Arc::new(Played {
                progress,
                player,
                account,
                character: Arc::new(character),
                inventory,
                death,
                last_walk: None,
                settings: CachedSettings::Known(settings),
            });
            if !publish_entry(&mut playing, played, outbox, packets) {
                return false;
            }
            let _ = confirmed.send(player);
            true
        })
    }

    pub(crate) async fn save_settings(
        &self,
        character: CharacterId,
        settings: Vec<u8>,
        packet: Packet,
        leave_deadline: Option<Instant>,
    ) -> Result<SaveSettings, StorageError> {
        let presence = self.presence.clone();
        let link = self.link.clone();
        let token = self.token;
        // Finish caching a committed save even if its connection closes during the write.
        let Some(saved) = self.presence.0.jobs.spawn(async move {
            let mut playing = link.playing.lock().await;
            let Some(Playing::Active(played)) = playing.as_mut() else {
                return Ok(SaveSettings::SessionGone);
            };
            if link.gone.is_cancelled() || played.character.id != character {
                return Ok(SaveSettings::SessionGone);
            }
            let wait = database_wait(presence.0.limits.database_timeout, leave_deadline);
            if wait.is_zero() {
                return Ok(SaveSettings::TooLate);
            }
            let result = tokio::time::timeout(
                wait,
                presence.0.database.save_client_settings(token, character, &settings),
            )
            .await;
            match result {
                Ok(Ok(true)) => {
                    Arc::make_mut(played).settings = CachedSettings::Known(Some(packet));
                    Ok(SaveSettings::Saved)
                }
                Ok(Ok(false)) => Ok(SaveSettings::SessionGone),
                Ok(Err(problem)) => {
                    Arc::make_mut(played).settings = CachedSettings::Uncertain;
                    Err(problem)
                }
                Err(_) if leave_deadline.is_some_and(|deadline| Instant::now() >= deadline) => {
                    Arc::make_mut(played).settings = CachedSettings::Uncertain;
                    Ok(SaveSettings::TooLate)
                }
                Err(_) => {
                    Arc::make_mut(played).settings = CachedSettings::Uncertain;
                    Err(StorageError::Failed("save_client_settings: timed out".to_owned()))
                }
            }
        }) else {
            return Ok(SaveSettings::SessionGone);
        };
        saved
            .await
            .map_err(|problem| StorageError::Failed(format!("save_client_settings: {problem}")))?
    }

    pub(crate) async fn leave_world(&self, response: Packet, keep_session: bool) -> Result<bool, StorageError> {
        let presence = self.presence.clone();
        let link = self.link.clone();
        let token = self.token;
        let Some(task) = self.presence.0.jobs.spawn(async move {
            let mut playing = link.playing.lock().await;
            let Some(Playing::Active(played)) = playing.as_ref() else {
                return Ok(false);
            };
            if link.gone.is_cancelled() {
                return Ok(false);
            }
            let player = played.player;
            let after = if keep_session {
                AfterSave::ReturnToSelection
            } else {
                AfterSave::CloseSession
            };
            let saved = presence.save_position(played, token, after).await?;
            if !saved {
                // An unconfirmed exit leaves cleanup to the disconnect or the new owner.
                return Ok(false);
            }
            *playing = None;
            if !keep_session {
                link.disconnect(Cut::Explicit {
                    last_message: link.last_message(),
                });
            }
            // Publish the committed selection change before the simulation sends the exit reply.
            drop(playing);
            Ok(presence
                .0
                .simulation_lost
                .run_until_cancelled(presence.0.world.finish_exit(player, response))
                .await
                .unwrap_or(false))
        }) else {
            return Ok(false);
        };
        exit_result(task).await
    }

    pub(crate) async fn admit_turn(&self, player: PlayerId) -> bool {
        let playing = self.link.playing.lock().await;
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return false;
        };
        played.player == player
            && !self.link.gone.is_cancelled()
            && !played.progress.stopped.is_cancelled()
            && !played.progress.stale.is_completed()
    }

    pub(crate) async fn admit_walk(&self, now: Instant, interval: Duration) -> bool {
        let mut playing = self.link.playing.lock().await;
        let Some(Playing::Active(played)) = playing.as_mut() else {
            return false;
        };
        !self.link.gone.is_cancelled() && admit_walk(&mut Arc::make_mut(played).last_walk, now, interval)
    }

    pub(crate) fn handling_character_request(&self) -> impl Drop + '_ {
        self.link.probe.handling_request()
    }

    pub(crate) fn pong(&self) {
        self.link.probe.reply();
    }

    pub(crate) fn received(&self, message: u8) {
        self.link.received(message);
    }

    pub(crate) fn disconnect(self, cut: Cut) {
        self.link.disconnect(cut);
    }
}

async fn exit_result(task: tokio::task::JoinHandle<Result<bool, StorageError>>) -> Result<bool, StorageError> {
    match task.await {
        Ok(result) => result,
        Err(error) => {
            warn!(%error, "exit task stopped before reporting its result");
            Ok(false)
        }
    }
}

fn game_master(role: Result<Option<CharacterRole>, StorageError>) -> bool {
    match role {
        Ok(role) => matches!(role, Some(CharacterRole::GameMaster | CharacterRole::Administrator)),
        Err(problem) => {
            warn!(%problem, "cannot read character staff role");
            false
        }
    }
}

fn publish_entry(playing: &mut Option<Playing>, played: Arc<Played>, outbox: &Outbox, packets: Vec<Packet>) -> bool {
    let previous = playing.replace(Playing::Active(played));
    if outbox.push_all(packets).is_err() {
        *playing = previous;
        return false;
    }
    true
}

fn admit_walk(last: &mut Option<Instant>, now: Instant, interval: Duration) -> bool {
    if last.is_some_and(|last| now.duration_since(last) < interval) {
        return false;
    }
    *last = Some(now);
    true
}

impl Drop for PresenceSession {
    fn drop(&mut self) {
        self.link.disconnect(Cut::Transport {
            reason: CloseReason::Ended,
            last_message: self.link.last_message(),
        });
        let presence = self.presence.clone();
        let account = self.account.clone();
        let token = self.token;
        let _ = self
            .presence
            .0
            .jobs
            .spawn(async move { presence.finish(account, token).await });
    }
}

pub(crate) fn settings_packet(character: CharacterId, bytes: &[u8]) -> Option<Packet> {
    ClientSettings {
        settings: bytes.to_vec(),
    }
    .write()
    .inspect_err(|problem| warn!(?character, %problem, "invalid client settings"))
    .ok()
}

fn database_wait(limit: Duration, deadline: Option<Instant>) -> Duration {
    deadline.map_or(limit, |deadline| {
        limit.min(deadline.saturating_duration_since(Instant::now()))
    })
}

fn stale_world(seconds_since_seen: Option<u32>, stale_after: Duration) -> bool {
    seconds_since_seen.is_none_or(|seconds| Duration::from_secs(u64::from(seconds)) >= stale_after)
}

// A replacement uses the current place without going through admission again.
fn transfer_closed(current: Option<&Owner>) -> bool {
    current.is_some_and(|owner| !owner.permit.can_transfer())
}

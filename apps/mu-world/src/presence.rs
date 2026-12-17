mod cuts;
mod heartbeats;
mod jobs;
mod owners;
mod probe;

#[cfg(test)]
mod tests;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Once};
use std::time::Duration;

use crate::session::Place;
use game::PlayerId;
use protocol::Packet;
use protocol::profiles::webzen_1_02i::game::Ping;
use runtime::{CloseReason, Outbox};
use storage::{AccountId, Database, Opening, RunId, SessionObservation, SessionToken, StorageError, Takeover, WorldId};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::world_thread::{ToWorld, WorldHandle};

use self::cuts::Cuts;
pub(crate) use self::cuts::{Cut, CutCounts};
use self::heartbeats::Heartbeats;
use self::jobs::{Jobs, database_deadline, retry_close};
use self::owners::{Account, Accounts, Detached, Link, Owner, OwnerState};
use self::probe::Answer;

#[derive(Clone, Copy)]
pub(crate) struct PresenceLimits {
    pub(crate) ping_wait: Duration,
    pub(crate) world_stale_after: Duration,
    pub(crate) reconnect_grace: Duration,
    pub(crate) safe_zone_grace: Duration,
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

struct Attempt<'a> {
    candidate: &'a Candidate,
    cancelled: &'a CancellationToken,
}

struct WorldPresence {
    database: Database,
    world_id: WorldId,
    run: RunId,
    world: WorldHandle,
    limits: PresenceLimits,
    accounts: Arc<Accounts>,
    cuts: Cuts,
    jobs: Jobs,
    heartbeats: Heartbeats,
    world_taken: Once,
}

#[derive(Clone)]
pub(crate) struct Presence(Arc<WorldPresence>);

impl Presence {
    pub(crate) fn new(
        database: Database,
        world_id: WorldId,
        run: RunId,
        world: WorldHandle,
        limits: PresenceLimits,
    ) -> Self {
        let jobs = Jobs::default();
        Self(Arc::new(WorldPresence {
            heartbeats: Heartbeats::watch(database.clone(), limits, &jobs),
            database,
            world_id,
            run,
            world,
            limits,
            accounts: Arc::default(),
            cuts: Cuts::default(),
            jobs,
            world_taken: Once::new(),
        }))
    }

    pub(crate) fn counts(&self) -> CutCounts {
        self.0.cuts.counts()
    }

    pub(crate) async fn shutdown(&self) {
        self.0.jobs.drain().await;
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
            let (permit, player) = self.replace(previous, permit, token).await;
            let Some(permit) = permit else {
                self.close(token).await;
                return Ok(OpenPresence::Full);
            };
            let link = Arc::new(Link::new(candidate.outbox, candidate.player_index, player));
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
            self.0
                .database
                .open_session_for_run(account.id, self.0.world_id, self.0.run),
        )
        .await?;
        match opening {
            Opening::WorldTaken => Ok(self.world_taken()),
            Opening::Opened(token) => {
                self.discard(current.take());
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
                    self.discard(current.take());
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
        let permit = if current.is_none() {
            let Some(permit) = (candidate.admit)() else {
                return Ok(Claim::Refused(OpenPresence::Full));
            };
            Some(permit)
        } else {
            None
        };
        let takeover = database_deadline(
            self.0.limits.database_timeout,
            "take_over_session",
            self.0
                .database
                .take_over_for_run(account.id, (self.0.world_id, self.0.run), observation, || {
                    cancelled.is_cancelled() || transfer_closed(current.as_ref())
                }),
        )
        .await?;
        Ok(match takeover {
            Takeover::WorldTaken => self.world_taken(),
            Takeover::Changed => Claim::Changed,
            Takeover::Replaced(token) => Claim::Owned {
                token,
                previous: current.take(),
                permit,
            },
        })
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

    fn discard(&self, owner: Option<Owner>) {
        let Some(owner) = owner else {
            return;
        };
        let player = match owner.state {
            OwnerState::Online(link) => {
                link.disconnect(Cut::Replaced {
                    last_message: link.last_message(),
                });
                link.outbox.close();
                self.0.cuts.replaced.fetch_add(1, Ordering::Relaxed);
                link.player
            }
            OwnerState::Detached(detached) => {
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
                Some(detached.player)
            }
        };
        self.remove_player(player);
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
    ) -> (Option<Place>, Option<PlayerId>) {
        let Some(previous) = previous else {
            return (permit, None);
        };
        let player = match previous.state {
            OwnerState::Online(link) => {
                let replaced = link.disconnect(Cut::Replaced {
                    last_message: link.last_message(),
                });
                link.outbox.close();
                if replaced {
                    self.0.cuts.replaced.fetch_add(1, Ordering::Relaxed);
                    self.detach(link.player).await.map(|(player, _)| player)
                } else {
                    self.player_after_cut(&link).await
                }
            }
            OwnerState::Detached(detached) if detached.in_grace() => Some(detached.player),
            OwnerState::Detached(detached) => {
                self.remove_player(Some(detached.player));
                self.clear_character(token).await;
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
                None
            }
        };
        (Some(previous.permit), player)
    }

    async fn player_after_cut(&self, link: &Link) -> Option<PlayerId> {
        let (cut, cut_at) = link.cut()?;
        if let Some((player, _)) = self.during_grace(link, cut, cut_at).await {
            return Some(player);
        }
        self.remove_player(link.player);
        self.count_cut(cut);
        None
    }

    async fn settle(&self, account: &Arc<Account>, current: &mut Option<Owner>) {
        let Some(owner) = current.as_mut() else {
            return;
        };
        match &owner.state {
            OwnerState::Online(link) => {
                let Some((cut, cut_at)) = link.cut() else {
                    return;
                };
                if let Some((player, expires)) = self.during_grace(link, cut, cut_at).await {
                    let alarm = CancellationToken::new();
                    self.arm(account.clone(), owner.token, expires, alarm.clone());
                    owner.state = OwnerState::Detached(Detached { player, expires, alarm });
                    return;
                }
                self.remove_player(link.player);
                self.close(owner.token).await;
                *current = None;
                self.count_cut(cut);
            }
            OwnerState::Detached(detached) if !detached.in_grace() => {
                self.remove_player(Some(detached.player));
                self.close(owner.token).await;
                *current = None;
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
            }
            OwnerState::Detached(_) => {}
        }
    }

    async fn during_grace(&self, link: &Link, cut: Cut, cut_at: Instant) -> Option<(PlayerId, Instant)> {
        if !cut.retains_player() {
            return None;
        }
        let (player, in_safe_zone) = self.detach(link.player).await?;
        let expires = cut_at + self.0.limits.grace(in_safe_zone);
        (expires > Instant::now()).then_some((player, expires))
    }

    fn count_cut(&self, cut: Cut) {
        let counter = if cut.retains_player() {
            &self.0.cuts.expired
        } else {
            &self.0.cuts.left
        };
        counter.fetch_add(1, Ordering::Relaxed);
    }

    async fn detach(&self, player: Option<PlayerId>) -> Option<(PlayerId, bool)> {
        let player = player?;
        self.0.world.detach(player).await.map(|safe| (player, safe))
    }

    fn arm(&self, account: Arc<Account>, token: SessionToken, expires: Instant, alarm: CancellationToken) {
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

    async fn clear_character(&self, token: SessionToken) {
        let cleared = database_deadline(
            self.0.limits.database_timeout,
            "play_character",
            self.0.database.play_character(token, None),
        )
        .await;
        if let Err(error) = cleared {
            warn!(%error, "cannot clear account session's character");
        }
    }

    async fn close(&self, token: SessionToken) {
        if let Err(error) = self.delete_token(token).await {
            warn!(%error, "cannot close account session");
            let presence = self.clone();
            let shutdown = self.0.jobs.shutdown.clone();
            let interval = self.0.limits.retry_interval;
            let _ = self.0.jobs.spawn(async move {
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

pub(crate) struct PresenceSession {
    presence: Presence,
    account: Arc<Account>,
    token: SessionToken,
    link: Arc<Link>,
}

impl PresenceSession {
    pub(crate) fn token(&self) -> SessionToken {
        self.token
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

fn stale_world(seconds_since_seen: Option<u32>, stale_after: Duration) -> bool {
    seconds_since_seen.is_none_or(|seconds| Duration::from_secs(u64::from(seconds)) >= stale_after)
}

// A replacement uses the current place without going through admission again.
fn transfer_closed(current: Option<&Owner>) -> bool {
    current.is_some_and(|owner| !owner.permit.can_transfer())
}

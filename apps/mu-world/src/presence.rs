mod cuts;
mod jobs;
mod owners;
mod probe;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use crate::session::Place;
use game::PlayerId;
use protocol::Packet;
use protocol::profiles::webzen_1_02i::game::Ping;
use runtime::{CloseReason, Outbox};
use storage::{
    AccountId, CharacterId, Database, Opening, RunId, SessionObservation, SessionToken, StorageError, StoredCharacter,
    Takeover, WorldId,
};
use tokio::time::{Instant, sleep_until};
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::world_thread::{PlayerPosition, ToWorld, WorldHandle};

use self::cuts::Cuts;
pub(crate) use self::cuts::{Cut, CutCounts};
use self::jobs::{Jobs, database_deadline, retry_close};
use self::owners::{Account, Accounts, Detached, Link, Owner, OwnerState, Played, Playing};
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
        Self(Arc::new(WorldPresence {
            database,
            world_id,
            run,
            world,
            limits,
            accounts: Arc::default(),
            cuts: Cuts::default(),
            jobs: Jobs::default(),
        }))
    }

    pub(crate) fn counts(&self) -> CutCounts {
        self.0.cuts.counts()
    }

    pub(crate) async fn shutdown(&self) {
        self.0.jobs.drain().await;
    }

    pub(crate) async fn open(
        &self,
        account: AccountId,
        candidate: Candidate,
        cancelled: &CancellationToken,
    ) -> Result<OpenPresence, StorageError> {
        if cancelled.is_cancelled() {
            return Ok(OpenPresence::Cancelled);
        }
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
        let opened = tokio::select! {
            biased;
            () = cancelled.cancelled() => return Ok(OpenPresence::Cancelled),
            opened = opened => opened,
        };
        match opened {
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
            let (permit, retained) = self.replace(previous, permit, token).await;
            let Some(permit) = permit else {
                self.close(token).await;
                return Ok(OpenPresence::Full);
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
            self.0
                .database
                .open_session_for_run(account.id, self.0.world_id, self.0.run),
        )
        .await?;
        match opening {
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
                if world != self.0.world_id && !stale_world(world_seconds_since_seen, self.0.limits.world_stale_after) {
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
                    cancelled.is_cancelled()
                }),
        )
        .await?;
        Ok(match takeover {
            Takeover::Changed => Claim::Changed,
            Takeover::Replaced(token) => Claim::Owned {
                token,
                previous: current.take(),
                permit,
            },
        })
    }

    async fn discard(&self, owner: Option<Owner>) {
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
                link.playing.lock().await.take().map(|playing| playing.player())
            }
            OwnerState::Detached(detached) => {
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
                Some(detached.played.player)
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
    ) -> (Option<Place>, Option<Detached>) {
        let Some(previous) = previous else {
            return (permit, None);
        };
        let mut retained = match previous.state {
            OwnerState::Online(link) => self.replace_link(&link).await,
            OwnerState::Detached(detached) if detached.in_grace() => Some(detached),
            OwnerState::Detached(detached) => {
                self.remove_player(Some(detached.played.player));
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
                None
            }
        };
        if let Some(detached) = &mut retained {
            detached.restart_alarm();
        } else {
            self.clear_player(token).await;
        }
        (Some(previous.permit), retained)
    }

    async fn replace_link(&self, link: &Link) -> Option<Detached> {
        let replaced = link.disconnect(Cut::Replaced {
            last_message: link.last_message(),
        });
        link.outbox.close();
        let (cut, cut_at) = link.cut()?;
        let retained = self.unplug(link, replaced || cut.retains_player(), cut_at).await;
        if replaced {
            self.0.cuts.replaced.fetch_add(1, Ordering::Relaxed);
        } else if retained.is_none() {
            self.count_cut(cut);
        }
        retained
    }

    async fn settle(&self, account: &Arc<Account>, current: &mut Option<Owner>) {
        let Some(owner) = current.as_mut() else {
            return;
        };
        match &owner.state {
            OwnerState::Online(link) => {
                let Some((cut, cut_at)) = link.cut() else {
                    self.expire_while_online(link, owner.token).await;
                    return;
                };
                if let Some(mut detached) = self.unplug(link, cut.retains_player(), cut_at).await {
                    detached.restart_alarm();
                    self.arm(account.clone(), owner.token, &detached);
                    owner.state = OwnerState::Detached(detached);
                    return;
                }
                self.close(owner.token).await;
                *current = None;
                self.count_cut(cut);
            }
            OwnerState::Detached(detached) if !detached.in_grace() => {
                self.remove_player(Some(detached.played.player));
                self.close(owner.token).await;
                *current = None;
                self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
            }
            OwnerState::Detached(_) => {}
        }
    }

    async fn unplug(&self, link: &Link, retain: bool, cut_at: Instant) -> Option<Detached> {
        let playing = link.playing.lock().await.take()?;
        let player = playing.player();
        if retain && let Some(detached) = self.retain(playing, cut_at).await {
            return Some(detached);
        }
        self.remove_player(Some(player));
        None
    }

    async fn retain(&self, playing: Playing, cut_at: Instant) -> Option<Detached> {
        // A reattachment may have reached the world before its socket was cancelled.
        let safe = self.0.world.detach(playing.player()).await?;
        let detached = match playing {
            Playing::Active(played) => Detached::new(played, cut_at + self.0.limits.grace(safe)),
            Playing::Waiting(detached) => detached,
        };
        detached.in_grace().then_some(detached)
    }

    async fn expire_while_online(&self, link: &Link, token: SessionToken) {
        let mut playing = link.playing.lock().await;
        let Some(Playing::Waiting(detached)) = playing.as_ref() else {
            return;
        };
        if !detached.in_grace() {
            self.remove_player(Some(detached.played.player));
            self.clear_player(token).await;
            *playing = None;
            self.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
        }
    }

    async fn clear_player(&self, token: SessionToken) {
        if let Err(error) = database_deadline(
            self.0.limits.database_timeout,
            "play_character",
            self.0.database.play_character(token, None),
        )
        .await
        {
            warn!(%error, "cannot clear account session's character");
        }
    }

    fn count_cut(&self, cut: Cut) {
        let counter = if cut.retains_player() {
            &self.0.cuts.expired
        } else {
            &self.0.cuts.left
        };
        counter.fetch_add(1, Ordering::Relaxed);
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

pub(crate) enum Resume {
    Resumed(PlayerId, CharacterId),
    Missing,
    Unavailable,
}

impl PresenceSession {
    pub(crate) fn account_id(&self) -> AccountId {
        self.account.id
    }

    pub(crate) fn token(&self) -> SessionToken {
        self.token
    }

    pub(crate) async fn resume(
        &self,
        name: &str,
        intro: impl FnOnce(&StoredCharacter, PlayerPosition) -> Option<Vec<Packet>> + Send + 'static,
    ) -> Resume {
        let mut playing = self.link.playing.lock().await;
        let Some(Playing::Waiting(detached)) = playing.as_ref() else {
            return Resume::Missing;
        };
        if detached.played.character.name.to_lowercase() != name.to_lowercase() {
            return Resume::Missing;
        }
        if !detached.in_grace() {
            return Resume::Missing;
        }
        if self.link.gone.is_cancelled() {
            return Resume::Unavailable;
        }
        let played = detached.played.clone();
        let for_intro = played.clone();
        let position = self
            .presence
            .0
            .world
            .reattach(
                played.player,
                self.link.player_index,
                self.link.outbox.clone(),
                move |position| intro(&for_intro.character, position),
            )
            .await;
        if position.is_none() {
            return Resume::Unavailable;
        }
        let resumed = Resume::Resumed(played.player, played.character.id);
        *playing = Some(Playing::Active(played));
        self.presence.0.cuts.reconnected.fetch_add(1, Ordering::Relaxed);
        resumed
    }

    pub(crate) async fn release_retained(&self) -> bool {
        let mut playing = self.link.playing.lock().await;
        if self.link.gone.is_cancelled() {
            return false;
        }
        if let Some(Playing::Waiting(detached)) = playing.as_ref() {
            self.presence.remove_player(Some(detached.played.player));
            self.presence.clear_player(self.token).await;
            self.presence.0.cuts.expired.fetch_add(1, Ordering::Relaxed);
            *playing = None;
        }
        true
    }

    pub(crate) async fn entered(&self, character: StoredCharacter, player: PlayerId) -> bool {
        let mut playing = self.link.playing.lock().await;
        if self.link.gone.is_cancelled() || playing.is_some() {
            self.presence.remove_player(Some(player));
            return false;
        }
        *playing = Some(Playing::Active(Arc::new(Played { player, character })));
        true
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

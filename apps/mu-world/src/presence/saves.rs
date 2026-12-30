use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, Weak};
use std::time::Duration;

use game::PlayerId;
use storage::{
    AccountId, AfterSave, CharacterCondition, CharacterPosition, CharacterSave, DeathPenalty, DeathSave, DeathWrite,
    PositionSave, Recovery, SaveResult, SaveVersion, SessionToken, StatPoints, StorageError, StoredCharacter,
    VipWindow,
};
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::{Instant, sleep_until, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};

use super::death::{DeathSession, Untrusted};
use super::gear::GearAttempt;
use super::schedule::{first_save, next_save};
use super::{Account, OwnerState, Played, Presence, PresenceSession, database_deadline};
use crate::character_inventory::SharedInventory;
use crate::live_character::{AccountVip, LiveCharacter, VipRead, stat_points_of};

mod exit;
mod reconcile;
mod travel;
pub(crate) use travel::{TravelDestination, TravelError};

/// Why something a use needs written is not.
pub(super) enum Blocked {
    /// The write may succeed later; only this use is refused.
    ForNow,
    /// The token no longer writes this character.
    SelectionLost,
}

fn with_points(character: StoredCharacter, points: StatPoints) -> StoredCharacter {
    StoredCharacter {
        level: points.level,
        strength: points.strength,
        agility: points.agility,
        vitality: points.vitality,
        energy: points.energy,
        command: points.command,
        unspent_stat_points: points.unspent_stat_points,
        ..character
    }
}

// Shared across reconnects and copy-on-write updates of the walk and settings caches.
pub(super) struct Progress {
    pub(super) checkpoint: Mutex<Checkpoint>,
    pub(super) stopped: CancellationToken,
    pub(super) stale: Once,
    /// The inventory must be loaded again, even if this token can still save position.
    pub(super) inventory_expired: Once,
    /// A milestone writer already waits for the checkpoint.
    pub(super) milestone_queued: AtomicBool,
    /// A write found the selection lost: nothing more is spent until ownership is confirmed.
    pub(super) disowned: AtomicBool,
    /// The skills in the world may differ from the saved ones until they are read and installed again.
    pub(super) skills_unsynced: AtomicBool,
    /// A write found the selection lost and nobody could say whose it is; a return must not trust memory.
    pub(super) selection_doubted: AtomicBool,
}

impl Progress {
    pub(super) fn may_spend(&self) -> bool {
        !self.stopped.is_cancelled()
            && !self.stale.is_completed()
            && !self.inventory_expired.is_completed()
            && !self.selection_in_question()
    }

    fn selection_in_question(&self) -> bool {
        self.disowned.load(Ordering::Acquire) || self.selection_doubted.load(Ordering::Acquire)
    }

    /// Only with the checkpoint held, so that an older answer cannot clear a newer loss.
    pub(super) fn selection_verified(&self) {
        self.disowned.store(false, Ordering::Release);
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.stopped.cancel();
    }
}

pub(super) struct Checkpoint {
    pub(super) version: SaveVersion,
    position: CharacterPosition,
    condition: Option<CharacterCondition>,
    /// The level and points as stored.
    points: StatPoints,
    pub(super) uncertain: Option<CharacterSave>,
    pub(super) pending_death: Option<DeathPenalty>,
    pub(super) gear: Option<GearAttempt>,
    /// Told what each write stored, so that it stops offering it.
    pub(super) live: Arc<LiveCharacter>,
    exit: exit::ExitState,
}

impl Checkpoint {
    /// A confirmed write of everything in `save`; what it left out stays as stored.
    pub(super) fn confirm(&mut self, version: SaveVersion, save: CharacterSave) {
        self.condition = save.condition.or(self.condition);
        self.points = save.stat_points.unwrap_or(self.points);
        self.live.confirm(save.stat_points);
        self.moved(version, save.position.position);
    }

    pub(super) fn position(&self) -> CharacterPosition {
        self.position
    }

    /// A confirmed write that changed only where the character is.
    fn moved(&mut self, version: SaveVersion, position: CharacterPosition) {
        self.version = version;
        self.position = position;
        self.uncertain = None;
    }

    pub(super) fn death_write(&self, account: AccountId, mut save: DeathSave) -> DeathWrite {
        let current = self.live.unsaved().filter(|points| points.level == save.level);
        if self.points.level > save.level {
            save.level = self.points.level;
            save.condition.experience = None;
            save.stat_points = None;
        } else if current.is_some() || self.points.level == save.level {
            save.stat_points = current;
        }
        DeathWrite {
            account,
            expected: self.version,
            save,
        }
    }

    /// A receipt can arrive after this checkpoint has already confirmed a later write.
    pub(super) fn resolve_death(&mut self, penalty: &DeathPenalty, committed: bool) {
        if self
            .pending_death
            .as_ref()
            .is_some_and(|pending| pending.id == penalty.id)
        {
            self.pending_death = None;
        }
        if committed
            && let Some(write) = penalty.save
            && self.version == write.expected
            && let Some(version) = write.expected.next()
        {
            let save = write.save;
            self.confirm(
                version,
                CharacterSave {
                    position: PositionSave {
                        character: penalty.character,
                        expected: write.expected,
                        position: save.position,
                    },
                    condition: Some(save.condition),
                    stat_points: save.stat_points,
                },
            );
            self.points.level = save.level;
        }
    }

    fn holds(&self, save: CharacterSave) -> bool {
        self.position == save.position.position
            && save.stat_points.is_none()
            && save.condition.is_none_or(|condition| self.condition == Some(condition))
    }
}

/// What the simulation says has to be stored.
#[derive(Clone, Copy)]
struct Sample {
    fallen: bool,
    position: CharacterPosition,
    condition: Option<CharacterCondition>,
    growth: Option<StatPoints>,
}

/// A level is only written with the experience of its own snapshot; until then its points wait too.
fn writable_growth(
    growth: Option<StatPoints>,
    stored_level: u16,
    condition: Option<CharacterCondition>,
) -> Option<StatPoints> {
    growth.filter(|points| points.level == stored_level || condition.is_some_and(|value| value.experience.is_some()))
}

fn stored_condition(character: &StoredCharacter) -> CharacterCondition {
    CharacterCondition {
        experience: Some(character.experience),
        health: character.current_health,
        mana: character.current_mana,
    }
}

// A save brought forward by a level leaves the periodic one where it was.
fn due_after(due: Instant, interval: Duration, started: Instant) -> Instant {
    if started < due {
        return due;
    }
    next_save(due, interval, started)
}

fn stored_position(character: &StoredCharacter) -> CharacterPosition {
    CharacterPosition {
        map_number: character.map_number,
        x: character.position_x,
        y: character.position_y,
        facing_direction: character.facing_direction,
    }
}

impl Played {
    /// A checkpoint can keep the respawn resources while the experience waits for the charge.
    fn storable(&self, sample: Sample, periodic: bool) -> Option<CharacterCondition> {
        let mut condition = sample.condition?;
        if periodic && self.owes_zen() {
            if !sample.fallen {
                return None;
            }
            condition.experience = None;
        }
        Some(condition)
    }

    fn position_saved(&self, outcome: Option<SaveResult>) -> bool {
        let reason = match outcome {
            Some(SaveResult::Saved(_)) => return true,
            Some(SaveResult::Stale) => return false,
            Some(SaveResult::NotPlaying) => "cannot confirm ownership of the selected character",
            None => "no final position was saved",
        };
        warn!(character = %self.character.name, "{reason}");
        false
    }

    /// The death whose debt may be keeping a reached level out of the store.
    async fn level_held(&self) -> Option<Arc<DeathSession>> {
        let stored = self.confirmed_points().await.level;
        self.death.clone().filter(|_| self.inventory.live.level() > stored)
    }

    async fn confirmed_points(&self) -> StatPoints {
        self.progress.checkpoint.lock().await.points
    }

    pub(super) fn stale_position(&self) -> SaveResult {
        self.progress.stale.call_once(|| {
            warn!(character = %self.character.name, "discarding local position because the stored revision changed");
        });
        SaveResult::Stale
    }

    /// What the store just answered about this selection; called with the checkpoint held.
    fn note_answer(&self, result: SaveResult) {
        match result {
            SaveResult::Saved(_) => self.progress.selection_verified(),
            SaveResult::Stale => drop(self.stale_position()),
            SaveResult::NotPlaying => {}
        }
    }
}

impl PresenceSession {
    pub(super) fn prepare_position(
        &self,
        character: &StoredCharacter,
        inventory: &SharedInventory,
        death: Option<Arc<DeathSession>>,
    ) -> (Arc<Progress>, tokio::sync::oneshot::Sender<PlayerId>) {
        let stopped = CancellationToken::new();
        let progress = Arc::new(Progress {
            checkpoint: Mutex::new(Checkpoint {
                version: character.save_version,
                position: stored_position(character),
                condition: Some(stored_condition(character)),
                points: stat_points_of(character),
                uncertain: None,
                pending_death: None,
                gear: None,
                live: Arc::clone(&inventory.live),
                exit: exit::ExitState::default(),
            }),
            stopped: stopped.clone(),
            stale: Once::new(),
            inventory_expired: Once::new(),
            milestone_queued: AtomicBool::new(false),
            disowned: AtomicBool::new(false),
            skills_unsynced: AtomicBool::new(false),
            selection_doubted: AtomicBool::new(false),
        });
        let account = Arc::downgrade(&self.account);
        let presence = self.presence.clone();
        let live = Arc::clone(&inventory.live);
        let charges = (presence.clone(), account.clone(), stopped.clone());
        let (confirmed, entered) = tokio::sync::oneshot::channel();
        let _ = self.presence.0.jobs.spawn(async move {
            let Some(Ok(player)) = presence.0.jobs.shutdown.run_until_cancelled(entered).await else {
                return;
            };
            let due = first_save(Instant::now(), presence.0.limits.save_interval, player);
            if let Some(death) = death {
                charge_deaths(charges, player, death);
            }
            presence.periodic_saves(account, (player, live), stopped, due).await;
        });
        (progress, confirmed)
    }
}

fn charge_deaths(
    (presence, account, stopped): (Presence, Weak<Account>, CancellationToken),
    player: PlayerId,
    death: Arc<DeathSession>,
) {
    let spawner = presence.clone();
    if let Some(reputation) = death.handle.reputation_ledger.clone() {
        let (presence, account, stopped) = (presence.clone(), account.clone(), stopped.clone());
        let _ = spawner.0.jobs.spawn(async move {
            presence.reputation_writes(account, player, stopped, reputation).await;
        });
    }
    let _ = spawner.0.jobs.spawn(async move {
        presence.death_charges(account, player, stopped, death).await;
    });
}

// Release both guards before calling the simulation or SQL so this player can keep walking.
pub(super) async fn current_player(account: &Weak<Account>, player: PlayerId) -> Option<(SessionToken, Arc<Played>)> {
    let account = account.upgrade()?;
    let owner = account.owner.lock().await;
    let current = owner.as_ref()?;
    let played = match &current.state {
        OwnerState::Online(link) => link.playing.lock().await.as_ref()?.played().clone(),
        OwnerState::Detached(detached) => detached.played.clone(),
    };
    (played.player == player).then_some((current.token, played))
}

// Never returns when no level is held.
async fn paid(held: Option<Arc<DeathSession>>) {
    match held {
        Some(death) => death.handle.inbox.settled().await,
        None => std::future::pending().await,
    }
}

struct SaveTiming {
    idle: IdlePosition,
    deadline: Option<Instant>,
}

struct WriteTiming {
    after: AfterSave,
    deadline: Option<Instant>,
}

enum IdlePosition {
    Skip,
    Verify,
}

impl IdlePosition {
    fn after_check(resolved: bool) -> Self {
        if resolved { Self::Skip } else { Self::Verify }
    }
}

/// What the store says about the selection a return would keep.
enum Standing {
    Proven,
    NotPlaying,
    Lost,
}

/// Says why the doubt stays and refuses the return.
fn warned_unsettled(played: &Played, error: &StorageError) -> bool {
    warn!(character = ?played.character.id, %error, "cannot tell whether the selection stands");
    false
}

/// The probe of an idle checkpoint was never sent, so a later revision that matches it is another writer's.
fn proves_selection(found: Recovery, sent: bool) -> bool {
    found == Recovery::NotCommitted || (sent && matches!(found, Recovery::Committed(_)))
}

fn discard_lost_selection(played: &Played) {
    played.progress.stale.call_once(|| {
        warn!(character = %played.character.name, "discarding local progress because the selection is lost");
    });
}

impl Presence {
    async fn wait_for_save(
        &self,
        account: &Weak<Account>,
        stopped: &CancellationToken,
        (player, live): &(PlayerId, Arc<LiveCharacter>),
        (wake, held): (Instant, Option<Arc<DeathSession>>),
    ) -> Option<(SessionToken, Arc<Played>)> {
        tokio::select! {
            biased;
            () = self.0.jobs.shutdown.cancelled() => None,
            () = stopped.cancelled() => None,
            current = async {
                // A level is stored as soon as it is reached, or as soon as no debt hides it.
                tokio::select! {
                    () = sleep_until(wake) => {}
                    () = live.level_reached.notified() => {}
                    () = paid(held) => {}
                }
                current_player(account, *player).await
            } => current,
        }
    }

    async fn save_and_refresh(
        &self,
        account: &Weak<Account>,
        token: SessionToken,
        played: Arc<Played>,
        timing: SaveTiming,
    ) -> (Result<bool, StorageError>, Option<Arc<DeathSession>>) {
        let written = Arc::clone(&played);
        let saved = self.periodic_save(account, token, played, timing).await;
        // Read after the write, so that a slow read never delays it.
        self.refresh_vip(written.account, written.inventory.live.vip(), "save")
            .await;
        (saved, written.level_held().await)
    }

    async fn periodic_saves(
        &self,
        account: Weak<Account>,
        (player, live): (PlayerId, Arc<LiveCharacter>),
        stopped: CancellationToken,
        mut due: Instant,
    ) {
        let limits = self.0.limits;
        let mut retry = limits.retry_interval.min(limits.save_interval);
        let mut wake = due;
        let mut idle = IdlePosition::Skip;
        let mut held = None;
        let watched = (player, live);
        loop {
            let current = self
                .wait_for_save(&account, &stopped, &watched, (wake, held.take()))
                .await;
            let Some((token, played)) = current else { return };
            let started = Instant::now();
            let timing = SaveTiming {
                idle,
                deadline: Some(due),
            };
            let (saved, still_held) = self.save_and_refresh(&account, token, played, timing).await;
            held = still_held;
            match saved {
                Ok(resolved) => {
                    // A busy session may return to its original cell before we can check it again.
                    idle = IdlePosition::after_check(resolved);
                    // A deadline crossed during SQL asks for one fresh snapshot; a save brought forward keeps it.
                    due = due_after(due, limits.save_interval, started);
                    wake = due;
                    retry = limits.retry_interval.min(limits.save_interval);
                }
                Err(error) => {
                    idle = IdlePosition::Verify;
                    warn!(?player, %error, "cannot save position, retrying");
                    wake = Instant::now() + retry;
                    retry = retry.saturating_mul(2).min(limits.save_interval);
                }
            }
        }
    }

    pub(super) async fn vip_windows(&self, account: AccountId) -> Result<Vec<VipWindow>, StorageError> {
        database_deadline(
            self.0.limits.database_timeout,
            "vip_windows",
            self.0.database.vip_windows(account, self.0.world_id),
        )
        .await
    }

    /// Applies a grant just given to whoever of the account is playing or about to.
    pub(crate) async fn vip_granted(&self, granted: AccountId) {
        let accounts = self.0.accounts.live();
        if let Some(account) = accounts.iter().find(|account| account.id == granted) {
            self.refresh_vip(granted, &account.vip, "grant").await;
        }
    }

    // A grant given by another process counts from the next save; a failed read keeps the last grants.
    pub(super) async fn refresh_vip(&self, account: AccountId, vip: &AccountVip, on: &'static str) -> VipRead {
        let read = vip.start_read();
        match self.vip_windows(account).await {
            Ok(windows) => vip.apply(read, windows),
            Err(error) => warn!(%error, on, "cannot read the VIP grants"),
        }
        read
    }

    pub(super) async fn save_position(
        &self,
        played: &Played,
        token: SessionToken,
        after: AfterSave,
    ) -> Result<bool, StorageError> {
        if played.progress.stale.is_completed() {
            return self.finish_stale_position(played, token).await;
        }
        let outcome = self
            .save_checkpoint(
                played,
                token,
                after,
                SaveTiming {
                    idle: IdlePosition::Skip,
                    deadline: None,
                },
            )
            .await?;
        if played.progress.stale.is_completed() {
            return self.finish_stale_position(played, token).await;
        }
        Ok(played.position_saved(outcome))
    }

    async fn finish_stale_position(&self, played: &Played, token: SessionToken) -> Result<bool, StorageError> {
        played.progress.stopped.cancel();
        let _ = self.snapshot(played, false).await;
        self.retire_stale_reputation(played, token).await?;
        self.forfeit_deaths(played, token, Untrusted::StaleSession).await;
        Ok(false)
    }

    /// Saves newer points if it can; returns the character with the level and attributes known to be stored.
    pub(super) async fn save_and_confirm(
        &self,
        played: &Played,
        token: SessionToken,
    ) -> Result<StoredCharacter, Blocked> {
        // Other writers of the character go first, and the client does not wait for them without limit.
        let limit = self.0.limits.database_timeout;
        let mut confirmed = timeout(limit, played.confirmed_points())
            .await
            .map_err(|_| Blocked::ForNow)?;
        let current = played.character_now();
        if confirmed != stat_points_of(&current) {
            // A write too slow to answer stays as the uncertain attempt, and only what was confirmed counts.
            if let Ok(saved) = timeout(limit, self.save_newer_points(played, token)).await {
                confirmed = saved?;
            }
        }
        Ok(with_points(current, confirmed))
    }

    async fn save_newer_points(&self, played: &Played, token: SessionToken) -> Result<StatPoints, Blocked> {
        let timing = SaveTiming {
            idle: IdlePosition::Skip,
            deadline: None,
        };
        match self
            .save_checkpoint(played, token, AfterSave::KeepPlaying, timing)
            .await
        {
            Ok(Some(SaveResult::NotPlaying | SaveResult::Stale)) => return Err(Blocked::SelectionLost),
            Ok(_) => {}
            Err(error) => warn!(character = ?played.character.id, %error, "cannot save progress before using it"),
        }
        Ok(played.confirmed_points().await)
    }

    /// Drops what is held of a character whose selection is gone, so that no return brings it back.
    pub(super) async fn discard_if_disowned(&self, played: &Played, token: SessionToken) {
        // Another token may already play this same character, and it decides what becomes of it.
        match self.holds_session(played, token).await {
            Ok(true) => discard_lost_selection(played),
            Ok(false) => played.progress.selection_doubted.store(true, Ordering::Release),
            Err(error) => {
                played.progress.selection_doubted.store(true, Ordering::Release);
                warn!(character = ?played.character.id, %error, "cannot tell who plays the character");
            }
        }
    }

    /// `false` unless a selection in question, or one that unsaved points rest on, stands under this token.
    pub(super) async fn settle_doubt(&self, played: &Played, token: SessionToken) -> bool {
        // A write in flight marks what it lost before it frees the checkpoint.
        let wait = self.0.limits.database_timeout;
        let Ok(mut checkpoint) = timeout(wait, played.progress.checkpoint.lock()).await else {
            let busy = StorageError::Unavailable("another writer holds the checkpoint".into());
            return warned_unsettled(played, &busy);
        };
        if let Err(error) = self.reconcile_death_checkpoint(&mut checkpoint).await {
            return warned_unsettled(played, &error);
        }
        // A write without an answer marks nothing, and selecting again would hide what it lost.
        let doubted = played.progress.selection_in_question();
        if !doubted && checkpoint.points == stat_points_of(&played.character_now()) {
            return true;
        }
        match self.probe_selection(&checkpoint, played, token).await {
            Ok(Standing::Proven) => {
                played.progress.selection_doubted.store(false, Ordering::Release);
                played.progress.selection_verified();
                true
            }
            // Another connection may have taken the character over while this one was asking.
            Ok(Standing::NotPlaying) => {
                self.discard_if_disowned(played, token).await;
                false
            }
            Ok(Standing::Lost) => {
                discard_lost_selection(played);
                false
            }
            Err(error) => warned_unsettled(played, &error),
        }
    }

    /// Whether the store is where the last thing memory knows left it. Only reads.
    async fn probe_selection(
        &self,
        checkpoint: &Checkpoint,
        played: &Played,
        token: SessionToken,
    ) -> Result<Standing, StorageError> {
        let unchanged = CharacterSave {
            position: PositionSave {
                character: played.character.id,
                expected: checkpoint.version,
                position: checkpoint.position,
            },
            condition: None,
            stat_points: None,
        };
        let attempt = checkpoint.uncertain;
        let found = self.read_position(token, attempt.unwrap_or(unchanged)).await?;
        if proves_selection(found, attempt.is_some()) {
            return Ok(Standing::Proven);
        }
        if found == Recovery::NotPlaying {
            return Ok(Standing::NotPlaying);
        }
        self.probe_past_own_gear(checkpoint, token, unchanged).await
    }

    /// A moved revision is ours only if a pending gear write has a receipt and nothing came after it.
    async fn probe_past_own_gear(
        &self,
        checkpoint: &Checkpoint,
        token: SessionToken,
        mut unchanged: CharacterSave,
    ) -> Result<Standing, StorageError> {
        // The receipt is read after the revision moved, so that a late commit cannot be missed.
        let Some(left) = self.committed_gear_revision(checkpoint).await? else {
            return Ok(Standing::Lost);
        };
        unchanged.position.expected = left;
        Ok(match self.read_position(token, unchanged).await? {
            Recovery::NotCommitted => Standing::Proven,
            Recovery::NotPlaying => Standing::NotPlaying,
            Recovery::Committed(_) | Recovery::Stale => Standing::Lost,
        })
    }

    async fn capture_position<'a>(
        &self,
        played: &'a Played,
        periodic: bool,
    ) -> Option<(Sample, MutexGuard<'a, Checkpoint>)> {
        let progress = &played.progress;
        if periodic {
            // Recovery and the timer must sample positions in the same order as their writes.
            let checkpoint = progress.checkpoint.lock().await;
            if progress.stopped.is_cancelled() {
                return None;
            }
            return Some((self.snapshot(played, true).await?, checkpoint));
        }
        // Freeze at the exit deadline, even while a periodic commit is pending.
        progress.stopped.cancel();
        let taken = self.snapshot(played, false).await;
        let mut checkpoint = progress.checkpoint.lock().await;
        let sample = checkpoint.exit.freeze(taken)?;
        Some((sample, checkpoint))
    }

    // A final save charges after the position freezes the world, and before it can release the character.
    async fn freeze<'a>(
        &self,
        played: &'a Played,
        token: SessionToken,
        periodic: bool,
    ) -> Result<Option<(Sample, MutexGuard<'a, Checkpoint>)>, StorageError> {
        let Some((sample, mut checkpoint)) = self.capture_position(played, periodic).await else {
            if !periodic {
                self.forfeit_deaths(played, token, Untrusted::NoFinalState).await;
            }
            return Ok(None);
        };
        if periodic {
            return Ok(Some((sample, checkpoint)));
        }
        let settled = self.settle_exit(played, token, &mut checkpoint).await?;
        Ok(settled.map(|sample| (sample, checkpoint)))
    }

    async fn save_checkpoint(
        &self,
        played: &Played,
        token: SessionToken,
        after: AfterSave,
        timing: SaveTiming,
    ) -> Result<Option<SaveResult>, StorageError> {
        let periodic = after == AfterSave::KeepPlaying;
        let Some((sample, mut checkpoint)) = self.freeze(played, token, periodic).await? else {
            return Ok(None);
        };
        // A final save may have waited behind a periodic write that discovered a conflict.
        if played.progress.stale.is_completed() {
            return Ok(Some(SaveResult::Stale));
        }
        // Queue outside the database deadline and release the slot before any retry delay.
        let _slot = if self.0.jobs.shutdown.is_cancelled() {
            Some(
                self.0
                    .shutdown_writes
                    .acquire()
                    .await
                    .map_err(|_| StorageError::Unavailable("shutdown position queue closed".into()))?,
            )
        } else {
            None
        };
        if periodic && played.progress.stopped.is_cancelled() {
            return Ok(None);
        }
        let pending = checkpoint.uncertain;
        if let Some(result) = self.settle_position(played, token, &mut checkpoint).await? {
            return Ok(Some(result));
        }
        // Wear is written first: an exit closes the session with its position.
        let wear = self.flush_wear_locked(played, token, &mut checkpoint).await?;
        if let Some(refusal) = wear.refusal() {
            return Ok(Some(refusal));
        }
        let Some(sample) = self.latest_sample(played, sample, periodic, &mut checkpoint).await else {
            return Ok(None);
        };
        let condition = played.storable(sample, periodic);
        let save = CharacterSave {
            position: PositionSave {
                character: played.character.id,
                expected: checkpoint.version,
                position: sample.position,
            },
            condition,
            stat_points: writable_growth(sample.growth, checkpoint.points.level, condition),
        };
        let result = if periodic && checkpoint.holds(save) {
            if pending.is_some() || matches!(timing.idle, IdlePosition::Skip) {
                return Ok(Some(SaveResult::Saved(checkpoint.version)));
            }
            self.verify_idle_position(token, save).await?
        } else {
            let timing = WriteTiming {
                after,
                deadline: timing.deadline,
            };
            self.write_position(token, save, timing, &mut checkpoint).await?
        };
        played.note_answer(result);
        Ok(Some(result))
    }

    /// `None` for a periodic write whose character finished leaving while it waited.
    async fn latest_sample(
        &self,
        played: &Played,
        taken: Sample,
        periodic: bool,
        checkpoint: &mut Checkpoint,
    ) -> Option<Sample> {
        if periodic {
            return (!played.progress.stopped.is_cancelled()).then_some(taken);
        }
        // The session is still open, so what was granted while the exit settled belongs to this write.
        let later = self.snapshot(played, false).await;
        Some(checkpoint.exit.freeze(later).unwrap_or(taken))
    }

    /// Settles a write of unknown outcome; a result means no further write may follow.
    pub(super) async fn settle_position(
        &self,
        played: &Played,
        token: SessionToken,
        checkpoint: &mut Checkpoint,
    ) -> Result<Option<SaveResult>, StorageError> {
        self.reconcile_death_checkpoint(checkpoint).await?;
        let Some(attempt) = checkpoint.uncertain else {
            return Ok(None);
        };
        match self.read_position(token, attempt).await? {
            Recovery::NotCommitted => checkpoint.uncertain = None,
            Recovery::Committed(version) => checkpoint.confirm(version, attempt),
            Recovery::Stale => return Ok(Some(played.stale_position())),
            Recovery::NotPlaying => return Ok(Some(SaveResult::NotPlaying)),
        }
        played.progress.selection_verified();
        Ok(None)
    }

    /// What a spent point stores now; nothing while a new level has to wait for its experience.
    pub(super) async fn growth_to_store(
        &self,
        played: &Played,
        checkpoint: &Checkpoint,
    ) -> Option<(Option<CharacterCondition>, StatPoints)> {
        let sample = self.snapshot(played, true).await?;
        let leveled = sample.growth?.level != checkpoint.points.level;
        let condition = played.storable(sample, true).filter(|_| leveled);
        Some((
            condition,
            writable_growth(sample.growth, checkpoint.points.level, condition)?,
        ))
    }

    async fn snapshot(&self, played: &Played, periodic: bool) -> Option<Sample> {
        let snapshot = self
            .0
            .simulation_lost
            .run_until_cancelled(self.0.world.save_snapshot(played.player, !periodic))
            .await
            .flatten()?;
        Some(Sample {
            fallen: snapshot.fallen,
            position: snapshot.position.stored(),
            condition: snapshot.condition,
            growth: snapshot.growth,
        })
    }

    async fn write_position(
        &self,
        token: SessionToken,
        save: CharacterSave,
        timing: WriteTiming,
        checkpoint: &mut Checkpoint,
    ) -> Result<SaveResult, StorageError> {
        // Keep the exact attempt across errors or cancellation, including COMMIT.
        checkpoint.uncertain = Some(save);
        let result = database_deadline(
            self.0.limits.database_timeout,
            "save_position",
            self.0.database.save_character(self.0.run, token, save, timing.after),
        )
        .await?;
        if let (Some(deadline), SaveResult::Saved(_)) = (timing.deadline, result) {
            debug!(
                periodic_due_lag_ms = deadline.elapsed().as_secs_f64() * 1000.0,
                "periodic position write committed"
            );
        }
        checkpoint.uncertain = None;
        if let SaveResult::Saved(version) = result {
            checkpoint.confirm(version, save);
        }
        Ok(result)
    }

    async fn read_position(&self, token: SessionToken, attempt: CharacterSave) -> Result<Recovery, StorageError> {
        database_deadline(
            self.0.limits.database_timeout,
            "recover_position",
            self.0.database.recover_character(self.0.run, token, attempt),
        )
        .await
    }

    pub(super) async fn finish_position(&self, played: &Played, token: SessionToken, after: AfterSave) -> bool {
        let mut delay = self.0.limits.retry_interval.min(self.0.limits.save_interval);
        loop {
            match self.save_position(played, token, after).await {
                Ok(saved) => return saved,
                Err(error) => warn!(character = ?played.character.id, %error, "cannot save final position"),
            }
            if timeout(delay, self.0.simulation_lost.cancelled()).await.is_ok() {
                return false;
            }
            delay = delay.saturating_mul(2).min(self.0.limits.save_interval);
        }
    }
}

impl Presence {
    pub(super) async fn flush_accounts(&self, accounts: Vec<Arc<Account>>) {
        let mut pending = tokio::task::JoinSet::new();
        for account in accounts {
            let presence = self.clone();
            pending.spawn(async move { presence.flush_account(account).await });
        }
        while let Some(result) = pending.join_next().await {
            if let Err(error) = result {
                warn!(%error, "a final position task stopped");
                self.0.jobs.failed.cancel();
            }
        }
    }

    async fn flush_account(&self, account: Arc<Account>) {
        let Some(owner) = account.owner.lock().await.take() else {
            return;
        };
        let played = match owner.state {
            OwnerState::Online(link) => link.playing.lock().await.take().map(|playing| playing.played().clone()),
            OwnerState::Detached(detached) => Some(detached.played.clone()),
        };
        if let Some(played) = played {
            self.finish_position(&played, owner.token, AfterSave::CloseSession)
                .await;
            self.remove_player(Some(played.player));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_level_is_not_written_while_its_experience_is_withheld() {
        let points = StatPoints {
            level: 2,
            strength: 29,
            agility: 20,
            vitality: 25,
            energy: 10,
            command: 0,
            unspent_stat_points: 4,
        };
        let condition = CharacterCondition {
            experience: Some(100),
            health: 1.0,
            mana: 1.0,
        };

        assert_eq!(writable_growth(Some(points), 1, None), None);
        assert_eq!(writable_growth(Some(points), 1, Some(condition)), Some(points));
        assert_eq!(writable_growth(Some(points), 2, None), Some(points));
    }
}

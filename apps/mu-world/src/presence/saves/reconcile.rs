use std::sync::{Arc, Weak};

use storage::{AccountId, AfterSave, PositionSave, SaveResult, SessionToken, StorageError};
use tokio::sync::{Mutex, MutexGuard};
use tracing::warn;

use super::{Account, IdlePosition, OwnerState, Played, Presence, database_deadline};
use crate::presence::Playing;

// Give a walk one turn to release its guard without waiting behind an exit doing SQL.
async fn available<T>(lock: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    if let Ok(guard) = lock.try_lock() {
        return Some(guard);
    }
    tokio::task::yield_now().await;
    lock.try_lock().ok()
}

struct Busy;

struct Session {
    token: SessionToken,
    played: Option<Arc<Played>>,
}

impl Session {
    async fn selected(account: &Account) -> Result<Option<Self>, Busy> {
        let current = available(&account.owner).await.ok_or(Busy)?;
        let Some(owner) = current.as_ref() else { return Ok(None) };
        let played = match &owner.state {
            OwnerState::Online(link) => {
                if link.gone.is_cancelled() {
                    return Err(Busy);
                }
                available(&link.playing)
                    .await
                    .ok_or(Busy)?
                    .as_ref()
                    .map(|playing| playing.played().clone())
            }
            OwnerState::Detached(detached) => Some(detached.played.clone()),
        };
        Ok(Some(Self {
            token: owner.token,
            played,
        }))
    }

    fn warn_stale(&self) {
        if let Some(played) = &self.played {
            warn!(character = %played.character.name, "discarded local position because the stored revision changed");
        }
    }

    fn matches(&self, now: Option<&Arc<Played>>) -> bool {
        match (&self.played, now) {
            (None, None) => true,
            (Some(before), Some(now)) => {
                Arc::ptr_eq(&before.progress, &now.progress) && !before.progress.stopped.is_cancelled()
            }
            _ => false,
        }
    }

    async fn ready(account: &Account) -> bool {
        let Ok(session) = Self::selected(account).await else {
            return false;
        };
        session
            .and_then(|session| session.played)
            .is_none_or(|played| !played.progress.stopped.is_cancelled())
    }
}

enum Ownership {
    Current,
    Lost,
    Stale,
    Unresolved,
}

impl From<Option<SaveResult>> for Ownership {
    fn from(outcome: Option<SaveResult>) -> Self {
        match outcome {
            Some(SaveResult::Saved(_)) => Self::Current,
            Some(SaveResult::NotPlaying) => Self::Lost,
            Some(SaveResult::Stale) => Self::Stale,
            None => Self::Unresolved,
        }
    }
}

impl Presence {
    pub(crate) async fn reconcile_positions(&self) -> bool {
        let accounts = self.0.accounts.live();
        let mut ready = true;
        for account in &accounts {
            match self.reconcile_account(account).await {
                Ok(resolved) => ready &= resolved,
                Err(error) => {
                    warn!(%error, "cannot reconcile positions after the database outage");
                    return false;
                }
            }
        }
        ready && self.ready_to_reopen(&accounts).await
    }

    async fn ready_to_reopen(&self, accounts: &[Arc<Account>]) -> bool {
        // A player checked early may have started leaving while another account waited for SQL.
        for account in accounts {
            if !Session::ready(account).await {
                return false;
            }
        }
        self.0.jobs.closing.is_empty()
    }

    async fn reconcile_account(&self, account: &Account) -> Result<bool, StorageError> {
        let Ok(session) = Session::selected(account).await else {
            return Ok(false);
        };
        let Some(session) = session else { return Ok(true) };
        let ownership = self.reconcile_session(account.id, &session).await?;
        Ok(self.apply_ownership(account, &session, ownership).await)
    }

    pub(super) async fn periodic_save(
        &self,
        account: &Weak<Account>,
        token: SessionToken,
        played: Arc<Played>,
        idle: IdlePosition,
    ) -> Result<bool, StorageError> {
        let outcome = self
            .save_checkpoint(&played, token, AfterSave::KeepPlaying, idle)
            .await?;
        let ownership = Ownership::from(outcome);
        if matches!(ownership, Ownership::Current | Ownership::Unresolved) {
            return Ok(true);
        }
        let Some(account) = account.upgrade() else {
            return Ok(true);
        };
        let session = Session {
            token,
            played: Some(played),
        };
        Ok(self.apply_ownership(&account, &session, ownership).await)
    }

    async fn apply_ownership(&self, account: &Account, session: &Session, ownership: Ownership) -> bool {
        let Some(mut current) = available(&account.owner).await else {
            return false;
        };
        let Some(owner) = current.as_ref().filter(|owner| owner.token == session.token) else {
            return false;
        };
        let guard = match &owner.state {
            OwnerState::Online(link) => {
                let Some(playing) = available(&link.playing).await else {
                    return false;
                };
                if !session.matches(playing.as_ref().map(Playing::played)) {
                    return false;
                }
                Some(playing)
            }
            OwnerState::Detached(detached) if session.matches(Some(&detached.played)) => None,
            OwnerState::Detached(_) => return false,
        };
        match ownership {
            Ownership::Current => return true,
            Ownership::Unresolved => return false,
            Ownership::Stale => session.warn_stale(),
            Ownership::Lost => {}
        }
        // Losing the selection can leave this token in the database. A replacement has a different token.
        self.close(session.token).await;
        drop(guard);
        self.discard(current.take()).await;
        true
    }

    async fn reconcile_session(&self, account: AccountId, session: &Session) -> Result<Ownership, StorageError> {
        let Some(played) = &session.played else {
            let owned = database_deadline(
                self.0.limits.database_timeout,
                "owns_session",
                self.0.database.owns_session(account, self.0.run, session.token),
            )
            .await?;
            return Ok(if owned { Ownership::Current } else { Ownership::Lost });
        };
        let outcome = self
            .save_checkpoint(played, session.token, AfterSave::KeepPlaying, IdlePosition::Verify)
            .await?;
        Ok(outcome.into())
    }

    pub(super) async fn verify_idle_position(
        &self,
        token: SessionToken,
        save: PositionSave,
    ) -> Result<SaveResult, StorageError> {
        let result = self.read_position(token, save).await?;
        // With no unconfirmed attempt, even a matching next revision is someone else's write.
        if result != SaveResult::NotPlaying && result != SaveResult::Saved(save.expected) {
            return Ok(SaveResult::Stale);
        }
        Ok(result)
    }
}

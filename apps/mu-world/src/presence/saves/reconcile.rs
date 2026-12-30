use std::sync::{Arc, Weak};

use storage::{AccountId, AfterSave, CharacterSave, Recovery, SaveResult, SessionToken, StorageError};
use tokio::sync::{Mutex, MutexGuard};
use tracing::warn;

use super::{Account, IdlePosition, OwnerState, Played, Presence, SaveTiming, database_deadline};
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

    async fn lock_after_check<'a, T>(&self, lock: &'a Mutex<T>, ownership: &Ownership) -> Option<MutexGuard<'a, T>> {
        // An options write can hold this lock when we discover a conflict. Only the final exit can take over cleanup.
        if matches!(ownership, Ownership::Lost | Ownership::Stale)
            && let Some(played) = &self.played
        {
            return played.progress.stopped.run_until_cancelled(lock.lock()).await;
        }
        available(lock).await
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
            .is_none_or(|played| !played.progress.stopped.is_cancelled() && !played.progress.stale.is_completed())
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

    pub(in crate::presence) async fn reconcile_account(&self, account: &Account) -> Result<bool, StorageError> {
        let Ok(session) = Session::selected(account).await else {
            return Ok(false);
        };
        let Some(session) = session else { return Ok(true) };
        let ownership = self.reconcile_session(account.id, &session).await?;
        self.apply_ownership(account, &session, ownership).await
    }

    pub(super) async fn periodic_save(
        &self,
        account: &Weak<Account>,
        token: SessionToken,
        played: Arc<Played>,
        timing: SaveTiming,
    ) -> Result<bool, StorageError> {
        let outcome = self
            .save_checkpoint(&played, token, AfterSave::KeepPlaying, timing)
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
        self.apply_ownership(&account, &session, ownership).await
    }

    async fn apply_ownership(
        &self,
        account: &Account,
        session: &Session,
        ownership: Ownership,
    ) -> Result<bool, StorageError> {
        let Some(mut current) = session.lock_after_check(&account.owner, &ownership).await else {
            return Ok(false);
        };
        let Some(owner) = current.as_ref().filter(|owner| owner.token == session.token) else {
            return Ok(false);
        };
        let guard = match &owner.state {
            OwnerState::Online(link) => {
                let Some(playing) = session.lock_after_check(&link.playing, &ownership).await else {
                    return Ok(false);
                };
                if !session.matches(playing.as_ref().map(Playing::played)) {
                    return Ok(false);
                }
                Some(playing)
            }
            OwnerState::Detached(detached) if session.matches(Some(&detached.played)) => None,
            OwnerState::Detached(_) => return Ok(false),
        };
        match ownership {
            Ownership::Current => return Ok(true),
            Ownership::Unresolved => return Ok(false),
            Ownership::Lost => {}
            Ownership::Stale => {
                if let Some(played) = &session.played {
                    self.retire_stale_reputation(played, session.token).await?;
                }
            }
        }
        // Losing the selection can leave this token in the database. A replacement has a different token.
        self.close(session.token).await;
        drop(guard);
        self.discard(current.take()).await;
        Ok(true)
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
            .save_checkpoint(
                played,
                session.token,
                AfterSave::KeepPlaying,
                SaveTiming {
                    idle: IdlePosition::Verify,
                    deadline: None,
                },
            )
            .await?;
        Ok(outcome.into())
    }

    #[cfg(all(test, feature = "obfuscation"))]
    pub(crate) async fn periodic_reputation_for_test(&self, name: &str) -> Result<bool, StorageError> {
        let played = self.played_for_reputation_test(name).await;
        let account = self
            .0
            .accounts
            .live()
            .into_iter()
            .find(|account| account.id == played.account)
            .ok_or_else(|| StorageError::Failed("test account is absent".into()))?;
        let session = Session::selected(&account)
            .await
            .ok()
            .flatten()
            .ok_or_else(|| StorageError::Failed("test account has no session".into()))?;
        played.stale_position();
        self.periodic_save(
            &Arc::downgrade(&account),
            session.token,
            played,
            SaveTiming {
                idle: IdlePosition::Verify,
                deadline: None,
            },
        )
        .await
    }

    pub(super) async fn verify_idle_position(
        &self,
        token: SessionToken,
        save: CharacterSave,
    ) -> Result<SaveResult, StorageError> {
        // Without an unconfirmed attempt, even a matching next revision is someone else's write.
        Ok(match self.read_position(token, save).await? {
            Recovery::NotCommitted => SaveResult::Saved(save.position.expected),
            Recovery::NotPlaying => SaveResult::NotPlaying,
            Recovery::Committed(_) | Recovery::Stale => SaveResult::Stale,
        })
    }
}

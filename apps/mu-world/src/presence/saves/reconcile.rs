use std::sync::Arc;

use storage::{AccountId, AfterSave, PositionSave, SaveResult, SessionToken, StorageError};
use tokio::sync::TryLockError;
use tracing::warn;

use super::{Account, IdlePosition, OwnerState, Played, Presence, database_deadline};
use crate::presence::Owner;

struct Session {
    token: SessionToken,
    played: Option<Arc<Played>>,
}

impl Session {
    fn selected(account: &Account) -> Result<Option<Self>, TryLockError> {
        account.owner.try_lock()?.as_ref().map(Self::read).transpose()
    }

    fn read(owner: &Owner) -> Result<Self, TryLockError> {
        let played = match &owner.state {
            OwnerState::Online(link) => link
                .playing
                .try_lock()?
                .as_ref()
                .map(|playing| playing.played().clone()),
            OwnerState::Detached(detached) => Some(detached.played.clone()),
        };
        Ok(Self {
            token: owner.token,
            played,
        })
    }

    fn still_current(&self, owner: &Owner) -> bool {
        if owner.token != self.token {
            return false;
        }
        let Ok(current) = Self::read(owner) else { return false };
        match (&self.played, &current.played) {
            (None, None) => true,
            (Some(before), Some(now)) => {
                Arc::ptr_eq(&before.progress, &now.progress) && !before.progress.stopped.is_cancelled()
            }
            _ => false,
        }
    }

    fn ready(account: &Account) -> bool {
        let Ok(current) = account.owner.try_lock() else {
            return false;
        };
        let Some(owner) = current.as_ref() else { return true };
        if matches!(&owner.state, OwnerState::Online(link) if link.gone.is_cancelled()) {
            return false;
        }
        let Ok(session) = Self::read(owner) else { return false };
        session
            .played
            .is_none_or(|played| !played.progress.stopped.is_cancelled())
    }
}

enum Ownership {
    Current,
    Lost,
    Unresolved,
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
        // A player checked early may have started leaving while another account waited for SQL.
        ready && accounts.iter().all(|account| Session::ready(account))
    }

    async fn reconcile_account(&self, account: &Account) -> Result<bool, StorageError> {
        // An exit can own either lock while it retries its final write.
        let Ok(session) = Session::selected(account) else {
            return Ok(false);
        };
        let Some(session) = session else { return Ok(true) };
        let ownership = self.reconcile_session(account.id, &session).await?;
        let Ok(mut current) = account.owner.try_lock() else {
            return Ok(false);
        };
        if !current.as_ref().is_some_and(|owner| session.still_current(owner)) {
            return Ok(false);
        }
        match ownership {
            Ownership::Current => Ok(true),
            Ownership::Lost => {
                self.discard(current.take()).await;
                Ok(true)
            }
            Ownership::Unresolved => Ok(false),
        }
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
        Ok(match outcome {
            Some(SaveResult::Saved(_)) => Ownership::Current,
            Some(SaveResult::NotPlaying) => Ownership::Lost,
            Some(SaveResult::Stale) | None => Ownership::Unresolved,
        })
    }

    pub(super) async fn verify_idle_position(
        &self,
        token: SessionToken,
        save: PositionSave,
    ) -> Result<SaveResult, StorageError> {
        let result = self.read_position(token, save).await?;
        // With no unconfirmed attempt, even a matching next revision is someone else's write.
        if result != SaveResult::NotPlaying && result != SaveResult::Saved(save.expected) {
            warn!(character = ?save.character, "the stored position revision changed during the outage");
            return Ok(SaveResult::Stale);
        }
        Ok(result)
    }
}

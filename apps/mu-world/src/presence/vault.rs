use runtime::Outbox;
use storage::{
    GuardedVaultPinCheck, GuardedVaultPinRequest, StorageError, VaultContentsLoad, VaultOpen, VaultOperation,
    VaultOperationRecovery, VaultOperationResult, VaultOperationSnapshot, VaultPinChangeResult, VaultPinCheckResult,
    VaultPosition, VaultSelection,
};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::saves::Progress;
use super::{Playing, Presence, PresenceSession};

pub(crate) enum VaultPlayerUnavailable {
    Inactive,
    Busy,
}

#[derive(Clone)]
pub(crate) struct VaultActionGuard {
    presence: Presence,
    gone: CancellationToken,
    outbox: Outbox,
    progress: std::sync::Arc<Progress>,
    death: Option<std::sync::Arc<super::death::DeathSession>>,
}

impl VaultActionGuard {
    pub(crate) fn owes_death_item(&self, item: storage::ItemId) -> bool {
        self.death
            .as_ref()
            .is_some_and(|death| death.handle.inbox.owes_item(item))
    }

    pub(crate) fn is_current(&self) -> bool {
        self.presence.economy_open()
            && !self.gone.is_cancelled()
            && !self.outbox.is_closed()
            && !self.progress.stale.is_completed()
    }
}

impl PresenceSession {
    pub(crate) async fn vault_action_guard(&self) -> Result<VaultActionGuard, VaultPlayerUnavailable> {
        let wait = self.presence.0.limits.database_timeout;
        let playing = timeout(wait, self.link.playing.clone().lock_owned()).await;
        if self.link.gone.is_cancelled() || self.link.outbox.is_closed() {
            return Err(VaultPlayerUnavailable::Inactive);
        }
        let playing = playing.map_err(|_| VaultPlayerUnavailable::Busy)?;
        let Some(Playing::Active(played)) = playing.as_ref() else {
            return Err(VaultPlayerUnavailable::Inactive);
        };
        Ok(VaultActionGuard {
            presence: self.presence.clone(),
            gone: self.link.gone.clone(),
            outbox: self.link.outbox.clone(),
            progress: std::sync::Arc::clone(&played.progress),
            death: played.death.clone(),
        })
    }

    pub(crate) async fn select_vault(
        &self,
        position: VaultPosition,
        extra_count: u16,
    ) -> Result<VaultSelection, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move { database.select_vault(run, token, position, extra_count).await })
            .await
    }

    pub(crate) async fn open_selected_vault(&self, extra_count: u16) -> Result<VaultOpen, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move { database.open_selected_vault(run, token, extra_count).await })
            .await
    }

    pub(crate) async fn load_selected_vault_contents(
        &self,
        extra_count: u16,
    ) -> Result<VaultContentsLoad, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move { database.load_selected_vault_contents(run, token, extra_count).await })
            .await
    }

    pub(crate) async fn check_vault_pin_guarded(
        &self,
        authorization: GuardedVaultPinCheck,
        still_current: impl FnOnce() -> bool + Send + 'static,
    ) -> Result<VaultPinCheckResult, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move {
            database
                .check_vault_pin_guarded(run, token, authorization, still_current)
                .await
        })
        .await
    }

    pub(crate) async fn update_vault_pin_guarded(
        &self,
        authorization: GuardedVaultPinRequest,
        still_current: impl FnOnce() -> bool + Send + 'static,
    ) -> Result<VaultPinChangeResult, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move {
            database
                .update_vault_pin_guarded(run, token, authorization, still_current)
                .await
        })
        .await
    }

    pub(crate) async fn recover_vault_operation(
        &self,
        operation: &VaultOperation,
    ) -> Result<VaultOperationRecovery, StorageError> {
        super::database_deadline(
            self.presence.0.limits.database_timeout,
            "recover vault operation",
            self.presence
                .0
                .database
                .recover_vault_operation(self.account_id(), operation),
        )
        .await
    }

    pub(crate) async fn apply_vault_operation(
        &self,
        operation: VaultOperation,
        still_current: impl FnOnce(&VaultOperationSnapshot) -> bool + Send + 'static,
    ) -> Result<VaultOperationResult, StorageError> {
        let database = self.presence.0.database.clone();
        let (run, token) = (self.run_id(), self.token());
        self.write_character(async move {
            database
                .apply_vault_operation(run, token, &operation, still_current)
                .await
        })
        .await
    }
}

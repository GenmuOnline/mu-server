use storage::{
    GuardedVaultPinCheck, GuardedVaultPinRequest, StorageError, VaultContentsLoad, VaultOpen, VaultOperation,
    VaultOperationRecovery, VaultOperationResult, VaultOperationSnapshot, VaultPinChangeResult, VaultPinCheckResult,
    VaultPosition, VaultSelection,
};

use super::PresenceSession;

impl PresenceSession {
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
        self.presence
            .0
            .database
            .recover_vault_operation(self.account_id(), operation)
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

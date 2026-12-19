use storage::{StorageError, VaultOpen, VaultPosition, VaultSelection};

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
}

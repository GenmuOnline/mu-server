use game::skills::SkillKey;
use storage::{CharacterCreationRecovery, Creation, NewCharacter, NewCharacterWithItems, NewItem, StorageError};
use tokio::time::Instant;
use tracing::warn;

use super::{CharacterJobError, PresenceSession, database_deadline};

pub(crate) enum CreationFailure {
    NotCommitted(StorageError),
    Unknown,
}

impl PresenceSession {
    pub(crate) async fn create_character(
        &self,
        character: NewCharacter,
        slots: u8,
        (items, skills): (Vec<NewItem>, Vec<SkillKey>),
    ) -> Result<Creation, CreationFailure> {
        let database = self.presence.0.database.clone();
        let recovery_timeout = self.presence.0.limits.database_timeout;
        let (run, token, account) = (self.run_id(), self.token(), self.account_id());
        let result = self
            .character_job(move |deadline| async move {
                let remaining = || deadline.saturating_duration_since(Instant::now());
                let receipt = database_deadline(
                    remaining(),
                    "allocate character creation receipt",
                    database.new_character_creation_receipt(),
                )
                .await
                .map_err(CreationFailure::NotCommitted)?;
                let skills: Vec<&str> = skills.iter().map(|skill| skill.0.as_str()).collect();
                let creation = database.create_character_with_items_in_session(
                    run,
                    token,
                    account,
                    NewCharacterWithItems {
                        character: &character,
                        slots,
                        items: &items,
                        skills: &skills,
                        receipt,
                    },
                );
                let failure = match database_deadline(remaining(), "create character", creation).await {
                    Ok(result) => return Ok(result),
                    Err(failure @ StorageError::Unavailable(_)) => failure,
                    Err(failure) => return Err(CreationFailure::NotCommitted(failure)),
                };
                let recovered = database_deadline(
                    recovery_timeout,
                    "recover character creation",
                    database.recover_character_creation(receipt, account),
                )
                .await;
                match recovered {
                    Ok(CharacterCreationRecovery::Created(character)) => Ok(Creation::Created(character)),
                    Ok(CharacterCreationRecovery::NotCommitted) => Err(CreationFailure::NotCommitted(failure)),
                    Ok(CharacterCreationRecovery::Unknown) => unknown_creation(&failure),
                    Err(error) => unknown_creation(&error),
                }
            })
            .await;
        match result {
            Ok(result) => result,
            Err(CharacterJobError::BeforeStart(error)) => Err(CreationFailure::NotCommitted(error)),
            Err(CharacterJobError::Interrupted(error)) => unknown_creation(&error),
        }
    }
}

fn unknown_creation(error: &StorageError) -> Result<Creation, CreationFailure> {
    warn!(%error, "cannot confirm the character creation outcome");
    Err(CreationFailure::Unknown)
}

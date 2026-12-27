use std::future::Future;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::items::ItemCatalog;
use protocol::profiles::custom_1_02_09::game::{
    CharacterListRequest, CreateCharacter, DeleteCharacter, DeleteCharacterResult, Notice,
};
use protocol::profiles::{ReadError, WriteError};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow};
use storage::{AccountForLogin, AccountId, Creation, Database, Deletion, ItemSlot, StorageError, StoredInventory};
use tracing::error;

use crate::character_inventory::{CharacterInventory, InventoryLoadError};
use crate::characters::classes::Classes;
use crate::config::Config;
use crate::login::LoginService;
use crate::presence::CreationFailure;
use crate::profile::{EMPTY_APPEARANCE, name_fits};
use crate::revision::Published;

use self::replies::{CreationReply, list_packet};

pub(crate) mod classes;
mod replies;
#[cfg(test)]
mod tests;

pub(crate) struct CharacterService {
    database: Database,
    published: Arc<Published>,
    catalog: Arc<ItemCatalog>,
    slots: u8,
    name_pattern: regex::Regex,
    unrendered_names: regex::RegexSet,
    encoding: TextEncoding,
    database_timeout: Duration,
    database_notice: Notice,
}

/// The level of each character in the last list the client got.
#[derive(Default)]
pub(crate) struct ListedLevels(Vec<(String, u16)>);

impl ListedLevels {
    pub(crate) fn of(&self, name: &str) -> Option<u16> {
        let name = name.to_lowercase();
        let listed = self.0.iter().find(|(listed, _)| listed.to_lowercase() == name)?;
        Some(listed.1)
    }

    /// Drops a character who entered: from then on the client hears its levels as they happen.
    pub(crate) fn forget(&mut self, name: &str) {
        let name = name.to_lowercase();
        self.0.retain(|(listed, _)| listed.to_lowercase() != name);
    }
}

pub(crate) struct CharacterSession<'a> {
    pub(crate) account: &'a AccountForLogin,
    pub(crate) presence: &'a crate::presence::PresenceSession,
    pub(crate) address: IpAddr,
}

impl CharacterService {
    pub(crate) fn new(
        database: Database,
        published: Arc<Published>,
        generation: &Generation,
        config: &Config,
    ) -> Result<Self, regex::Error> {
        Ok(Self {
            database,
            published,
            catalog: Arc::new(generation.items().clone()),
            slots: generation.characters.per_account,
            name_pattern: regex::Regex::new(&generation.characters.name_pattern)?,
            unrendered_names: regex::RegexSetBuilder::new(
                generation
                    .characters
                    .unrendered_name_parts
                    .iter()
                    .map(|part| regex::escape(part)),
            )
            .case_insensitive(true)
            .build()?,
            encoding: config.client.text_encoding,
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
            database_notice: Notice {
                text: config.login.database_notice.clone(),
            },
        })
    }

    /// Answers the list and keeps in `listed` what a sent one says of each level.
    pub(crate) async fn list(&self, account: AccountId, packet: &Packet, listed: &mut ListedLevels) -> Flow {
        if !matches!(CharacterListRequest::read(packet), Ok(Some(_))) {
            return Flow::Close(CloseReason::BadPacket);
        }
        let Ok(characters) = self.query(self.database.list_characters(account)).await else {
            return self.unavailable();
        };
        let highest = self.published.current().classes.highest_available(&characters);
        let ids = characters.iter().map(|character| character.id).collect::<Vec<_>>();
        let Ok(mut inventories) = self.query(self.database.load_inventories(&ids)).await else {
            return self.unavailable();
        };
        let characters = characters
            .into_iter()
            .filter_map(|character| {
                let position = inventories
                    .iter()
                    .position(|inventory| inventory.character == character.id)?;
                let inventory = inventories.swap_remove(position);
                Some((character, self.equipment_preview(inventory)))
            })
            .collect();
        match list_packet(characters, highest, self.encoding) {
            Ok((packet, levels)) => {
                *listed = levels;
                Flow::Reply(vec![packet])
            }
            Err(error) => reply(Err(error)),
        }
    }

    fn equipment_preview(&self, mut stored: StoredInventory) -> [u8; 17] {
        let character = stored.character;
        stored.items.retain(|item| matches!(item.slot, ItemSlot::Equipment(_)));
        let equipment = (|| {
            let inventory = CharacterInventory::load(self.catalog.clone(), stored)?;
            Ok::<_, InventoryLoadError>(crate::profile::items::list_equipment(&inventory.equipment()?)?)
        })();
        equipment
            .inspect_err(|error| error!(?character, %error, "cannot list character equipment"))
            .unwrap_or(EMPTY_APPEARANCE)
    }

    pub(crate) async fn create(&self, session: &CharacterSession<'_>, packet: &Packet) -> Flow {
        let request = match CreateCharacter::read(packet, self.encoding) {
            Ok(Some(request)) => request,
            Err(ReadError::NotText { .. }) => {
                return reply(CreationReply::Refused.write(String::new(), 0, self.encoding));
            }
            _ => return Flow::Close(CloseReason::BadPacket),
        };
        let name = request.name;
        // One revision from here to the answer, whatever is published meanwhile.
        let revision = self.published.current();
        let appearance = revision
            .classes
            .find(request.class)
            .map_or(0, |class| class.appearance());
        if !name_fits(&name, self.encoding) {
            return reply(CreationReply::Refused.write(String::new(), appearance, self.encoding));
        }
        match self
            .create_named(session, &revision.classes, &name, request.class)
            .await
        {
            Ok(Some(result)) => reply(result.write(name, appearance, self.encoding)),
            Ok(None) => Flow::Close(CloseReason::Refused),
            Err(CreationProblem::Unavailable) => {
                self.unavailable_with(CreationReply::Refused.write(name, appearance, self.encoding))
            }
            Err(CreationProblem::Unknown) => Flow::Close(CloseReason::Ended),
        }
    }

    fn valid_new_name(&self, name: &str) -> bool {
        self.name_pattern.is_match(name) && name.trim_matches(' ') == name && !self.unrendered_names.is_match(name)
    }

    async fn create_named(
        &self,
        session: &CharacterSession<'_>,
        classes: &Classes,
        name: &str,
        class: u8,
    ) -> Result<Option<CreationReply>, CreationProblem> {
        let Some(class) = classes.find(class) else {
            return Ok(Some(CreationReply::Refused));
        };
        if !self.valid_new_name(name) {
            return Ok(Some(CreationReply::Refused));
        }
        if class.requires_existing_character() {
            let characters = self
                .query(self.database.list_characters(session.account.id))
                .await
                .map_err(|Unavailable| CreationProblem::Unavailable)?;
            if !class.allowed_for(&characters) {
                return Ok(Some(CreationReply::Refused));
            }
        }
        let character = class.new_character(name);
        let (items, equipment) = class.starter_items(&self.catalog).map_err(|error| {
            error!(%error, "cannot prepare starting items");
            CreationProblem::Unavailable
        })?;
        let result = session
            .presence
            .create_character(character, self.slots, (items, class.starting_skills()))
            .await
            .map_err(|failure| match failure {
                CreationFailure::NotCommitted(error) => {
                    report_failure(error);
                    CreationProblem::Unavailable
                }
                CreationFailure::Unknown => CreationProblem::Unknown,
            })?;
        Ok(Some(match result {
            Creation::Created(character) => CreationReply::Created {
                slot: character.slot,
                level: character.level,
                class: class.appearance(),
                equipment,
            },
            Creation::NameTaken => CreationReply::Refused,
            Creation::NoFreeSlot => CreationReply::NoFreeSlot,
            Creation::SessionGone => return Ok(None),
        }))
    }

    pub(crate) async fn delete(&self, session: &CharacterSession<'_>, login: &LoginService, packet: &Packet) -> Flow {
        let request = match DeleteCharacter::read(packet, self.encoding) {
            Ok(Some(request)) => request,
            Err(ReadError::NotText {
                field: "personal_code", ..
            }) => {
                let _ = login.verify_personal_code(None, session.account, session.address).await;
                return deletion_reply(2);
            }
            Err(ReadError::NotText { field: "name", .. }) => return deletion_reply(0),
            _ => return Flow::Close(CloseReason::BadPacket),
        };
        if request.name.is_empty() {
            return deletion_reply(0);
        }
        match login
            .verify_personal_code(Some(request.personal_code), session.account, session.address)
            .await
        {
            Ok(true) => {}
            Ok(false) => return deletion_reply(2),
            Err(_) => return self.unavailable(),
        }
        let database = self.database.clone();
        let (token, account) = (session.presence.token(), session.account.id);
        match session
            .presence
            .write_character(async move {
                database
                    .delete_character_in_session(token, account, &request.name)
                    .await
            })
            .await
            .map_err(report_failure)
        {
            Ok(Deletion::Deleted) => deletion_reply(1),
            Ok(Deletion::SessionGone) => Flow::Close(CloseReason::Refused),
            Ok(Deletion::NotFound | Deletion::InUse) => deletion_reply(0),
            Err(Unavailable) => self.unavailable(),
        }
    }

    async fn query<T>(&self, query: impl Future<Output = Result<T, StorageError>>) -> Result<T, Unavailable> {
        tokio::time::timeout(self.database_timeout, query)
            .await
            .map_err(|_| {
                error!("character operation timed out");
                Unavailable
            })?
            .map_err(report_failure)
    }

    fn unavailable_with(&self, response: Result<Packet, WriteError>) -> Flow {
        match (self.unavailable(), response) {
            (Flow::Reply(mut packets), Ok(packet)) => {
                packets.push(packet);
                Flow::Reply(packets)
            }
            _ => Flow::Close(CloseReason::CannotSend),
        }
    }

    fn unavailable(&self) -> Flow {
        reply(self.database_notice.write(self.encoding))
    }
}

struct Unavailable;

enum CreationProblem {
    Unavailable,
    Unknown,
}

fn report_failure(error: StorageError) -> Unavailable {
    error!(%error, "character operation failed");
    Unavailable
}

fn deletion_reply(result: u8) -> Flow {
    reply(DeleteCharacterResult { result }.write())
}

fn reply(packet: Result<Packet, WriteError>) -> Flow {
    match packet {
        Ok(packet) => Flow::Reply(vec![packet]),
        Err(error) => {
            error!(%error, "cannot send character response");
            Flow::Close(CloseReason::CannotSend)
        }
    }
}

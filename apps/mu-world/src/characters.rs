use std::future::Future;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use game::items::ItemCatalog;
use protocol::profiles::webzen_1_02i::game::{
    CharacterListRequest, CreateCharacter, DeleteCharacter, DeleteCharacterResult, Notice,
};
use protocol::profiles::{ReadError, WriteError};
use protocol::{Packet, TextEncoding};
use runtime::{CloseReason, Flow};
use storage::{
    AccountForLogin, AccountId, Creation, Database, Deletion, NewCharacterWithItems, StorageError, StoredInventory,
};
use tracing::error;

use crate::character_inventory::{CharacterInventory, InventoryLoadError};
use crate::config::Config;
use crate::login::LoginService;
use crate::profile::name_fits;

use self::classes::Classes;
use self::replies::{CreationReply, list_packet};

mod classes;
mod replies;
#[cfg(test)]
mod tests;

pub(crate) struct CharacterService {
    database: Database,
    classes: Classes,
    catalog: Arc<ItemCatalog>,
    slots: u8,
    name_pattern: regex::Regex,
    encoding: TextEncoding,
    database_timeout: Duration,
    database_notice: Notice,
}

pub(crate) struct CharacterSession<'a> {
    pub(crate) account: &'a AccountForLogin,
    pub(crate) presence: &'a crate::presence::PresenceSession,
    pub(crate) address: IpAddr,
}

impl CharacterService {
    pub(crate) fn new(database: Database, generation: &Generation, config: &Config) -> Result<Self, regex::Error> {
        Ok(Self {
            database,
            classes: Classes::from(generation),
            catalog: Arc::new(generation.items.clone()),
            slots: generation.characters.per_account,
            name_pattern: regex::Regex::new(&generation.characters.name_pattern)?,
            encoding: config.client.text_encoding,
            database_timeout: Duration::from_secs(config.database.acquire_seconds.get()),
            database_notice: Notice {
                text: config.login.database_notice.clone(),
            },
        })
    }

    pub(crate) async fn list(&self, account: AccountId, packet: &Packet) -> Flow {
        if !matches!(CharacterListRequest::read(packet), Ok(Some(_))) {
            return Flow::Close(CloseReason::BadPacket);
        }
        let Ok(characters) = self.query(self.database.list_characters(account)).await else {
            return self.unavailable();
        };
        let highest = self.classes.highest_available(&characters);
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
                Some((character, self.list_equipment(inventory)?))
            })
            .collect();
        reply(list_packet(characters, highest, self.encoding))
    }

    fn list_equipment(&self, stored: StoredInventory) -> Option<[u8; 17]> {
        let character = stored.character;
        let equipment = (|| {
            let inventory = CharacterInventory::load(self.catalog.clone(), stored)?;
            Ok::<_, InventoryLoadError>(crate::profile::items::list_equipment(&inventory.equipment()?)?)
        })();
        equipment
            .inspect_err(|error| error!(?character, %error, "cannot list character equipment"))
            .ok()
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
        let appearance = self.classes.find(request.class).map_or(0, |class| class.appearance());
        if !name_fits(&name, self.encoding) {
            return reply(CreationReply::Refused.write(String::new(), appearance, self.encoding));
        }
        match self.create_named(session, &name, request.class).await {
            Ok(Some(result)) => reply(result.write(name, appearance, self.encoding)),
            Ok(None) => Flow::Close(CloseReason::Refused),
            Err(Unavailable) => self.unavailable_with(CreationReply::Refused.write(name, appearance, self.encoding)),
        }
    }

    async fn create_named(
        &self,
        session: &CharacterSession<'_>,
        name: &str,
        class: u8,
    ) -> Result<Option<CreationReply>, Unavailable> {
        let Some(class) = self.classes.find(class) else {
            return Ok(Some(CreationReply::Refused));
        };
        if !self.name_pattern.is_match(name) || name.trim_matches(' ') != name {
            return Ok(Some(CreationReply::Refused));
        }
        if class.requires_existing_character() {
            let characters = self.query(self.database.list_characters(session.account.id)).await?;
            if !class.allowed_for(&characters) {
                return Ok(Some(CreationReply::Refused));
            }
        }
        let character = class.new_character(name);
        let (items, equipment) = class.starter_items(&self.catalog).map_err(|error| {
            error!(%error, "cannot prepare starting items");
            Unavailable
        })?;
        let database = self.database.clone();
        let run = session.presence.run_id();
        let (token, account, slots) = (session.presence.token(), session.account.id, self.slots);
        let result = session
            .presence
            .write_character(async move {
                database
                    .create_character_with_items_in_session(
                        run,
                        token,
                        account,
                        NewCharacterWithItems {
                            character: &character,
                            slots,
                            items: &items,
                        },
                    )
                    .await
            })
            .await
            .map_err(report_failure)?;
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

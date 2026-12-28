mod consume;

mod repair;
mod wear;

pub use repair::{InvalidRepair, RepairCommand, RepairOwner, RepairReconciliation, RepairedItem};
pub use wear::{DurabilityWrite, WearRecovery, WearResult, WearSave};

use sqlx::PgConnection;
use uuid::Uuid;

use crate::error::classify;
use crate::{CharacterId, Database, OperationId, StorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ItemId(pub(crate) Uuid);

impl ItemId {
    pub const fn from_u128(value: u128) -> Self {
        Self(Uuid::from_u128(value))
    }

    pub const fn as_u128(self) -> u128 {
        self.0.as_u128()
    }
}

/// Slot numbers are local to the container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemSlot {
    Equipment(u8),
    Inventory(u8),
}

impl ItemSlot {
    pub(crate) fn is_in_bounds(self) -> bool {
        match self {
            Self::Equipment(index) => index < 12,
            Self::Inventory(index) => index < 64,
        }
    }

    pub(crate) fn location(self) -> &'static str {
        match self {
            Self::Equipment(_) => "equipment",
            Self::Inventory(_) => "inventory",
        }
    }

    pub(crate) fn index(self) -> u8 {
        match self {
            Self::Equipment(index) | Self::Inventory(index) => index,
        }
    }

    fn read(location: &str, slot: i16) -> Result<Self, StorageError> {
        let index = read_integer("items.slot", slot)?;
        match location {
            "equipment" => Ok(Self::Equipment(index)),
            "inventory" => Ok(Self::Inventory(index)),
            _ => Err(StorageError::Failed(format!(
                "load_inventory: unknown location {location}"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredItemOption {
    pub definition: String,
    pub rank: u8,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewItem {
    pub slot: ItemSlot,
    pub definition: String,
    pub level: u8,
    pub durability: u16,
    pub options: Vec<StoredItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredItem {
    pub id: ItemId,
    pub slot: ItemSlot,
    pub definition: String,
    pub level: u8,
    pub durability: u16,
    pub options: Vec<StoredItemOption>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredInventory {
    pub character: CharacterId,
    pub zen: u64,
    pub has_items_locked: bool,
    pub has_death_item_debt: bool,
    pub items: Vec<StoredItem>,
}

impl Database {
    pub async fn load_inventory(&self, character: CharacterId) -> Result<Option<StoredInventory>, StorageError> {
        Ok(self.load_inventories(&[character]).await?.into_iter().next())
    }

    /// Loads items, options and balances from one database snapshot, ordered by character.
    pub async fn load_inventories(&self, characters: &[CharacterId]) -> Result<Vec<StoredInventory>, StorageError> {
        let ids: Vec<_> = characters.iter().map(|id| id.0).collect();
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|error| classify("load_inventory", &error))?;
        read_inventories(&mut connection, &ids).await
    }
}

pub(crate) async fn read_inventories(
    connection: &mut PgConnection,
    ids: &[i64],
) -> Result<Vec<StoredInventory>, StorageError> {
    let rows = sqlx::query_as!(
        InventoryRow,
        r#"SELECT characters.id AS character_id, characters.zen,
                  characters.has_items_locked OR accounts.has_items_locked AS "has_items_locked!",
                  items.id AS "item_id?", items.location AS "location?", items.slot AS "slot?",
                  (items.death_owed_run IS NOT NULL) AS "death_item_owed!",
                  items.definition AS "definition?", items.level AS "level?", items.durability AS "durability?",
                  item_options.definition AS "option_definition?", item_options.rank AS "option_rank?"
           FROM characters
           JOIN accounts ON accounts.id = characters.account_id
           LEFT JOIN items ON items.character_id = characters.id
           LEFT JOIN item_options ON item_options.item_id = items.id
           WHERE characters.id = ANY($1) AND characters.deleted_at IS NULL
           ORDER BY characters.id, items.location, items.slot, item_options.definition"#,
        ids,
    )
    .fetch_all(connection)
    .await
    .map_err(|error| classify("load_inventory", &error))?;
    let mut inventories: Vec<StoredInventory> = Vec::new();
    for row in rows {
        if inventories
            .last()
            .is_none_or(|inventory| inventory.character.0 != row.character_id)
        {
            inventories.push(row.inventory()?);
        }
        if let Some(inventory) = inventories.last_mut() {
            inventory.has_death_item_debt |= row.death_item_owed;
            row.add_item(&mut inventory.items)?;
        }
    }
    Ok(inventories)
}

struct InventoryRow {
    character_id: i64,
    zen: i64,
    has_items_locked: bool,
    death_item_owed: bool,
    item_id: Option<Uuid>,
    location: Option<String>,
    slot: Option<i16>,
    definition: Option<String>,
    level: Option<i16>,
    durability: Option<i32>,
    option_definition: Option<String>,
    option_rank: Option<i16>,
}

impl InventoryRow {
    fn inventory(&self) -> Result<StoredInventory, StorageError> {
        Ok(StoredInventory {
            character: CharacterId(self.character_id),
            zen: read_integer("characters.zen", self.zen)?,
            has_items_locked: self.has_items_locked,
            has_death_item_debt: self.death_item_owed,
            items: Vec::new(),
        })
    }

    fn add_item(self, items: &mut Vec<StoredItem>) -> Result<(), StorageError> {
        let Some(id) = self.item_id else { return Ok(()) };
        if items.last().is_none_or(|item| item.id.0 != id) {
            items.push(StoredItem {
                id: ItemId(id),
                slot: ItemSlot::read(
                    &present("items.location", self.location)?,
                    present("items.slot", self.slot)?,
                )?,
                definition: present("items.definition", self.definition)?,
                level: read_integer("items.level", present("items.level", self.level)?)?,
                durability: read_integer("items.durability", present("items.durability", self.durability)?)?,
                options: Vec::new(),
            });
        }
        if let Some((definition, item)) = self.option_definition.zip(items.last_mut()) {
            item.options.push(StoredItemOption {
                definition,
                rank: read_integer("item_options.rank", present("item_options.rank", self.option_rank)?)?,
            });
        }
        Ok(())
    }
}

fn present<T>(column: &str, value: Option<T>) -> Result<T, StorageError> {
    value.ok_or_else(|| StorageError::Failed(format!("load_inventory: missing {column}")))
}

fn read_integer<T: TryFrom<N>, N: Copy + std::fmt::Display>(column: &str, value: N) -> Result<T, StorageError> {
    T::try_from(value)
        .map_err(|_| StorageError::Failed(format!("load_inventory: {column} holds {value}, which is out of range")))
}

pub(crate) async fn insert_item(
    connection: &mut PgConnection,
    operation: OperationId,
    character: CharacterId,
    item: &NewItem,
) -> Result<ItemId, StorageError> {
    if !item.slot.is_in_bounds() {
        return Err(StorageError::Failed(format!(
            "create_item: invalid slot {:?}",
            item.slot
        )));
    }
    let id = sqlx::query_scalar!(
        r#"WITH created AS (
               INSERT INTO items (character_id, location, slot, definition, level, durability)
               VALUES ($2, $3, $4, $5, $6, $7) RETURNING *
           )
           INSERT INTO item_history_entries (operation_id, item_id, kind, definition, to_character_id, to_location, to_slot)
           SELECT $1, id, 'created', definition, character_id, location, slot FROM created
           RETURNING item_id"#,
        operation.0,
        character.0,
        item.slot.location(),
        i16::from(item.slot.index()),
        item.definition,
        i16::from(item.level),
        i32::from(item.durability),
    )
    .fetch_one(&mut *connection)
    .await
    .map(ItemId)
    .map_err(|error| classify("create_item", &error))?;
    insert_options(connection, id, &item.options).await?;
    Ok(id)
}

pub(crate) async fn insert_options(
    connection: &mut PgConnection,
    item: ItemId,
    options: &[StoredItemOption],
) -> Result<(), StorageError> {
    let definitions: Vec<_> = options.iter().map(|option| option.definition.as_str()).collect();
    let ranks: Vec<_> = options.iter().map(|option| i16::from(option.rank)).collect();
    sqlx::query!(
        "INSERT INTO item_options (item_id, definition, rank) SELECT $1, definition, rank
         FROM unnest($2::text[], $3::smallint[]) AS options(definition, rank)",
        item.0,
        &definitions as _,
        &ranks,
    )
    .execute(connection)
    .await
    .map_err(|error| classify("write_item_options", &error))?;
    Ok(())
}

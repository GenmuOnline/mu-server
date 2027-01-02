use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use game::inventory::equipment::{EquipmentError, EquipmentItem, Wearer, validate_saved_equipment};
use game::inventory::{CharacterSlot, Grid, Inventory, InventoryError, Size};
use game::items::Requirements;
use game::items::{CatalogError, ItemCatalog, ItemDefinition, ItemInstance, ItemKey, ItemProblem, NamedOptionError};
use game::skills::{SkillKey, worn_skills};
use game::{ClassCombat, ClassKey, CombatAttributes};
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{Inventory as InventoryPacket, InventoryItem};
use storage::{
    CharacterId, InventoryOperation, ItemId, ItemSlot, OperationId, StoredCharacter, StoredInventory, StoredItem,
    StoredItemOption, VaultOperation,
};
use thiserror::Error;

use crate::live_character::LiveCharacter;
use crate::profile::items::{Equipment, Item, ItemWireError, inventory_bytes};
use crate::profile::skills::SkillPacketError;
use crate::wear::{Ledger, WeaponItems};

#[derive(Default)]
pub(crate) struct TradeGate {
    reservation: AtomicU64,
    released: tokio::sync::Notify,
}

impl TradeGate {
    pub(crate) fn reserve(&self, id: game::trade::TradeId) -> bool {
        id.reservation_key().is_some_and(|key| {
            self.reservation
                .compare_exchange(0, key, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        })
    }
    pub(crate) fn release(&self, id: game::trade::TradeId) -> bool {
        let released = id.reservation_key().is_some_and(|key| {
            self.reservation
                .compare_exchange(key, 0, Ordering::AcqRel, Ordering::Acquire)
                .is_ok()
        });
        if released {
            self.released.notify_waiters();
        }
        released
    }

    pub(crate) async fn wait_for_release(&self) {
        loop {
            let released = self.released.notified();
            if !self.is_reserved() {
                return;
            }
            released.await;
        }
    }

    pub(crate) fn is_reserved(&self) -> bool {
        self.reservation.load(Ordering::Acquire) != 0
    }
    pub(crate) fn owns(&self, id: game::trade::TradeId) -> bool {
        id.reservation_key()
            .is_some_and(|key| self.reservation.load(Ordering::Acquire) == key)
    }
}

#[derive(Clone)]
pub(crate) struct SharedInventory {
    pub(crate) character: CharacterId,
    pub(crate) state: Arc<Mutex<CharacterInventory>>,
    pub(crate) trade: Arc<TradeGate>,
    pub(crate) class: Arc<ClassCombat>,
    /// Whether the class is born with command, and so takes points on it.
    pub(crate) takes_command: bool,
    /// Absent when the generation has no wear numbers.
    pub(crate) rules: Option<Arc<content::WearSettings>>,
    /// Held by whoever writes this inventory, from before the write until its outcome is installed.
    pub(crate) economy: Arc<tokio::sync::Mutex<()>>,
    pub(crate) live: Arc<LiveCharacter>,
}

impl SharedInventory {
    /// For requests of the client, which are refused rather than made to wait.
    pub(crate) fn try_hold(&self) -> Option<tokio::sync::OwnedMutexGuard<()>> {
        Arc::clone(&self.economy).try_lock_owned().ok()
    }

    /// For background writes, which wait their turn.
    pub(crate) async fn hold(&self) -> tokio::sync::OwnedMutexGuard<()> {
        Arc::clone(&self.economy).lock_owned().await
    }
}

/// Whether the operation `id` is the one whose outcome `pending` awaits.
pub(crate) fn awaits(pending: &Option<InventoryOperation>, id: OperationId) -> bool {
    pending.as_ref().is_some_and(|held| held.id == id)
}

/// Marks `operation` as awaited. `false` leaves another operation's mark as it was.
pub(crate) fn claim(pending: &mut Option<InventoryOperation>, operation: InventoryOperation) -> bool {
    let free = pending.is_none() || awaits(pending, operation.id);
    if free {
        *pending = Some(operation);
    }
    free
}

/// Removes the mark of `id` and no other.
pub(crate) fn release(pending: &mut Option<InventoryOperation>, id: OperationId) {
    if awaits(pending, id) {
        *pending = None;
    }
}

#[derive(Clone)]
pub(crate) struct InventorySnapshot {
    catalog: Arc<ItemCatalog>,
    character: CharacterId,
    zen: u64,
    slots: BTreeMap<u8, (ItemId, ItemInstance)>,
}

impl InventorySnapshot {
    pub(crate) fn matches(&self, stored: &StoredInventory) -> bool {
        self.character == stored.character
            && !stored.has_items_locked
            && self.zen == stored.zen
            && self.slots.len() == stored.items.len()
            && stored.items.iter().all(|row| {
                let Some((id, instance)) = wire_slot(row.slot).ok().and_then(|slot| self.slots.get(&slot)) else {
                    return false;
                };
                *id == row.id && item_instance(&self.catalog, row.clone()).is_ok_and(|actual| actual == *instance)
            })
    }
}

pub(crate) struct CharacterInventory {
    pub(crate) catalog: Arc<ItemCatalog>,
    pub(crate) slots: BTreeMap<u8, CharacterItem>,
    pub(crate) backpack: Inventory<ItemId>,
    pub(crate) zen: u64,
    pub(crate) pending: Option<InventoryOperation>,
    pub(crate) ground_pending: Option<GroundRequestKind>,
    pub(crate) vault_pending: Option<VaultOperation>,
    pub(crate) wear: Ledger<ItemId>,
    pub(crate) repair_unsettled: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GroundRequestKind {
    Drop,
    DeathDrop,
    PickUp,
}

pub(crate) struct CharacterItem {
    pub(crate) id: ItemId,
    pub(crate) instance: ItemInstance,
}

#[derive(Debug, Error)]
pub(crate) enum InventoryLoadError {
    #[error(transparent)]
    Catalog(#[from] CatalogError),
    #[error(transparent)]
    Grid(#[from] InventoryError),
    #[error(transparent)]
    Equipment(#[from] EquipmentError),
    #[error(transparent)]
    ItemWire(#[from] ItemWireError),
    #[error(transparent)]
    Packet(#[from] WriteError),
    #[error(transparent)]
    Skills(#[from] SkillPacketError),
    #[error("invalid item slot {0:?}")]
    Slot(ItemSlot),
    #[error("slot {0} contains more than one item")]
    DuplicateSlot(u8),
    #[error("item {0:?} occurs more than once")]
    DuplicateItem(ItemId),
    #[error("item {item:?}: {error}")]
    Option { item: ItemId, error: NamedOptionError },
    #[error("item {item:?} has out-of-range durability {durability}")]
    Durability { item: ItemId, durability: u16 },
    #[error("item {0:?} has no backpack position")]
    MissingPosition(ItemId),
}

impl CharacterInventory {
    pub(crate) fn economic_operation_is_pending(&self) -> bool {
        self.ground_pending.is_some() || self.vault_pending.is_some() || self.repair_unsettled
    }

    pub(crate) fn wear_is_frozen(&self) -> bool {
        self.wear.is_held() || self.pending.is_some() || self.economic_operation_is_pending()
    }

    /// Applies the units earned during a write to whichever slots now hold those items.
    pub(crate) fn settle_banked_wear(&mut self) -> Vec<(u8, u8)> {
        if self.wear_is_frozen() || !self.wear.has_banked() {
            return Vec::new();
        }
        let worn = self
            .slots
            .iter_mut()
            .filter_map(|(&slot, item)| {
                let durability = &mut item.instance.durability;
                self.wear
                    .release_banked(item.id, durability)
                    .then_some((slot, *durability))
            })
            .collect();
        self.wear.forget_banked();
        worn
    }

    /// Keeps the meters and any unsaved wear of the items that survive a reload.
    pub(crate) fn adopt_wear(&mut self, previous: &Self) {
        let rows = self
            .slots
            .values_mut()
            .map(|item| (item.id, &mut item.instance.durability));
        self.wear = previous.wear.reloaded(rows);
    }

    pub(crate) fn snapshot(&self, character: CharacterId) -> InventorySnapshot {
        InventorySnapshot {
            catalog: self.catalog.clone(),
            character,
            zen: self.zen,
            slots: self
                .slots
                .iter()
                .map(|(&slot, item)| (slot, (item.id, item.instance.clone())))
                .collect(),
        }
    }

    pub(crate) fn load(catalog: Arc<ItemCatalog>, stored: StoredInventory) -> Result<Self, InventoryLoadError> {
        let mut slots = BTreeMap::new();
        let mut seen = HashSet::new();
        let grid = Grid::backpack();
        let mut backpack = Inventory::new(grid);
        for item in stored.items {
            let id = item.id;
            if !seen.insert(id) {
                return Err(InventoryLoadError::DuplicateItem(id));
            }
            let index = wire_slot(item.slot)?;
            let instance = item_instance(&catalog, item)?;
            let definition = catalog.validate_instance(&instance)?;
            if let Some(CharacterSlot::Backpack(cell)) = CharacterSlot::from_index(index) {
                let [width, height] = definition.size;
                backpack.place(id, grid.position(cell)?, Size { width, height })?;
            }
            if slots.insert(index, CharacterItem { id, instance }).is_some() {
                return Err(InventoryLoadError::DuplicateSlot(index));
            }
        }
        Ok(Self {
            catalog,
            slots,
            backpack,
            zen: stored.zen,
            pending: None,
            ground_pending: None,
            vault_pending: None,
            wear: Ledger::default(),
            repair_unsettled: false,
        })
    }

    pub(crate) fn equipment(&self) -> Result<Equipment<'_>, CatalogError> {
        equipment(
            &self.catalog,
            self.slots.iter().map(|(&slot, item)| (slot, &item.instance)),
        )
    }

    pub(crate) fn matches(&self, stored: &StoredInventory) -> bool {
        self.zen == stored.zen && self.matches_items(stored)
    }

    pub(crate) fn matches_items(&self, stored: &StoredInventory) -> bool {
        self.slots.len() == stored.items.len()
            && stored.items.iter().all(|row| {
                let Some(item) = wire_slot(row.slot).ok().and_then(|slot| self.slots.get(&slot)) else {
                    return false;
                };
                row.id == item.id
                    && item_instance(&self.catalog, row.clone()).is_ok_and(|actual| actual == item.instance)
            })
    }

    pub(crate) fn restored_equipment(&self, character: &StoredCharacter) -> Result<Equipment<'_>, InventoryLoadError> {
        let equipped = self.equipment()?;
        let class = ClassKey(character.class.clone());
        validate_saved_equipment(&pieces(equipped), &wearer(character, &class))?;
        Ok(equipped)
    }

    /// The one calculation of what this equipment gives the character.
    pub(crate) fn combat_attributes(
        &self,
        class: &ClassCombat,
        character: &StoredCharacter,
    ) -> Result<CombatAttributes, CatalogError> {
        let stats = wearer(character, &ClassKey(character.class.clone())).stats;
        let durability = self.catalog.durability_rules();
        CombatAttributes::of(class, stats, &self.equipment_items()?, durability)
    }

    /// The worn items as the game rules read them, by equipment slot.
    pub(crate) fn equipment_items(&self) -> Result<[Option<EquipmentItem<'_>>; 12], CatalogError> {
        Ok(pieces(self.equipment()?))
    }

    /// The identities and types of the items in the right and left hands.
    pub(crate) fn weapon_items(&self) -> WeaponItems {
        [0, 1].map(|slot| {
            let item = self.slots.get(&slot)?;
            let definition = self.catalog.get(&item.instance.definition.0)?;
            Some((item.id, definition.client))
        })
    }

    /// The same calculation without equipment: the maximums that potions tell apart.
    pub(crate) fn bare_attributes(
        &self,
        class: &ClassCombat,
        character: &StoredCharacter,
    ) -> Result<CombatAttributes, CatalogError> {
        let stats = wearer(character, &ClassKey(character.class.clone())).stats;
        CombatAttributes::of(class, stats, &[None; 12], self.catalog.durability_rules())
    }

    pub(crate) fn packet(&self) -> Result<Packet, InventoryLoadError> {
        let items = self
            .slots
            .iter()
            .map(|(&slot, item)| self.packet_item(slot, item))
            .collect::<Result<_, _>>()?;
        Ok(InventoryPacket { items }.write()?)
    }

    fn packet_item(&self, slot: u8, item: &CharacterItem) -> Result<InventoryItem, InventoryLoadError> {
        if slot >= 12 && self.backpack.get(item.id).is_none() {
            return Err(InventoryLoadError::MissingPosition(item.id));
        }
        let definition = self.catalog.validate_instance(&item.instance)?;
        let item = inventory_bytes(Item {
            definition,
            instance: &item.instance,
        })?;
        Ok(InventoryItem {
            slot,
            item: item.to_vec(),
        })
    }
}

/// Key and level of each skill the worn items give.
pub(crate) fn granted_skills(equipped: Equipment<'_>) -> Vec<(SkillKey, u8)> {
    worn_skills(&pieces(equipped))
}

fn pieces(equipped: Equipment<'_>) -> [Option<EquipmentItem<'_>>; 12] {
    equipped.map(|item| {
        item.map(|item| EquipmentItem {
            definition: item.definition,
            instance: item.instance,
        })
    })
}

pub(crate) fn equipment<'a>(
    catalog: &'a ItemCatalog,
    items: impl Iterator<Item = (u8, &'a ItemInstance)>,
) -> Result<Equipment<'a>, CatalogError> {
    let mut equipment = [None; 12];
    for (slot, instance) in items {
        if let Some(place) = equipment.get_mut(usize::from(slot)) {
            let definition = catalog.validate_instance(instance)?;
            *place = Some(Item { definition, instance });
        }
    }
    Ok(equipment)
}

pub(crate) fn wire_slot(slot: ItemSlot) -> Result<u8, InventoryLoadError> {
    match slot {
        ItemSlot::Equipment(index @ 0..=11) => Ok(index),
        ItemSlot::Inventory(index @ 0..=63) => Ok(index + 12),
        _ => Err(InventoryLoadError::Slot(slot)),
    }
}

pub(crate) fn stored_options(
    definition: &ItemDefinition,
    item: &ItemInstance,
) -> Result<Vec<StoredItemOption>, CatalogError> {
    Ok(definition
        .named_options(item)?
        .into_iter()
        .map(|(name, rank)| StoredItemOption {
            definition: name.into(),
            rank,
        })
        .collect())
}

pub(crate) fn item_instance(catalog: &ItemCatalog, item: StoredItem) -> Result<ItemInstance, InventoryLoadError> {
    let definition = catalog.get(&item.definition).ok_or_else(|| CatalogError {
        key: ItemKey(item.definition.clone()),
        problem: ItemProblem::UnknownDefinition,
    })?;
    let options = definition
        .read_named_options(
            item.options
                .iter()
                .map(|option| (option.definition.as_str(), option.rank)),
        )
        .map_err(|error| InventoryLoadError::Option { item: item.id, error })?;
    let durability = u8::try_from(item.durability).map_err(|_| InventoryLoadError::Durability {
        item: item.id,
        durability: item.durability,
    })?;
    Ok(ItemInstance {
        definition: ItemKey(item.definition),
        level: item.level,
        durability,
        options,
    })
}

pub(crate) fn wearer<'a>(character: &StoredCharacter, class: &'a ClassKey) -> Wearer<'a> {
    Wearer {
        class,
        promoted: false,
        stats: Requirements {
            level: character.level,
            strength: character.strength,
            agility: character.agility,
            vitality: character.vitality,
            energy: character.energy,
            command: character.command,
        },
    }
}

#[cfg(test)]
mod trade_reservation_tests {
    use super::*;
    use game::trade::TradeBook;

    fn operation(id: u128) -> InventoryOperation {
        InventoryOperation {
            id: OperationId::from_u128(id),
            changes: Vec::new(),
        }
    }

    #[test]
    fn a_pending_operation_is_neither_replaced_nor_released_by_another() {
        let mut pending = None;
        assert!(claim(&mut pending, operation(1)));
        assert!(!claim(&mut pending, operation(2)));
        release(&mut pending, OperationId::from_u128(2));
        assert!(awaits(&pending, OperationId::from_u128(1)));
        assert!(claim(&mut pending, operation(1)));
        release(&mut pending, OperationId::from_u128(1));
        assert!(pending.is_none());
    }

    #[test]
    fn stale_trade_release_cannot_unlock_a_new_reservation() {
        let mut book = TradeBook::<u8, u8, ()>::new();
        book.invite(1, 2, 10).unwrap();
        let first = book.trade_id(1).unwrap();
        book.cancel(1).unwrap();
        book.invite(1, 2, 20).unwrap();
        let second = book.trade_id(1).unwrap();
        let gate = TradeGate::default();
        assert!(gate.reserve(first));
        assert!(!gate.reserve(second));
        assert!(gate.release(first));
        assert!(gate.reserve(second));
        assert!(!gate.release(first));
        assert!(gate.is_reserved());
        assert!(gate.release(second));
    }
}

#[cfg(test)]
mod pending_tests {
    use storage::{InventoryOperation, OperationId};

    use super::release;

    #[test]
    fn a_mark_is_released_only_by_its_own_operation() {
        let held = InventoryOperation {
            id: OperationId::from_u128(1),
            changes: Vec::new(),
        };
        let mut pending = Some(held.clone());

        release(&mut pending, OperationId::from_u128(2));
        assert_eq!(pending, Some(held));

        release(&mut pending, OperationId::from_u128(1));
        assert_eq!(pending, None);
    }
}

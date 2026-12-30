//! What a death leaves behind for the session to charge, shared with the simulation.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use game::{Cell, CharacterSlot, DeathRules, Dice, ExperienceBand, ItemDrop, MapNumber, PlayerId, Reputation};
use storage::{DeathSave, ItemId};
use tokio::sync::Notify;

use crate::character_inventory::{CharacterInventory, GroundRequestKind, SharedInventory, wire_slot};

/// Who killed a character. Only monsters cost experience and Zen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeathCause {
    Monster,
    Player(PlayerId),
    /// The player killed someone who had granted them the right to retaliate.
    Retaliation(PlayerId),
}

/// One death, numbered so that the session charges it once.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DeathFacts {
    pub serial: u64,
    pub cause: DeathCause,
    pub rank_at_death: Option<Reputation>,
    pub map: MapNumber,
    pub cell: Cell,
    pub save: Option<DeathSave>,
    /// The level held when it fell, which decides the losses even if it grows before the charge.
    pub level: u16,
    /// Identity held when the character fell, even if the transfer has to wait.
    pub item: Option<ItemId>,
}

/// The rank of a stored reputation name; the schema admits no other.
pub(crate) fn reputation_of(stored: &str) -> Reputation {
    match stored {
        "great_hero" => Reputation::GreatHero,
        "hero" => Reputation::Hero,
        "warned" => Reputation::Warned,
        "outlaw" => Reputation::Outlaw,
        "murderer" => Reputation::Murderer,
        _ => Reputation::Commoner,
    }
}

enum DeathItemChoice {
    Monster(Reputation),
    PaidPvp { drop: ItemDrop, eligible: BTreeSet<ItemId> },
    Chosen(ItemId),
}

/// Deaths the simulation reported and the session has not yet taken.
#[derive(Default)]
pub(crate) struct DeathInbox {
    pending: Mutex<VecDeque<DeathFacts>>,
    items_owed: Mutex<BTreeMap<u64, DeathItemChoice>>,
    dead: AtomicBool,
    /// Serial of the newest death whose Zen has no known outcome, or zero.
    zen_owed: AtomicU64,
    /// Set for the rest of the stay once a charge is given up without being on record as taken.
    zen_abandoned: AtomicBool,
    arrived: Notify,
    /// Woken by each debt paid, for the save that waited for it.
    paid: Notify,
}

impl DeathInbox {
    fn pending(&self) -> MutexGuard<'_, VecDeque<DeathFacts>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn push(&self, facts: DeathFacts) {
        self.mark_dead();
        if facts.cause == DeathCause::Monster {
            self.zen_owed.store(facts.serial, Ordering::Release);
        }
        if let Some(item) = facts.item {
            self.item_chosen(facts.serial, Some(item));
        }
        self.pending().push_back(facts);
        self.arrived.notify_one();
    }

    pub(crate) fn pop(&self) -> Option<DeathFacts> {
        self.pending().pop_front()
    }

    fn items_owed(&self) -> MutexGuard<'_, BTreeMap<u64, DeathItemChoice>> {
        self.items_owed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn owes_item(&self, item: ItemId) -> bool {
        is_reserved(&self.items_owed(), item)
    }

    pub(crate) fn defer_item_choice(&self, serial: u64, rank: Reputation) {
        self.items_owed()
            .entry(serial)
            .or_insert(DeathItemChoice::Monster(rank));
    }

    pub(crate) fn capture_pvp_item_choice(&self, serial: u64, drop: ItemDrop, inventory: &SharedInventory) -> bool {
        // The inventory operation can keep its economy hold while this projection is read.
        let Ok(state) = inventory.state.lock() else {
            return false;
        };
        let mut owed = self.items_owed();
        let eligible = state
            .slots
            .values()
            .map(|item| item.id)
            .filter(|&id| !is_reserved(&owed, id))
            .collect();
        owed.insert(serial, DeathItemChoice::PaidPvp { drop, eligible });
        true
    }

    pub(crate) fn item_choice_is_pending(&self, serial: u64) -> bool {
        self.item_choice(serial) == Some(None)
    }

    pub(crate) fn item_choice(&self, serial: u64) -> Option<Option<ItemId>> {
        self.items_owed().get(&serial).map(|choice| match choice {
            DeathItemChoice::Chosen(id) => Some(*id),
            DeathItemChoice::Monster(_) | DeathItemChoice::PaidPvp { .. } => None,
        })
    }

    pub(crate) fn item_chosen(&self, serial: u64, item: Option<ItemId>) {
        if let Some(id) = item {
            self.items_owed().insert(serial, DeathItemChoice::Chosen(id));
        } else {
            self.item_settled(serial);
        }
    }

    pub(crate) fn item_settled(&self, serial: u64) {
        self.items_owed().remove(&serial);
    }

    /// The outcome of the Zen of death `serial` is known; a newer death stays owed.
    pub(crate) fn zen_settled(&self, serial: u64) {
        // Failing means another death is owed, or this one was already settled.
        let paid = self
            .zen_owed
            .compare_exchange(serial, 0, Ordering::AcqRel, Ordering::Acquire);
        if paid.is_ok() {
            self.paid.notify_one();
        }
    }

    /// Returns once a payment leaves nothing owed, which never happens after giving up.
    pub(crate) async fn settled(&self) {
        loop {
            self.paid.notified().await;
            if !self.owes_zen() {
                return;
            }
        }
    }

    pub(crate) fn owes_zen(&self) -> bool {
        // Owed is read first: giving up marks the abandonment before it may clear the serial.
        self.zen_owed.load(Ordering::Acquire) != 0 || self.zen_abandoned()
    }

    pub(crate) fn abandon_zen(&self) {
        self.zen_abandoned.store(true, Ordering::Release);
    }

    pub(crate) fn zen_abandoned(&self) -> bool {
        self.zen_abandoned.load(Ordering::Acquire)
    }

    pub(crate) fn mark_dead(&self) {
        self.dead.store(true, Ordering::Release);
    }

    pub(crate) fn revived(&self) {
        self.dead.store(false, Ordering::Release);
    }

    /// Lets session requests refuse a fallen character without asking the simulation.
    pub(crate) fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Acquire)
    }

    pub(crate) async fn arrived(&self) {
        self.arrived.notified().await;
    }
}

/// Reads the carried Zen without waiting; `None` while something holds the inventory.
pub(crate) type CarriedZen = Arc<dyn Fn() -> Option<u32> + Send + Sync>;

/// What the simulation needs to kill and bring back one character.
#[derive(Clone)]
pub struct DeathHandle {
    pub(crate) rules: Arc<DeathRules>,
    pub(crate) inbox: Arc<DeathInbox>,
    pub(crate) carried_zen: CarriedZen,
    level: u16,
    reputation: Reputation,
    pub(crate) reputation_ledger: Option<Arc<crate::reputation::ReputationLedger>>,
}

impl DeathHandle {
    pub(crate) fn new(rules: Arc<DeathRules>, carried_zen: CarriedZen, level: u16) -> Self {
        Self {
            rules,
            inbox: Arc::default(),
            carried_zen,
            level,
            reputation: Reputation::Commoner,
            reputation_ledger: None,
        }
    }

    pub(crate) fn level(&self) -> u16 {
        self.level
    }

    /// A level reached while playing changes what the next death takes.
    pub(crate) fn set_level(&mut self, level: u16) {
        self.level = level;
    }

    /// The rank held when the character was loaded.
    pub(crate) fn ranked(mut self, reputation: Reputation) -> Self {
        self.reputation = reputation;
        self
    }

    pub(crate) fn reputation(&self) -> Reputation {
        self.reputation_ledger
            .as_ref()
            .map_or(self.reputation, |ledger| ledger.confirmed().rank)
    }

    /// Gives no balance while a death still owes Zen, so nobody returns to spend what it takes.
    pub(crate) fn held_until_charged(mut self) -> Self {
        let inbox = Arc::clone(&self.inbox);
        let balance = self.carried_zen;
        self.carried_zen = Arc::new(move || if inbox.owes_zen() { None } else { balance() });
        self
    }

    pub(crate) fn choose_item(
        &self,
        serial: u64,
        inventory: &SharedInventory,
        dice: &mut dyn Dice,
    ) -> Option<Option<ItemId>> {
        let _hold = inventory.try_hold()?;
        let state = inventory.state.try_lock().ok()?;
        if inventory.trade.is_reserved()
            || state.pending.is_some()
            || state.vault_pending.is_some()
            || state.wear.is_held()
            || state.repair_unsettled
            || !matches!(state.ground_pending, None | Some(GroundRequestKind::DeathDrop))
        {
            return None;
        }
        let mut owed = self.inbox.items_owed();
        let item = self.roll_item(serial, &state, &owed, dice);
        if let Some(id) = item {
            owed.insert(serial, DeathItemChoice::Chosen(id));
        } else {
            owed.remove(&serial);
        }
        Some(item)
    }

    fn roll_item(
        &self,
        serial: u64,
        state: &CharacterInventory,
        owed: &BTreeMap<u64, DeathItemChoice>,
        dice: &mut dyn Dice,
    ) -> Option<ItemId> {
        let paid = match owed.get(&serial) {
            Some(DeathItemChoice::PaidPvp { drop, eligible }) => Some((drop, eligible)),
            Some(DeathItemChoice::Chosen(id)) => return Some(*id),
            Some(DeathItemChoice::Monster(_)) | None => None,
        };
        let (equipped, backpack) = droppable(state, owed, paid.map(|(_, eligible)| eligible));
        let rank = match owed.get(&serial) {
            Some(DeathItemChoice::Monster(rank)) => *rank,
            _ => self.reputation(),
        };
        let choice = match paid {
            Some((drop, _)) => drop.choose_slot(&equipped, &backpack, dice),
            None => self.rules.penalty(rank).roll_dropped_item(&equipped, &backpack, dice),
        };
        let slot = match choice? {
            CharacterSlot::Equipment(index) => storage::ItemSlot::Equipment(index),
            CharacterSlot::Backpack(index) => storage::ItemSlot::Inventory(index),
        };
        state.slots.get(&wire_slot(slot).ok()?).map(|item| item.id)
    }

    /// Experience left after a monster kills a character who has `experience`.
    pub(crate) fn experience_after_death(&self, experience: u64, rank: Reputation) -> u64 {
        let penalty = self.rules.penalty(rank);
        penalty.experience_after_death(self.level, experience, ExperienceBand::of_level(self.level))
    }
}

fn is_reserved(owed: &BTreeMap<u64, DeathItemChoice>, item: ItemId) -> bool {
    owed.values()
        .any(|choice| matches!(choice, DeathItemChoice::Chosen(id) if *id == item))
}

/// Equipment indices and backpack indices of the items a death may leave.
fn droppable(
    state: &CharacterInventory,
    owed: &BTreeMap<u64, DeathItemChoice>,
    eligible: Option<&BTreeSet<ItemId>>,
) -> (Vec<u8>, Vec<u8>) {
    let (mut equipped, mut backpack) = (Vec::new(), Vec::new());
    for (&slot, item) in &state.slots {
        let Ok(definition) = state.catalog.validate_instance(&item.instance) else {
            continue;
        };
        // The same item the client may not drop by hand.
        if (definition.client.group == 14 && definition.client.number == 11)
            || is_reserved(owed, item.id)
            || eligible.is_some_and(|items| !items.contains(&item.id))
        {
            continue;
        }
        match CharacterSlot::from_index(slot) {
            Some(CharacterSlot::Equipment(index)) => equipped.push(index),
            Some(CharacterSlot::Backpack(index)) => backpack.push(index),
            None => {}
        }
    }
    (equipped, backpack)
}

#[cfg(test)]
mod tests {
    use std::pin::pin;
    use std::sync::atomic::AtomicUsize;
    use std::task::{Context, Waker};
    use std::thread;

    use super::*;

    fn owing() -> DeathInbox {
        let inbox = DeathInbox::default();
        inbox.push(DeathFacts {
            serial: 1,
            cause: DeathCause::Monster,
            rank_at_death: None,
            map: MapNumber(0),
            cell: Cell { x: 1, y: 1 },
            save: None,
            level: 1,
            item: None,
        });
        inbox
    }

    /// Follows the inbox being given up and tells whether each read still saw a debt.
    fn debt_always_seen(inboxes: &[DeathInbox], current: &AtomicUsize) -> bool {
        while let Some(inbox) = inboxes.get(current.load(Ordering::Acquire)) {
            if !inbox.owes_zen() {
                return false;
            }
        }
        true
    }

    fn wakes(inbox: &DeathInbox) -> bool {
        let mut waiting = pin!(inbox.settled());
        waiting
            .as_mut()
            .poll(&mut Context::from_waker(Waker::noop()))
            .is_ready()
    }

    #[test]
    fn only_the_payment_of_the_newest_death_wakes_who_waits() {
        let inbox = owing();
        inbox.push(DeathFacts {
            serial: 2,
            ..inbox.pop().unwrap()
        });

        inbox.zen_settled(1);
        assert!(!wakes(&inbox));

        inbox.zen_settled(2);
        assert!(wakes(&inbox));
    }

    #[test]
    fn a_debt_given_up_never_wakes_who_waits() {
        let inbox = owing();

        inbox.abandon_zen();
        inbox.zen_settled(1);

        assert!(!wakes(&inbox));
    }

    #[test]
    fn a_debt_given_up_while_it_is_read_never_looks_paid() {
        let inboxes: Vec<_> = (0..100_000).map(|_| owing()).collect();
        let current = AtomicUsize::new(0);
        thread::scope(|scope| {
            let reader = scope.spawn(|| debt_always_seen(&inboxes, &current));
            for (index, inbox) in inboxes.iter().enumerate() {
                current.store(index, Ordering::Release);
                std::hint::spin_loop();
                inbox.abandon_zen();
                inbox.zen_settled(1);
            }
            current.store(inboxes.len(), Ordering::Release);
            assert!(reader.join().is_ok_and(|seen| seen));
        });
    }
}

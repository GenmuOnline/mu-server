//! Live wear of a character's items and what a repair request means for them.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use game::durability::{
    LiveDurability, PendingWear, PeriodicClock, RepairItem, RepairOutcome, RepairPlan, WearMeter, WearRules,
    periodic_slots,
};
use game::items::{ClientItem, ItemDefinition, ItemInstance};
use game::shop::gear_purchase_value;
use protocol::Packet;
use protocol::profiles::WriteError;
use protocol::profiles::custom_1_02_09::game::{ItemDurability, RepairResult};
use storage::ItemId;

#[cfg(test)]
mod tests;

pub(crate) type WeaponItems = [Option<(ItemId, ClientItem)>; 2];

#[derive(Clone, Copy)]
struct Tracked {
    live: LiveDurability,
    meter: WearMeter,
    banked_units: u8,
}

impl Tracked {
    fn new(durability: u8) -> Self {
        Self {
            live: LiveDurability::new(durability),
            meter: WearMeter::default(),
            banked_units: 0,
        }
    }
}

/// Meters and persisted values of one character's items; the live value stays on the item itself.
pub(crate) struct Ledger<K> {
    items: BTreeMap<K, Tracked>,
    clock: PeriodicClock,
    holds: Arc<AtomicU32>,
}

impl<K> Default for Ledger<K> {
    fn default() -> Self {
        Self {
            items: BTreeMap::new(),
            clock: PeriodicClock::default(),
            holds: Arc::default(),
        }
    }
}

/// While alive, the character's items gain no wear.
pub(crate) struct Hold(Arc<AtomicU32>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<K: Ord + Copy> Ledger<K> {
    pub(crate) fn hold(&self) -> Hold {
        self.holds.fetch_add(1, Ordering::AcqRel);
        Hold(Arc::clone(&self.holds))
    }

    pub(crate) fn is_held(&self) -> bool {
        self.holds.load(Ordering::Acquire) != 0
    }

    /// Adds wear to an item and reports whether it lost a unit of `durability`.
    pub(crate) fn take_unit(&mut self, key: K, durability: &mut u8, points: u32, limit: u32) -> bool {
        let released = self.release_banked(key, durability);
        let tracked = self.items.entry(key).or_insert_with(|| Tracked::new(*durability));
        let lost = tracked.meter.add(points, limit, tracked.live.current_mut());
        if lost {
            *durability = tracked.live.current();
        }
        released || lost
    }

    /// Keeps wear that arrives while the durability must not move.
    pub(crate) fn bank(&mut self, key: K, durability: u8, points: u32, limit: u32) {
        let tracked = self.items.entry(key).or_insert_with(|| Tracked::new(durability));
        let before = tracked.live.current();
        let mut after = before.saturating_sub(tracked.banked_units);
        tracked.meter.add(points, limit, &mut after);
        tracked.banked_units = before - after;
    }

    pub(crate) fn has_banked(&self) -> bool {
        self.items.values().any(|tracked| tracked.banked_units != 0)
    }

    pub(crate) fn release_banked(&mut self, key: K, durability: &mut u8) -> bool {
        let Some(tracked) = self.items.get_mut(&key) else {
            return false;
        };
        let units = std::mem::take(&mut tracked.banked_units);
        let before = tracked.live.current();
        let after = before.saturating_sub(units);
        if before == after {
            return false;
        }
        *tracked.live.current_mut() = after;
        *durability = after;
        true
    }

    /// Leaves no deferred units for items that left this inventory during the write.
    pub(crate) fn forget_banked(&mut self) {
        for tracked in self.items.values_mut() {
            tracked.banked_units = 0;
        }
    }

    /// What has to be written, by item.
    pub(crate) fn pending(&self) -> Vec<(K, PendingWear)> {
        let pending = |(&key, tracked): (&K, &Tracked)| tracked.live.pending().map(|wear| (key, wear));
        self.items.iter().filter_map(pending).collect()
    }

    pub(crate) fn confirm(&mut self, key: K, written: u8) {
        if let Some(tracked) = self.items.get_mut(&key) {
            tracked.live.confirm(written);
        }
    }

    /// Adopts what a refused save found; an item without a row is no longer tracked.
    pub(crate) fn adopt_row(&mut self, key: K, row: Option<u8>, durability: Option<&mut u8>) {
        let (Some(row), Some(durability), Some(tracked)) = (row, durability, self.items.get_mut(&key)) else {
            self.items.remove(&key);
            return;
        };
        tracked.live.reconcile(row);
        *durability = tracked.live.current();
    }

    /// Carries meters and unsaved wear over to freshly loaded rows, adjusting their durability.
    pub(crate) fn reloaded<'a>(&self, rows: impl IntoIterator<Item = (K, &'a mut u8)>) -> Self
    where
        K: 'a,
    {
        let mut items = BTreeMap::new();
        for (key, row) in rows {
            if let Some(mut tracked) = self.items.get(&key).copied() {
                tracked.live.rebase(*row);
                *row = tracked.live.current();
                items.insert(key, tracked);
            }
        }
        Self {
            items,
            clock: self.clock,
            holds: Arc::clone(&self.holds),
        }
    }

    /// Advances one second and returns the slots that gain wear now.
    pub(crate) fn second(
        &mut self,
        rules: &WearRules,
        safe_zone: bool,
        equipped: impl Fn(u8) -> Option<ClientItem>,
    ) -> Vec<u8> {
        if self.clock.tick(rules) {
            periodic_slots(safe_zone, equipped)
        } else {
            Vec::new()
        }
    }

    /// Wears the item of a slot returned by [`Ledger::second`].
    pub(crate) fn wear_periodically(&mut self, rules: &WearRules, key: K, durability: &mut u8) -> bool {
        self.take_unit(key, durability, rules.periodic_points.get(), rules.periodic_limit)
    }
}

/// An item as the repair rules see it, or none if it has no durability to restore.
pub(crate) fn repair_offer(
    slot: u8,
    definition: &ItemDefinition,
    instance: &ItemInstance,
    maximum: u16,
) -> Option<RepairItem> {
    let maximum = u8::try_from(maximum).ok().filter(|&maximum| maximum > 0)?;
    Some(RepairItem {
        slot,
        client: definition.client,
        durability: instance.durability,
        maximum,
        // An item whose value is not supported yet is refused, never priced as zero.
        purchase_value: gear_purchase_value(definition, instance).ok(),
    })
}

/// One accepted repair of a plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Charge {
    pub(crate) slot: u8,
    pub(crate) cost: u32,
    pub(crate) durability: u8,
}

pub(crate) fn charges(plan: &RepairPlan) -> Vec<Charge> {
    plan.steps
        .iter()
        .filter_map(|step| match step.outcome {
            RepairOutcome::Repaired { cost, durability, .. } => Some(Charge {
                slot: step.slot,
                cost,
                durability,
            }),
            RepairOutcome::Refused => None,
        })
        .collect()
}

pub(crate) fn item_durability(slot: u8, durability: u8) -> Result<Packet, WriteError> {
    ItemDurability {
        slot,
        durability,
        flag: 0,
    }
    .write()
}

pub(crate) fn repair_result(zen: u32) -> Result<Packet, WriteError> {
    RepairResult { zen }.write()
}

/// The answers of a persisted plan, each repaired item announcing its durability first.
pub(crate) fn repair_packets(plan: &RepairPlan) -> Result<Vec<Packet>, WriteError> {
    let mut packets = Vec::new();
    for step in &plan.steps {
        if let RepairOutcome::Repaired { durability, .. } = step.outcome {
            packets.push(item_durability(step.slot, durability)?);
        }
        packets.push(repair_result(step.reply_zen())?);
    }
    Ok(packets)
}

/// Whether the revision found after a repair is the one that repair produced, not a foreign one.
pub(crate) fn is_own_revision<V: PartialEq>(after_charged: Option<V>, found: V) -> bool {
    after_charged == Some(found)
}

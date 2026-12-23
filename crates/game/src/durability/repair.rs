use super::single::{to_single, truncate};
use crate::items::ClientItem;

const LAST_SLOT: u8 = 75;
const ALL_SLOTS: u8 = 255;
const NPC_REQUEST: u8 = 0;
const INVENTORY_REQUEST: u8 = 1;

/// Repair numbers of one game profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairRules {
    /// Highest purchase value used for pricing.
    pub price_cap: u32,
    /// Percentage of the price charged for a broken item.
    pub broken_percent: u32,
    /// Percentage added when repairing without an NPC.
    pub self_surcharge_percent: u32,
    /// Lowest level allowed to repair without an NPC.
    pub self_minimum_level: u16,
}

/// Where the repair was requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairPlace {
    /// Through an NPC's repair window.
    Npc,
    /// From the character's own inventory.
    Inventory,
}

/// Resolves the place byte of a request; an NPC repair needs an open window of a repairing class.
pub fn repair_place(byte: u8, open_npc_class: Option<u16>, repairers: &[u16]) -> Option<RepairPlace> {
    match byte {
        NPC_REQUEST => open_npc_class
            .filter(|class| repairers.contains(class))
            .map(|_| RepairPlace::Npc),
        INVENTORY_REQUEST => Some(RepairPlace::Inventory),
        _ => None,
    }
}

/// An item offered for repair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairItem {
    /// Absolute character slot, 0 to 75.
    pub slot: u8,
    /// Client identity.
    pub client: ClientItem,
    /// Current durability.
    pub durability: u8,
    /// Fully repaired durability.
    pub maximum: u8,
    /// Purchase value of this instance with level and options; unknown values are never guessed.
    pub purchase_value: Option<u32>,
}

/// Who pays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairCustomer {
    /// Carried Zen.
    pub zen: u32,
    /// Character level.
    pub level: u16,
    /// Where the request came from.
    pub place: RepairPlace,
}

/// What happened to one requested slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepairOutcome {
    /// The item is restored and paid for.
    Repaired {
        /// Zen charged.
        cost: u32,
        /// Durability after repair.
        durability: u8,
        /// Zen left after this charge.
        balance: u32,
    },
    /// Nothing changed for this slot.
    Refused,
}

/// One answer of a request, in the order it is charged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RepairStep {
    /// Absolute character slot.
    pub slot: u8,
    /// Result for this slot.
    pub outcome: RepairOutcome,
}

impl RepairStep {
    /// Zen value of the reply packet: the balance after a repair, zero when refused.
    pub fn reply_zen(self) -> u32 {
        match self.outcome {
            RepairOutcome::Repaired { balance, .. } => balance,
            RepairOutcome::Refused => 0,
        }
    }
}

/// Outcome of a request before it is persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepairPlan {
    /// One answer per handled slot.
    pub steps: Vec<RepairStep>,
    /// Carried Zen after every accepted repair.
    pub zen: u32,
}

/// What the server does with a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RepairResponse {
    /// The slot byte names nothing and gets no answer.
    Silent,
    /// Answers to send once the plan is persisted.
    Plan(RepairPlan),
}

/// The whole request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RepairError {
    /// Repairing without an NPC needs a higher level.
    #[error("level is too low to repair without an NPC")]
    LevelTooLow,
    /// Two offered items claim one slot.
    #[error("two items were offered for one slot")]
    DuplicateSlot,
    /// An offered item sits outside the character inventory.
    #[error("an offered item is outside the character inventory")]
    SlotOutOfRange,
}

/// Whether 1.02i with the repack rules lets this family be repaired.
pub fn is_repairable(item: ClientItem) -> bool {
    !matches!(
        super::legacy_type(item),
        0x87 | 0x8f | 0x187..=0x19f | 0x1a0..=0x1a5 | 0x1aa | 0x1c0..=0x1fe | 0x3a5
    )
}

/// Zen to restore an item, or none when it is full or has no durability to restore.
pub fn repair_price(
    rules: &RepairRules,
    purchase_value: u32,
    durability: u8,
    maximum: u8,
    place: RepairPlace,
) -> Option<u32> {
    if durability >= maximum {
        return None;
    }
    let base = round_down(purchase_value.min(rules.price_cap) / 3, 99);
    let root = f64::from(base).sqrt();
    let missing = to_single(1.0 - f64::from(durability) / f64::from(maximum));
    let (square, fourth) = (to_single(root), to_single(root.sqrt()));
    let mut price = to_single(3.0 * f64::from(square) * f64::from(fourth) * f64::from(missing) + 1.0);
    if durability == 0 {
        price = to_single(f64::from(fraction(rules.broken_percent)) * f64::from(price));
    }
    if place == RepairPlace::Inventory {
        let surcharge = f64::from(price) * f64::from(fraction(rules.self_surcharge_percent));
        price = to_single(surcharge + f64::from(price));
    }
    Some(round_down(truncate(f64::from(price)), 10)).filter(|&price| price > 0)
}

/// Plans a request for one slot, or for every offered slot in ascending order with slot 255.
pub fn plan_repairs(
    rules: &RepairRules,
    customer: RepairCustomer,
    slot: u8,
    items: &[RepairItem],
) -> Result<RepairResponse, RepairError> {
    if customer.place == RepairPlace::Inventory && customer.level < rules.self_minimum_level {
        return Err(RepairError::LevelTooLow);
    }
    let ordered = by_slot(items)?;
    let requested: Vec<u8> = match slot {
        ALL_SLOTS => ordered.iter().map(|item| item.slot).collect(),
        0..=LAST_SLOT => vec![slot],
        _ => return Ok(RepairResponse::Silent),
    };
    let mut plan = RepairPlan {
        steps: Vec::new(),
        zen: customer.zen,
    };
    for slot in requested {
        let item = ordered.iter().find(|item| item.slot == slot);
        let outcome = item.map_or(RepairOutcome::Refused, |item| {
            charge(rules, customer.place, item, &mut plan.zen)
        });
        plan.steps.push(RepairStep { slot, outcome });
    }
    Ok(RepairResponse::Plan(plan))
}

fn by_slot(items: &[RepairItem]) -> Result<Vec<RepairItem>, RepairError> {
    let mut ordered = items.to_vec();
    ordered.sort_by_key(|item| item.slot);
    if ordered.iter().any(|item| item.slot > LAST_SLOT) {
        return Err(RepairError::SlotOutOfRange);
    }
    if ordered.windows(2).any(|pair| pair[0].slot == pair[1].slot) {
        return Err(RepairError::DuplicateSlot);
    }
    Ok(ordered)
}

// The price must be strictly below the Zen left.
fn charge(rules: &RepairRules, place: RepairPlace, item: &RepairItem, zen: &mut u32) -> RepairOutcome {
    let cost = item
        .purchase_value
        .filter(|_| is_repairable(item.client))
        .and_then(|value| repair_price(rules, value, item.durability, item.maximum, place));
    let Some(cost) = cost.filter(|&cost| cost < *zen) else {
        return RepairOutcome::Refused;
    };
    *zen -= cost;
    RepairOutcome::Repaired {
        cost,
        durability: item.maximum,
        balance: *zen,
    }
}

fn fraction(percent: u32) -> f32 {
    to_single(f64::from(percent) / 100.0)
}

// Hundreds from 1000 up, tens above `tens_above`, otherwise exact.
fn round_down(value: u32, tens_above: u32) -> u32 {
    if value >= 1_000 {
        value / 100 * 100
    } else if value > tens_above {
        value / 10 * 10
    } else {
        value
    }
}

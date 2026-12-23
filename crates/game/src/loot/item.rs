use std::collections::BTreeMap;
use std::num::{NonZeroU8, NonZeroU32};

use super::{LootDeath, LootRules, chance};
use crate::Dice;
use crate::items::{ItemCatalog, ItemInstance, ItemKey, OptionKind};

// The original's option odds, as the face a roll must stay below.
const HUNDRED: NonZeroU32 = NonZeroU32::MIN.saturating_add(99);
const TIERS: NonZeroU32 = NonZeroU32::MIN.saturating_add(2);
const EXCELLENT_BITS: NonZeroU32 = NonZeroU32::MIN.saturating_add(5);
const SKILL_BELOW: u32 = 6;
const LUCK_BELOW: u32 = 4;
const EXCELLENT_LUCK_BELOW: u32 = 1;
const EXCELLENT_MASK_BELOW: [u32; 6] = [100, 32, 32, 0, 0, 0];
// For each tier: the face the additional roll must stay below and the grade it gives.
const ADDITIONAL: [(u32, u8); 3] = [(4, 3), (8, 2), (12, 1)];

/// The candidates of each monster level, built by the caller when it loads its catalog.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LootTables {
    /// Keyed by the level of the monster that dies.
    pub levels: BTreeMap<u16, LevelDrops>,
}

/// What a monster of one level can drop.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LevelDrops {
    /// The common list.
    pub common: Vec<LootCandidate>,
    /// The Excellent reserve, which may be empty.
    pub excellent: Vec<LootCandidate>,
}

/// One item a list can give.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LootCandidate {
    /// What it is.
    pub definition: ItemKey,
    /// Upgrade level it drops with when it comes out common.
    pub level: u8,
    /// How likely it is against the rest of its list.
    pub weight: NonZeroU32,
    /// Units it drops with, for stacks; otherwise it drops at full durability.
    pub units: Option<NonZeroU8>,
    /// Whether one of the first four classes needs an evolution to use it.
    pub evolves: bool,
}

/// A candidate that passed every roll deciding whether it drops.
struct Picked<'a> {
    candidate: &'a LootCandidate,
    level: u8,
    excellent: bool,
}

pub(super) fn draw(death: &LootDeath<'_>, rules: &LootRules, dice: &mut dyn Dice) -> Option<ItemInstance> {
    let drops = death.tables.levels.get(&death.monster.level);
    let excellent_route = rules.excellent_one_in.is_some_and(|sides| dice.roll(sides) == 1);
    let picked = if excellent_route {
        pick_from_reserve(death, rules, &drops?.excellent, dice)
    } else if chance::passes(death, rules, dice) {
        choose(&drops?.common, dice).map(|candidate| Picked {
            candidate,
            level: candidate.level,
            excellent: false,
        })
    } else {
        None
    }?;
    build(death.catalog, &picked, dice)
}

// An item of the reserve comes out without upgrade, even when its evolution turns it common.
fn pick_from_reserve<'a>(
    death: &LootDeath<'_>,
    rules: &LootRules,
    reserve: &'a [LootCandidate],
    dice: &mut dyn Dice,
) -> Option<Picked<'a>> {
    let candidate = choose(reserve, dice)?;
    let excellent = !candidate.evolves || dice.roll(HUNDRED) == 1;
    chance::passes(death, rules, dice).then_some(Picked {
        candidate,
        level: 0,
        excellent,
    })
}

fn choose<'a>(list: &'a [LootCandidate], dice: &mut dyn Dice) -> Option<&'a LootCandidate> {
    let total = list
        .iter()
        .try_fold(0_u32, |sum, candidate| sum.checked_add(candidate.weight.get()))?;
    let mut face = dice.roll(NonZeroU32::new(total)?);
    list.iter().find(|candidate| {
        let found = face < candidate.weight.get();
        face = face.saturating_sub(candidate.weight.get());
        found
    })
}

// Every option is rolled before filtering, so the rolls do not depend on the item.
fn build(catalog: &ItemCatalog, picked: &Picked<'_>, dice: &mut dyn Dice) -> Option<ItemInstance> {
    let mut options = roll_options(picked.excellent, dice);
    let definition = catalog.get(&picked.candidate.definition.0)?;
    options.retain(|option, _| definition.options.contains(option));
    let mut item = ItemInstance {
        definition: definition.key.clone(),
        level: picked.level,
        durability: 0,
        options,
    };
    let full = definition
        .attributes(&item, catalog.durability_rules())
        .ok()?
        .max_durability;
    item.durability = match picked.candidate.units {
        Some(units) => units.get(),
        None => u8::try_from(full).ok()?,
    };
    Some(item)
}

fn roll_options(excellent: bool, dice: &mut dyn Dice) -> BTreeMap<OptionKind, u8> {
    let additional = roll_additional(dice);
    let mask = excellent.then(|| roll_excellent_mask(dice));
    let (skill_below, luck_below) = if excellent {
        (HUNDRED.get(), EXCELLENT_LUCK_BELOW)
    } else {
        (SKILL_BELOW, LUCK_BELOW)
    };
    let skill = (dice.roll(HUNDRED) < skill_below).then_some(1);
    let luck = (dice.roll(HUNDRED) < luck_below).then_some(1);
    [
        (OptionKind::Additional, additional),
        (OptionKind::Excellent, mask),
        (OptionKind::Skill, skill),
        (OptionKind::Luck, luck),
    ]
    .into_iter()
    .filter_map(|(option, grade)| Some((option, grade?)))
    .collect()
}

fn roll_additional(dice: &mut dyn Dice) -> Option<u8> {
    let face = dice.roll(HUNDRED);
    let tier = usize::try_from(dice.roll(TIERS)).ok()?;
    let &(below, grade) = ADDITIONAL.get(tier)?;
    (face < below).then_some(grade)
}

fn roll_excellent_mask(dice: &mut dyn Dice) -> u8 {
    let mut mask = 0;
    for below in EXCELLENT_MASK_BELOW {
        if dice.roll(HUNDRED) >= below {
            break;
        }
        mask |= 1 << dice.roll(EXCELLENT_BITS);
    }
    mask
}

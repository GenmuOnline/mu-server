use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU8, NonZeroU32};

use thiserror::Error;

use super::{LootDeath, MonsterDropNumbers, MonsterDropRules, chance};
use crate::Dice;
use crate::items::{CatalogError, ItemCatalog, ItemDefinition, ItemInstance, ItemKey, ItemProblem, OptionKind};

const HUNDRED: NonZeroU32 = NonZeroU32::MIN.saturating_add(99);
const TIERS: NonZeroU32 = NonZeroU32::MIN.saturating_add(2);
const EXCELLENT_BITS: NonZeroU32 = NonZeroU32::MIN.saturating_add(5);
// The mask table of the original binary, one face of a hundred per attempt.
const EXCELLENT_MASK_BELOW: [u32; 6] = [100, 32, 32, 0, 0, 0];

/// How durable a dropped item is; there is no default, so a stack never drops full by omission.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DropDurability {
    /// The maximum of its level and options.
    Full,
    /// This many units.
    Units(NonZeroU8),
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
    /// Upgrade level in the common list; the reserve always drops without upgrade.
    pub level: u8,
    /// How likely it is against the rest of its list.
    pub weight: NonZeroU32,
    /// How durable it drops.
    pub durability: DropDurability,
    /// Whether one of the first four classes needs an evolution to use it.
    pub evolves: bool,
}

/// Why a list cannot be drawn from.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
pub enum MonsterDropTableError {
    /// The catalog has no item of this name.
    #[error("monster level {level}: unknown item {definition:?}")]
    UnknownItem {
        /// Level of the monster whose list names it.
        level: u16,
        /// The name.
        definition: ItemKey,
    },
    /// The candidate would drop as an item the catalog rejects.
    #[error("monster level {level}: {source}")]
    InvalidItem {
        /// Level of the monster whose list names it.
        level: u16,
        /// What the catalog rejects.
        source: CatalogError,
    },
    /// The weights of one list do not fit a single roll.
    #[error("monster level {level}: adding weight {weight} to {total} overflows")]
    WeightOverflow {
        /// Level of the monster whose list it is.
        level: u16,
        /// The sum before the offending candidate.
        total: u32,
        /// Its weight.
        weight: u32,
    },
}

/// The candidates of each monster level, checked against the catalog they will drop from.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MonsterDropTables(BTreeMap<u16, Lists>);

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct Lists {
    common: List,
    excellent: List,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct List {
    // Absent for an empty list, which has nothing to roll for.
    total: Option<NonZeroU32>,
    entries: Vec<Entry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    definition: ItemKey,
    level: u8,
    weight: NonZeroU32,
    plain_durability: u8,
    excellent_durability: u8,
    options: BTreeSet<OptionKind>,
    evolves: bool,
}

/// Which list of which monster level is being checked.
#[derive(Clone, Copy)]
struct Source<'a> {
    catalog: &'a ItemCatalog,
    monster_level: u16,
    reserve: bool,
}

impl MonsterDropTables {
    /// Checks every candidate, keyed by the level of the monster that dies.
    pub fn new(levels: &BTreeMap<u16, LevelDrops>, catalog: &ItemCatalog) -> Result<Self, MonsterDropTableError> {
        levels
            .iter()
            .map(|(&monster_level, drops)| {
                let source = |reserve| Source {
                    catalog,
                    monster_level,
                    reserve,
                };
                let common = source(false).list(&drops.common)?;
                let excellent = source(true).list(&drops.excellent)?;
                Ok((monster_level, Lists { common, excellent }))
            })
            .collect::<Result<_, _>>()
            .map(Self)
    }
}

impl Source<'_> {
    fn list(self, candidates: &[LootCandidate]) -> Result<List, MonsterDropTableError> {
        let mut total = 0_u32;
        let mut entries = Vec::with_capacity(candidates.len());
        for candidate in candidates {
            let weight = candidate.weight.get();
            total = total.checked_add(weight).ok_or(MonsterDropTableError::WeightOverflow {
                level: self.monster_level,
                total,
                weight,
            })?;
            entries.push(self.entry(candidate)?);
        }
        Ok(List {
            total: NonZeroU32::new(total),
            entries,
        })
    }

    fn entry(self, candidate: &LootCandidate) -> Result<Entry, MonsterDropTableError> {
        let definition =
            self.catalog
                .get(&candidate.definition.0)
                .ok_or_else(|| MonsterDropTableError::UnknownItem {
                    level: self.monster_level,
                    definition: candidate.definition.clone(),
                })?;
        let level = if self.reserve { 0 } else { candidate.level };
        let durability = |excellent| {
            full_or_units(self.catalog, definition, level, candidate.durability, excellent).map_err(|source| {
                MonsterDropTableError::InvalidItem {
                    level: self.monster_level,
                    source,
                }
            })
        };
        // Only the reserve can make a candidate Excellent, and only an evolving one can turn common.
        let can_be_excellent = self.reserve && definition.options.contains(&OptionKind::Excellent);
        let excellent_durability = durability(can_be_excellent)?;
        let plain_durability = match can_be_excellent && candidate.evolves {
            true => durability(false)?,
            false => excellent_durability,
        };
        Ok(Entry {
            definition: definition.key.clone(),
            level,
            weight: candidate.weight,
            plain_durability,
            excellent_durability,
            options: definition.options.clone(),
            evolves: candidate.evolves,
        })
    }
}

// Builds the item the candidate would drop, so the catalog judges it before any death does.
fn full_or_units(
    catalog: &ItemCatalog,
    definition: &ItemDefinition,
    level: u8,
    durability: DropDurability,
    excellent: bool,
) -> Result<u8, CatalogError> {
    let excellent = excellent && definition.options.contains(&OptionKind::Excellent);
    let mut item = ItemInstance {
        definition: definition.key.clone(),
        level,
        durability: 0,
        options: excellent.then_some((OptionKind::Excellent, 1)).into_iter().collect(),
    };
    let full = definition.attributes(&item, catalog.durability_rules())?.max_durability;
    item.durability = match durability {
        DropDurability::Units(units) => units.get(),
        DropDurability::Full => u8::try_from(full).map_err(|_| CatalogError {
            key: definition.key.clone(),
            problem: ItemProblem::DurabilityOutOfRange(full),
        })?,
    };
    catalog.validate_instance(&item)?;
    Ok(item.durability)
}

/// A candidate that passed every roll deciding whether it drops.
struct Picked<'a> {
    entry: &'a Entry,
    excellent: bool,
}

pub(super) fn draw(death: &LootDeath<'_>, rules: &MonsterDropRules, dice: &mut dyn Dice) -> Option<ItemInstance> {
    let lists = death.tables.0.get(&death.monster.level);
    let excellent_route = rules
        .numbers()
        .excellent_one_in
        .is_some_and(|sides| dice.roll(sides) == 1);
    let picked = if excellent_route {
        pick_from_reserve(death, rules, &lists?.excellent, dice)
    } else if chance::passes(death, rules, dice) {
        choose(&lists?.common, dice).map(|entry| Picked {
            entry,
            excellent: false,
        })
    } else {
        None
    }?;
    Some(build(&picked, rules.numbers(), dice))
}

// Face zero of the evolution roll leaves no item and asks for no chance, as the original does.
fn pick_from_reserve<'a>(
    death: &LootDeath<'_>,
    rules: &MonsterDropRules,
    reserve: &'a List,
    dice: &mut dyn Dice,
) -> Option<Picked<'a>> {
    let entry = choose(reserve, dice)?;
    let excellent = match entry.evolves.then(|| dice.roll(HUNDRED)) {
        Some(0) => return None,
        Some(face) => face == 1,
        None => true,
    };
    chance::passes(death, rules, dice).then_some(Picked { entry, excellent })
}

fn choose<'a>(list: &'a List, dice: &mut dyn Dice) -> Option<&'a Entry> {
    let mut face = dice.roll(list.total?);
    list.entries.iter().find(|entry| {
        let found = face < entry.weight.get();
        face = face.saturating_sub(entry.weight.get());
        found
    })
}

// Every option is rolled before filtering, so the rolls do not depend on the item.
fn build(picked: &Picked<'_>, numbers: &MonsterDropNumbers, dice: &mut dyn Dice) -> ItemInstance {
    let entry = picked.entry;
    let mut options = roll_options(picked.excellent, numbers, dice);
    options.retain(|option, _| entry.options.contains(option));
    let durability = if options.contains_key(&OptionKind::Excellent) {
        entry.excellent_durability
    } else {
        entry.plain_durability
    };
    ItemInstance {
        definition: entry.definition.clone(),
        level: entry.level,
        durability,
        options,
    }
}

fn roll_options(excellent: bool, numbers: &MonsterDropNumbers, dice: &mut dyn Dice) -> BTreeMap<OptionKind, u8> {
    let additional = roll_additional(numbers, dice);
    let mask = excellent.then(|| roll_excellent_mask(dice));
    let odds = if excellent {
        numbers.excellent_options
    } else {
        numbers.common_options
    };
    let skill = (dice.roll(HUNDRED) < odds.skill_below).then_some(1);
    let luck = (dice.roll(HUNDRED) < odds.luck_below).then_some(1);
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

fn roll_additional(numbers: &MonsterDropNumbers, dice: &mut dyn Dice) -> Option<u8> {
    let face = dice.roll(HUNDRED);
    let tier = usize::try_from(dice.roll(TIERS)).ok()?;
    let tier = numbers.additional.get(tier)?;
    (face < tier.below).then_some(tier.grade)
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

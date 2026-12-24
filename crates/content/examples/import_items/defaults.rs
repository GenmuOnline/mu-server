//! Our data for an item nobody has published yet, decided by the rules of the 1.02i server.

use game::items::{EquipKind, OptionKind};

use super::definition::{Definition, Durability};
use super::source::Row;

const HIGHEST_UPGRADE: u8 = 13;
const DARK_LORD: &str = "dark_lord";

/// MyDLL answers for these items instead of the row: who may wear them and from which level.
pub(crate) struct WearRule {
    pub(crate) only: Option<&'static str>,
    pub(crate) level: u16,
}

pub(crate) fn wear_rule(row: &Row) -> Option<WearRule> {
    let (only, level) = match (row.group, row.number) {
        (13, 4) => (Some(DARK_LORD), 218),
        (13, 5) => (Some(DARK_LORD), 0),
        (13, 20 | 21) => (None, 94),
        (13, 22) => (None, 102),
        (13, 23) => (None, 108),
        (13, 24) => (None, 111),
        (13, 30) => (Some(DARK_LORD), 180),
        _ => return None,
    };
    Some(WearRule { only, level })
}

// Crossbows, staffs and two-handed weapons have no equipment type here yet.
pub(crate) fn equip(row: &Row) -> Option<EquipKind> {
    let one_handed = row.size[0] < 2;
    match (row.group, row.number) {
        (0..=3, _) if one_handed => Some(EquipKind::OneHand),
        (4, 0..=6 | 17 | 20 | 21) => Some(EquipKind::Bow),
        (4, 15) => Some(EquipKind::Arrow),
        (6, _) => Some(EquipKind::Shield),
        // Only the second wings grow their required level by five per upgrade.
        (12, 3..=6) => Some(EquipKind::Wings),
        (13, 5) => Some(EquipKind::Raven),
        (13, 8 | 9 | 20..=24) => Some(EquipKind::Ring),
        _ => None,
    }
}

pub(crate) fn options(row: &Row) -> Vec<OptionKind> {
    use OptionKind::{Additional, Excellent, Luck, Skill, WingSpecial};
    match equip(row) {
        Some(EquipKind::OneHand | EquipKind::Bow | EquipKind::Shield) => {
            let skill = has_skill(row).then_some(Skill);
            skill.into_iter().chain([Luck, Additional, Excellent]).collect()
        }
        Some(EquipKind::Wings) => vec![Luck, Additional, WingSpecial],
        _ => Vec::new(),
    }
}

// The server grants the weapon skill by item type and by which classes may wear it.
fn has_skill(row: &Row) -> bool {
    let index = u16::from(row.group) * 32 + u16::from(row.number);
    let [_, knight, elf, gladiator] = row.classes;
    (gladiator != 0 && matches!(index, 18 | 21 | 31))
        || (knight != 0
            && matches!(index, 3..=17 | 19 | 20 | 34..=63 | 65 | 67..=70 | 96 | 100 | 103..=106 | 196..=223))
        || (elf != 0 && matches!(index, 128..=159) && !matches!(index, 135 | 143))
}

// The client shows durability in one byte: an upgrade that would pass it cannot exist.
pub(crate) fn fitting_level(definition: &Definition, rules: &Durability) -> u8 {
    let excellent = definition.options.iter().any(|name| name == "excellent");
    let bonus = if excellent { rules.excellent_bonus } else { 0 };
    let fits = |level: &u8| {
        let upgrade = rules.normal_bonus.get(usize::from(*level)).copied().unwrap_or(0);
        let maximum = u32::from(definition.durability) + u32::from(upgrade) + u32::from(bonus);
        definition.durability == 0 || maximum <= u32::from(u8::MAX)
    };
    (0..=definition.max_level).take_while(fits).last().unwrap_or(0)
}

pub(crate) fn max_level(row: &Row) -> u8 {
    match (row.group, row.number) {
        (4, 7 | 15) => 0,
        (0..=11, _) | (12, 0..=6) => HIGHEST_UPGRADE,
        // These two tell their variants apart by level.
        (12, 11) => 6,
        (13, 10) => 5,
        // Rings and pendants drop upgraded, and their resistance grows with it.
        (13, 8 | 9 | 12 | 13 | 21..=28) => 5,
        // The general filter also upgrades Fruit; the server's own lists insert their items at +0.
        (13, 15) if row.marked_in_range() && row.level > 0 => 5,
        _ => 0,
    }
}

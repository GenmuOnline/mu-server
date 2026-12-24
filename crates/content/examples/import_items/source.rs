//! The rows of `item(Kor).txt`, read the way the 1.02i server loads them.

use std::collections::BTreeMap;

use crate::importing::{LineError, meaningful_lines, parse_number};

const GROUP_SIZE: u8 = 16;
const DRAWN_NUMBERS: u8 = 32;
const ROW_PREFIX: usize = 6;

#[derive(Debug, Clone, Default)]
pub(crate) struct Row {
    pub(crate) line: usize,
    pub(crate) group: u8,
    pub(crate) number: u8,
    pub(crate) size: [u8; 2],
    pub(crate) drops: bool,
    pub(crate) level: u16,
    pub(crate) required_level: u16,
    pub(crate) damage: [u16; 2],
    pub(crate) attack_speed: u16,
    pub(crate) durability: u16,
    pub(crate) strength: u16,
    pub(crate) agility: u16,
    pub(crate) energy: u16,
    pub(crate) defense: u16,
    pub(crate) blocking: u16,
    pub(crate) resistance: [u8; 4],
    /// Wizard, knight and elf marks, then the two bits for gladiator and lord.
    pub(crate) classes: [u8; 4],
}

// The server's draw takes the number modulo 32, so higher rows never come out of it.
impl Row {
    pub(crate) fn marked_in_range(&self) -> bool {
        self.drops && self.number < DRAWN_NUMBERS
    }
}

pub(crate) fn parse(text: &str) -> Result<BTreeMap<(u8, u8), Row>, LineError> {
    let mut group = None;
    let mut rows = BTreeMap::new();
    let mut last_line = 1;
    for (line, content) in meaningful_lines(text) {
        last_line = line;
        match group {
            None => group = Some(parse_group(line, content)?),
            Some(_) if content == "end" => group = None,
            Some(group) => {
                let row = parse_row(line, group, content)?;
                let pair = (row.group, row.number);
                if rows.insert(pair, row).is_some() {
                    let [group, number] = [pair.0, pair.1];
                    let message = format!("group {group} number {number} appears twice");
                    return Err(LineError::new(line, message));
                }
            }
        }
    }
    if group.is_some() || rows.is_empty() {
        return Err(LineError::new(last_line, "the last section has no end"));
    }
    Ok(rows)
}

fn parse_group(line: usize, content: &str) -> Result<u8, LineError> {
    let group = parse_number(line, "group", content)?;
    if group >= GROUP_SIZE {
        return Err(LineError::new(line, format!("unknown group {group}")));
    }
    Ok(group)
}

fn parse_row(line: usize, group: u8, content: &str) -> Result<Row, LineError> {
    let mut parts = content.splitn(3, '"');
    let (Some(prefix), Some(_name), Some(columns)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(LineError::new(line, "expected one quoted name"));
    };
    let prefix: Vec<_> = prefix.split_whitespace().collect();
    let [number, width, height, _serial, _option, drop] = prefix.as_slice() else {
        let message = format!("expected {ROW_PREFIX} columns before the name, found {}", prefix.len());
        return Err(LineError::new(line, message));
    };
    let mut row = Row {
        line,
        group,
        number: parse_number(line, "number", number)?,
        size: [
            parse_number(line, "width", width)?,
            parse_number(line, "height", height)?,
        ],
        drops: parse_drop(line, drop)?,
        ..Row::default()
    };
    let columns: Vec<_> = columns.split_whitespace().collect();
    read_columns(&mut row, &columns)?;
    Ok(row)
}

fn parse_drop(line: usize, value: &str) -> Result<bool, LineError> {
    match parse_number::<u8>(line, "drop", value)? {
        0 => Ok(false),
        1 => Ok(true),
        other => Err(LineError::new(line, format!("drop `{other}` is not 0 or 1"))),
    }
}

struct Columns<'a> {
    line: usize,
    values: std::slice::Iter<'a, &'a str>,
}

impl Columns<'_> {
    fn next(&mut self, name: &str) -> Result<u16, LineError> {
        let value = self
            .values
            .next()
            .ok_or_else(|| LineError::new(self.line, format!("missing {name}")))?;
        parse_number(self.line, name, value)
    }

    fn byte(&mut self, name: &str) -> Result<u8, LineError> {
        let value = self.next(name)?;
        u8::try_from(value).map_err(|error| LineError::new(self.line, format!("{name} `{value}`: {error}")))
    }
}

fn expected_columns(group: u8) -> usize {
    match group {
        0..=5 | 12 => 12,
        6 => 9,
        7..=11 | 13 => 10,
        14 => 2,
        _ => 8,
    }
}

fn read_columns(row: &mut Row, columns: &[&str]) -> Result<(), LineError> {
    let expected = expected_columns(row.group);
    if columns.len() != expected {
        let message = format!("expected {expected} columns after the name, found {}", columns.len());
        return Err(LineError::new(row.line, message));
    }
    let mut columns = Columns {
        line: row.line,
        values: columns.iter(),
    };
    match row.group {
        0..=5 => read_weapon(row, &mut columns)?,
        6..=11 => read_armor(row, &mut columns)?,
        12 => read_misc(row, &mut columns)?,
        13 => read_jewellery(row, &mut columns)?,
        // The first column of this group is the price.
        14 => {
            columns.next("value")?;
            row.level = columns.next("level")?;
            row.durability = 1;
            return Ok(());
        }
        _ => read_scroll(row, &mut columns)?,
    }
    for class in &mut row.classes {
        *class = columns.byte("class")?;
    }
    Ok(())
}

fn read_weapon(row: &mut Row, columns: &mut Columns<'_>) -> Result<(), LineError> {
    row.level = columns.next("level")?;
    row.damage = [columns.next("minimum damage")?, columns.next("maximum damage")?];
    // Checked here: a range without a maximum would otherwise read as no weapon at all.
    if row.damage[0] > row.damage[1] {
        let message = format!(
            "group {} number {}: damage {:?} has its minimum above its maximum",
            row.group, row.number, row.damage
        );
        return Err(LineError::new(row.line, message));
    }
    row.attack_speed = columns.next("attack speed")?;
    let durability = columns.next("durability")?;
    // Staffs carry theirs in the magic column; the server adds both.
    let magic = columns.next("magic durability")?;
    row.durability = durability.checked_add(magic).ok_or_else(|| {
        let message = format!("durability {durability} + {magic} does not fit");
        LineError::new(row.line, message)
    })?;
    row.strength = columns.next("strength")?;
    row.agility = columns.next("agility")?;
    Ok(())
}

fn read_armor(row: &mut Row, columns: &mut Columns<'_>) -> Result<(), LineError> {
    row.level = columns.next("level")?;
    // A shield's level doubles as its blocking.
    if row.group == 6 {
        row.blocking = row.level;
    }
    row.defense = columns.next("defense")?;
    // Magic defense, attack speed or walk speed: nothing here reads them yet.
    if row.group != 6 {
        columns.next("bonus")?;
    }
    row.durability = columns.next("durability")?;
    row.strength = columns.next("strength")?;
    row.agility = columns.next("agility")?;
    Ok(())
}

fn read_misc(row: &mut Row, columns: &mut Columns<'_>) -> Result<(), LineError> {
    row.level = columns.next("level")?;
    row.defense = columns.next("defense")?;
    row.durability = columns.next("durability")?;
    row.required_level = columns.next("required level")?;
    row.energy = columns.next("energy")?;
    row.strength = columns.next("strength")?;
    row.agility = columns.next("agility")?;
    // Prices go past a word and are not item data.
    columns.values.next();
    Ok(())
}

fn read_jewellery(row: &mut Row, columns: &mut Columns<'_>) -> Result<(), LineError> {
    row.level = columns.next("level")?;
    row.required_level = row.level;
    row.durability = columns.next("durability")?;
    for element in &mut row.resistance {
        *element = columns.byte("resistance")?;
    }
    Ok(())
}

fn read_scroll(row: &mut Row, columns: &mut Columns<'_>) -> Result<(), LineError> {
    row.level = columns.next("level")?;
    row.required_level = columns.next("required level")?;
    row.energy = columns.next("energy")?;
    columns.values.next();
    Ok(())
}

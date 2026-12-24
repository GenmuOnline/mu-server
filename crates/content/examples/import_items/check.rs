//! Refuses, with the source line, a catalog the world would not load.

use std::collections::BTreeMap;
use std::path::Path;

use content::check_item_catalog;
use game::ClassKey;

use super::source::Row;
use crate::importing::LineError;

pub(crate) fn loadable(items: &str, classes: &[ClassKey], rows: &BTreeMap<(u8, u8), Row>) -> Result<(), LineError> {
    check_item_catalog(Path::new("items.toml"), items, classes).map_err(|error| {
        let Some((line, reason)) = error.location() else {
            return LineError::new(1, error.to_string());
        };
        let Some(row) = row_behind(items, line, rows) else {
            return LineError::new(1, error.to_string());
        };
        let (group, number) = (row.group, row.number);
        LineError::new(row.line, format!("group {group} number {number}: {reason}"))
    })
}

// Every generated record opens with its key and states its identity on the next line.
fn row_behind<'a>(items: &str, line: usize, rows: &'a BTreeMap<(u8, u8), Row>) -> Option<&'a Row> {
    let before: Vec<_> = items.lines().take(line).collect();
    let start = before.iter().rposition(|line| *line == "[[item]]")?;
    let client = items.lines().skip(start).find(|line| line.starts_with("client = "))?;
    let mut numbers = client
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty());
    let pair = (numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?);
    rows.get(&pair)
}

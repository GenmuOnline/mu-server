//! Cuts the reward rates and the module list out of a document, keeping every other byte.

use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::Source;

const DECLARATIONS: [&[&str]; 4] = [
    &["rewards", "experience", "monster_multiplier"],
    &["rewards", "loot", "monsters", "common_chance_multiplier"],
    &["rewards", "loot", "monsters", "zen_amount_multiplier"],
    &["muna", "modules"],
];

/// Tables that only hold rates, innermost first, so that leaving them empty removes them too.
const RATE_TABLES: [&[&str]; 4] = [
    &["rewards", "loot", "monsters"],
    &["rewards", "loot"],
    &["rewards", "experience"],
    &["rewards"],
];

struct Declaration {
    key: usize,
    value: Range<usize>,
    empty_table: bool,
}

/// A document that does not parse is left whole: loading it fails with its own diagnostic.
pub(crate) fn excise(source: &Source) -> String {
    let mut text = source.text.clone();
    while let Some(found) = next_declaration(&text) {
        if text
            .get(found.value.clone())
            .is_some_and(|written| written.starts_with('[') && found.empty_table)
        {
            cut_header(&mut text, found.value.start);
        } else {
            cut_assignment(&mut text, &found);
        }
    }
    let end = text.trim_end().len();
    text.truncate(end);
    text
}

fn next_declaration(text: &str) -> Option<Declaration> {
    let document = DeTable::parse(text).ok()?;
    let table = document.get_ref();
    let rate = DECLARATIONS.iter().find_map(|path| find(table, path));
    let emptied = || {
        RATE_TABLES
            .iter()
            .find_map(|path| find(table, path).filter(|found| found.empty_table))
    };
    rate.or_else(emptied)
}

fn find(table: &DeTable<'_>, path: &[&str]) -> Option<Declaration> {
    let (first, rest) = path.split_first()?;
    let (key, value) = table.iter().find(|(key, _)| key.get_ref() == *first)?;
    if rest.is_empty() {
        return Some(declaration(key.span(), value));
    }
    match value.get_ref() {
        DeValue::Table(inner) => find(inner, rest),
        _ => None,
    }
}

fn declaration(key: Range<usize>, value: &Spanned<DeValue<'_>>) -> Declaration {
    Declaration {
        key: key.start,
        value: value.span(),
        empty_table: matches!(value.get_ref(), DeValue::Table(inner) if inner.is_empty()),
    }
}

/// The header line and the blank lines that only set it apart.
fn cut_header(text: &mut String, header: usize) {
    let start = line_start(text, header);
    let mut end = next_line(text, header);
    while end < text.len()
        && text
            .get(end..next_line(text, end))
            .is_some_and(|line| line.trim().is_empty())
    {
        end = next_line(text, end);
    }
    text.replace_range(start..end, "");
}

/// A whole line when the assignment has one to itself, or only its place inside an inline table.
fn cut_assignment(text: &mut String, found: &Declaration) {
    let before = text.get(..found.key).unwrap_or_default();
    let is_key = |letter: char| letter.is_ascii_alphanumeric() || "_-.\"' \t".contains(letter);
    let start = before.trim_end_matches(is_key).len();
    let previous = text.get(..start).and_then(|kept| kept.chars().next_back());
    let after = text.get(found.value.end..).unwrap_or_default();
    let spaced = after.trim_start_matches([' ', '\t']);
    let (comma, rest) = match spaced.strip_prefix(',') {
        Some(rest) => (true, rest.trim_start_matches([' ', '\t'])),
        None => (false, spaced),
    };
    let alone = matches!(previous, None | Some('\n')) && (rest.is_empty() || rest.starts_with(['#', '\r', '\n']));
    if alone {
        let end = next_line(text, found.value.end);
        text.replace_range(start..end, "");
        return;
    }
    let end = text.len() - rest.len();
    let start = match previous {
        Some(',') if !comma => start - 1,
        _ => start,
    };
    text.replace_range(start..end, "");
}

fn line_start(text: &str, at: usize) -> usize {
    text.get(..at)
        .and_then(|before| before.rfind('\n'))
        .map_or(0, |newline| newline + 1)
}

fn next_line(text: &str, at: usize) -> usize {
    text.get(at..)
        .and_then(|after| after.find('\n'))
        .map_or(text.len(), |newline| at + newline + 1)
}

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

mod import_items {
    pub(crate) mod check;
    pub(crate) mod convert;
    pub(crate) mod defaults;
    pub(crate) mod definition;
    pub(crate) mod source;
}
mod importing;

use import_items::convert::{Report, merge};
use import_items::definition::{Durability, Published};
use import_items::source;
use importing::{LineError, meaningful_lines, parse_number, publish_all, read};

// Keys are permanent and shared by every source, so they cannot come from the names in one of them.
const KEYS: &str = include_str!("import_items/keys.txt");

const USAGE: &str = "usage: import_items item(Kor).txt PUBLISHED_items.toml OUTPUT_DIRECTORY SOURCE_SHA256";

#[derive(Debug)]
struct Conversion {
    items: String,
    differences: Vec<String>,
}

fn main() -> ExitCode {
    match import_items() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn import_items() -> Result<(), String> {
    let arguments: Vec<_> = env::args_os().skip(1).collect();
    let [source, published, output, digest] = arguments.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let [source, published, output] = [source, published, output].map(PathBuf::from);
    let digest = digest.to_str().filter(|digest| is_sha256(digest)).ok_or(USAGE)?;
    let published = fs::read_to_string(&published).map_err(|error| format!("{}: {error}", published.display()))?;
    let found = convert(&read(&source)?, &published, digest).map_err(|error| error.in_file(&source))?;
    for line in &found.differences {
        eprintln!("{line}");
    }
    publish_all(
        &[
            (output.join("items.toml"), found.items),
            (output.join("differences.txt"), lines(&found.differences)),
        ],
        |path| fs::remove_file(path),
    )
}

fn is_sha256(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn lines(found: &[String]) -> String {
    found.iter().map(|line| format!("{line}\n")).collect()
}

fn convert(source: &str, published: &str, digest: &str) -> Result<Conversion, LineError> {
    let rows = source::parse(source)?;
    let published: Published =
        toml::from_str(published).map_err(|error| LineError::new(1, format!("published catalog: {error}")))?;
    let report = merge(&rows, &published, &parse_keys(KEYS)?)?;
    Ok(Conversion {
        items: render(&report, &published.durability, rows.len(), digest),
        differences: report.differences,
    })
}

fn parse_keys(table: &str) -> Result<BTreeMap<(u8, u8), &str>, LineError> {
    let mut keys = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for (line, content) in meaningful_lines(table) {
        let fields: Vec<_> = content.split_whitespace().collect();
        let [group, number, key] = fields.as_slice() else {
            return Err(LineError::new(line, "keys.txt: expected group, number and key"));
        };
        let pair = (
            parse_number(line, "group", group)?,
            parse_number(line, "number", number)?,
        );
        if keys.insert(pair, *key).is_some() {
            let message = format!("keys.txt: group {group} number {number} appears twice");
            return Err(LineError::new(line, message));
        }
        if !seen.insert(*key) {
            return Err(LineError::new(line, format!("keys.txt: key {key} appears twice")));
        }
    }
    Ok(keys)
}

fn render(report: &Report, durability: &Durability, rows: usize, digest: &str) -> String {
    let droppable = report.definitions.iter().filter(|item| item.drops).count();
    let header = format!(
        "# Written by import_items from item(Kor).txt, SHA-256 {digest}: {rows} rows, {} definitions, \
         {droppable} marked Drop, {} skipped above number 31.\n",
        report.definitions.len(),
        report.skipped
    );
    let rules = format!(
        "[durability]\nnormal_bonus = {:?}\nexcellent_bonus = {}\n",
        durability.normal_bonus, durability.excellent_bonus
    );
    let items: Vec<_> = report.definitions.iter().map(|item| item.toml()).collect();
    format!("{header}{rules}\n{}", items.join("\n"))
}

#[cfg(test)]
#[path = "import_items/tests.rs"]
mod tests;

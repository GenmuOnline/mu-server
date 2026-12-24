use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::{self, Display};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod import_items {
    pub(crate) mod check;
    pub(crate) mod convert;
    pub(crate) mod defaults;
    pub(crate) mod definition;
    pub(crate) mod source;
}
mod importing;

use content::{check_item_catalog, class_keys};
use game::ClassKey;
use import_items::check;
use import_items::convert::{Report, merge};
use import_items::definition::{Definition, Durability, Published};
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
    let text = fs::read_to_string(&published).map_err(|error| format!("{}: {error}", published.display()))?;
    let folder = published.parent().unwrap_or(Path::new(""));
    let classes = class_keys(folder).map_err(|error| error.to_string())?;
    let catalog = Catalog {
        path: &published,
        text: &text,
        classes: &classes,
    };
    let found = convert(&read(&source)?, &catalog, digest).map_err(|failure| failure.in_table(&source))?;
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

/// The published catalog a package is laid over, with the classes its items may name.
struct Catalog<'a> {
    path: &'a Path,
    text: &'a str,
    classes: &'a [ClassKey],
}

#[derive(Debug)]
enum Failure {
    Table(LineError),
    Keys(LineError),
    Published(String),
}

impl Failure {
    fn in_table(self, table: &Path) -> String {
        match self {
            Self::Table(error) => error.in_file(table),
            other => other.to_string(),
        }
    }
}

impl Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Table(error) | Self::Keys(error) => Display::fmt(error, formatter),
            Self::Published(message) => formatter.write_str(message),
        }
    }
}

fn is_sha256(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn lines(found: &[String]) -> String {
    found.iter().map(|line| format!("{line}\n")).collect()
}

fn convert(source: &str, published: &Catalog<'_>, digest: &str) -> Result<Conversion, Failure> {
    // The published file is checked first, so that its mistakes are not blamed on the table.
    check_item_catalog(published.path, published.text, published.classes)
        .map_err(|error| Failure::Published(error.to_string()))?;
    let rows = source::parse(source).map_err(Failure::Table)?;
    let before: Published = toml::from_str(published.text)
        .map_err(|error| Failure::Published(format!("{}: {error}", published.path.display())))?;
    refuse_marked_variants(published.path, &before)?;
    let keys = parse_keys(KEYS).map_err(Failure::Keys)?;
    let report = merge(&rows, &before, &keys).map_err(Failure::Table)?;
    let items = render(&report, &before.durability, rows.len(), digest);
    check::loadable(&items, published.classes, &rows).map_err(Failure::Table)?;
    Ok(Conversion {
        items,
        differences: report.differences,
    })
}

// The mark goes on the plain item of a pair, so a fixed level of ours never carries it.
fn refuse_marked_variants(path: &Path, published: &Published) -> Result<(), Failure> {
    let marked = |item: &&Definition| item.drops && item.client.level.is_some_and(|level| level > 0);
    let Some(item) = published.items.iter().find(marked) else {
        return Ok(());
    };
    let message = format!(
        "{}: published item {} is a fixed variant and cannot drop",
        path.display(),
        item.key
    );
    Err(Failure::Published(message))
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

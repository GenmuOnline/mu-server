use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fmt::Display;
use std::fs;
use std::io::{ErrorKind, Write};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};

const ORDINARY_SECTION: &str = "1";
const IMPORTED_MAPS: [u32; 2] = [0, 3];
const SPAWN_COLUMNS: usize = 9;
const SPECIES_COLUMNS: [(&str, Column); 25] = [
    ("level", Column::Word),
    ("life", Column::Positive),
    ("mana", Column::Double),
    ("damage minimum", Column::Double),
    ("damage maximum", Column::Double),
    ("defense", Column::Double),
    ("magic defense", Column::Double),
    ("accuracy", Column::Double),
    ("evasion", Column::Double),
    ("move range", Column::Byte),
    ("attack type", Column::Word),
    ("attack range", Column::Byte),
    ("view range", Column::Byte),
    ("move interval", Column::Positive),
    ("attack interval", Column::Positive),
    ("respawn", Column::Positive),
    ("attribute", Column::Byte),
    ("item rate", Column::Double),
    ("money rate", Column::Double),
    ("max item level", Column::Byte),
    ("skill", Column::Word),
    ("ice resistance", Column::Byte),
    ("poison resistance", Column::Byte),
    ("lightning resistance", Column::Byte),
    ("fire resistance", Column::Byte),
];

fn main() -> ExitCode {
    match import_monsters() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn import_monsters() -> Result<(), String> {
    let paths: Vec<_> = env::args_os().skip(1).map(PathBuf::from).collect();
    let [monsters, spawns, output] = paths.as_slice() else {
        return Err("usage: import_monsters Monster.txt MonsterSetBase.txt OUTPUT_DIRECTORY".to_owned());
    };
    convert(monsters, spawns, output)
}

fn convert(monsters: &Path, spawns: &Path, output: &Path) -> Result<(), String> {
    let spawn_text = read(spawns)?;
    let spawn_rows = parse_spawns(&spawn_text).map_err(|error| error.in_file(spawns))?;
    let wanted: BTreeSet<_> = spawn_rows.iter().map(|spawn| spawn.number).collect();
    let catalog = parse_species(&read(monsters)?, &wanted).map_err(|error| error.in_file(monsters))?;
    let placed = render_spawns(&spawn_rows, &catalog).map_err(|error| error.in_file(spawns))?;
    publish_all(
        &[
            (output.join("monsters.toml"), render_species(&catalog)),
            (output.join("spawns.toml"), placed),
        ],
        |path| fs::remove_file(path),
    )
}

// The names carry stray bytes outside UTF-8, so those are replaced rather than rejected.
fn read(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Debug)]
struct LineError {
    line: usize,
    message: String,
}

impl LineError {
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }

    fn in_file(self, path: &Path) -> String {
        format!("{}:{}: {}", path.display(), self.line, self.message)
    }
}

fn meaningful_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().zip(1..).filter_map(|(line, number)| {
        let content = line.split_once("//").map_or(line, |(before, _)| before).trim();
        (!content.is_empty()).then_some((number, content))
    })
}

struct SpawnRow {
    line: usize,
    number: u16,
    map: u32,
    distance: u8,
    start: [u8; 2],
    end: [u8; 2],
    facing: u8,
    count: NonZeroU16,
}

fn parse_spawns(text: &str) -> Result<Vec<SpawnRow>, LineError> {
    let mut section = None;
    let mut ordinary_seen = false;
    let mut rows = Vec::new();
    let mut last_line = 1;
    for (line, content) in meaningful_lines(text) {
        last_line = line;
        match section {
            None if content == ORDINARY_SECTION && ordinary_seen => {
                return Err(LineError::new(line, "section 1 appears twice"));
            }
            None => {
                ordinary_seen |= content == ORDINARY_SECTION;
                section = Some(content);
            }
            Some(_) if content == "end" => section = None,
            Some(ORDINARY_SECTION) => rows.extend(parse_spawn(line, content)?),
            Some(_) => {}
        }
    }
    if section.is_some() {
        return Err(LineError::new(last_line, "the last section has no end"));
    }
    if rows.is_empty() {
        return Err(LineError::new(last_line, "section 1 has no spawns for maps 0 and 3"));
    }
    Ok(rows)
}

fn parse_spawn(line: usize, content: &str) -> Result<Option<SpawnRow>, LineError> {
    let fields: Vec<_> = content.split_whitespace().collect();
    let [number, map, distance, x1, y1, x2, y2, facing, count] = fields.as_slice() else {
        let message = format!("expected {SPAWN_COLUMNS} columns, found {}", fields.len());
        return Err(LineError::new(line, message));
    };
    let map = parse_number(line, "map", map)?;
    if !IMPORTED_MAPS.contains(&map) {
        return Ok(None);
    }
    Ok(Some(SpawnRow {
        line,
        number: parse_number(line, "monster", number)?,
        map,
        distance: parse_number(line, "distance", distance)?,
        start: [parse_number(line, "start x", x1)?, parse_number(line, "start y", y1)?],
        end: [parse_number(line, "end x", x2)?, parse_number(line, "end y", y2)?],
        facing: parse_facing(line, facing)?,
        count: parse_number(line, "count", count)?,
    }))
}

fn parse_number<T: FromStr>(line: usize, column: &str, value: &str) -> Result<T, LineError>
where
    T::Err: Display,
{
    value
        .parse()
        .map_err(|error| LineError::new(line, format!("{column} `{value}`: {error}")))
}

// -1 and -2 are the two signed values the source stores as the bytes FF and FE.
fn parse_facing(line: usize, value: &str) -> Result<u8, LineError> {
    let facing = match value {
        "-1" => Ok(255),
        "-2" => Ok(254),
        _ => value.parse(),
    };
    facing.map_err(|error| LineError::new(line, format!("facing `{value}`: {error}")))
}

struct Species {
    key: String,
    values: [u32; SPECIES_COLUMNS.len()],
}

// The width and lower bound the server declares for each column.
#[derive(Clone, Copy)]
enum Column {
    Byte,
    Word,
    Double,
    Positive,
}

impl Column {
    fn parse(self, line: usize, name: &str, value: &str) -> Result<u32, LineError> {
        match self {
            Self::Byte => parse_number::<u8>(line, name, value).map(u32::from),
            Self::Word => parse_number::<u16>(line, name, value).map(u32::from),
            Self::Double => parse_number(line, name, value),
            Self::Positive => parse_number::<NonZeroU32>(line, name, value).map(NonZeroU32::get),
        }
    }
}

fn parse_species(text: &str, wanted: &BTreeSet<u16>) -> Result<BTreeMap<u16, Species>, LineError> {
    let mut catalog = BTreeMap::new();
    let mut keys = BTreeSet::new();
    let mut last_line = 1;
    for (line, content) in meaningful_lines(text) {
        last_line = line;
        if content == "end" {
            return Ok(catalog);
        }
        let index = content.split_whitespace().next().unwrap_or_default();
        let index: u32 = parse_number(line, "monster", index)?;
        let Some(number) = u16::try_from(index).ok().filter(|number| wanted.contains(number)) else {
            continue;
        };
        let species = parse_row(line, content)?;
        if !keys.insert(species.key.clone()) {
            return Err(LineError::new(line, format!("key `{}` appears twice", species.key)));
        }
        if catalog.insert(number, species).is_some() {
            return Err(LineError::new(line, format!("monster {number} appears twice")));
        }
    }
    Err(LineError::new(last_line, "the catalog has no end"))
}

fn parse_row(line: usize, content: &str) -> Result<Species, LineError> {
    let mut parts = content.split('"');
    let (Some(prefix), Some(name), Some(columns), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(LineError::new(line, "expected one quoted name"));
    };
    check_prefix(line, prefix)?;
    let values = parse_columns(line, columns)?;
    let [_, _, _, minimum, maximum, ..] = values;
    if minimum > maximum {
        return Err(LineError::new(line, "damage minimum exceeds maximum"));
    }
    let key = key_of(name);
    if key.is_empty() {
        return Err(LineError::new(line, "the name has no ASCII letters or digits"));
    }
    Ok(Species { key, values })
}

// Rate is not exported, but without it the row is not the one the source defines.
fn check_prefix(line: usize, prefix: &str) -> Result<(), LineError> {
    let fields: Vec<_> = prefix.split_whitespace().collect();
    let [_number, rate] = fields.as_slice() else {
        return Err(LineError::new(line, "expected monster number and Rate before the name"));
    };
    parse_number::<u32>(line, "Rate", rate).map(drop)
}

fn parse_columns(line: usize, columns: &str) -> Result<[u32; SPECIES_COLUMNS.len()], LineError> {
    let fields: Vec<_> = columns.split_whitespace().collect();
    if fields.len() != SPECIES_COLUMNS.len() {
        let message = format!(
            "expected {} columns after the name, found {}",
            SPECIES_COLUMNS.len(),
            fields.len()
        );
        return Err(LineError::new(line, message));
    }
    let mut values = [0; SPECIES_COLUMNS.len()];
    for ((slot, field), (name, column)) in values.iter_mut().zip(fields).zip(SPECIES_COLUMNS) {
        *slot = column.parse(line, name, field)?;
    }
    Ok(values)
}

fn key_of(name: &str) -> String {
    let ascii: String = name.chars().filter(char::is_ascii).collect();
    let words: Vec<_> = ascii
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.join("_").to_ascii_lowercase()
}

fn render_species(catalog: &BTreeMap<u16, Species>) -> String {
    let tables: Vec<_> = catalog
        .iter()
        .map(|(number, species)| render_one(*number, species))
        .collect();
    tables.join("\n")
}

fn render_one(number: u16, species: &Species) -> String {
    let key = &species.key;
    let [
        level,
        life,
        _mana,
        minimum,
        maximum,
        defense,
        magic_defense,
        accuracy,
        evasion,
        move_range,
        attack_type,
        attack_range,
        view_range,
        move_time,
        attack_time,
        respawn,
        attribute,
        item_rate,
        money_rate,
        max_item_level,
        skill,
        ice,
        poison,
        lightning,
        fire,
    ] = species.values;
    format!(
        "[[monster]]\nkey = \"{key}\"\nnumber = {number}\nattribute = {attribute}\nlevel = {level}\n\
         life = {life}\ndamage = [{minimum}, {maximum}]\ndefense = {defense}\n\
         magic_defense = {magic_defense}\naccuracy = {accuracy}\nevasion = {evasion}\n\
         move_range = {move_range}\nattack_type = {attack_type}\nattack_range = {attack_range}\n\
         view_range = {view_range}\nmove_milliseconds = {move_time}\nattack_milliseconds = {attack_time}\n\
         respawn_seconds = {respawn}\nitem_rate = {item_rate}\nmoney_rate = {money_rate}\n\
         max_item_level = {max_item_level}\nskill = {skill}\n\
         resistances = [{ice}, {poison}, {lightning}, {fire}]\n"
    )
}

fn render_spawns(rows: &[SpawnRow], catalog: &BTreeMap<u16, Species>) -> Result<String, LineError> {
    let tables = rows
        .iter()
        .map(|row| render_spawn(row, catalog))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(tables.join("\n"))
}

fn render_spawn(row: &SpawnRow, catalog: &BTreeMap<u16, Species>) -> Result<String, LineError> {
    let species = catalog
        .get(&row.number)
        .ok_or_else(|| LineError::new(row.line, format!("unknown monster {}", row.number)))?;
    let [start_x, start_y] = row.start;
    let [end_x, end_y] = row.end;
    Ok(format!(
        "[[spawn]]\nmonster = \"{}\"\nmap = {}\ndistance = {}\nstart = [{start_x}, {start_y}]\n\
         end = [{end_x}, {end_y}]\nfacing = {}\ncount = {}\n",
        species.key, row.map, row.distance, row.facing, row.count
    ))
}

// A cleanup error must not roll back just one of two completed links.
fn publish_all(
    files: &[(PathBuf, String)],
    mut remove_temp: impl FnMut(&Path) -> std::io::Result<()>,
) -> Result<(), String> {
    let mut temporary = Vec::new();
    let mut result = publish_outputs(files, &mut temporary);
    for path in temporary {
        if let Err(error) = remove_temp(&path) {
            let message = format!("{}: could not remove temporary file: {error}", path.display());
            result = Err(match result {
                Ok(()) => message,
                Err(previous) => format!("{previous}\n{message}"),
            });
        }
    }
    result
}

fn publish_outputs(files: &[(PathBuf, String)], temporary: &mut Vec<PathBuf>) -> Result<(), String> {
    for (index, (path, contents)) in files.iter().enumerate() {
        let Err(mut error) = write_new(path, contents, temporary) else {
            continue;
        };
        for (published, _) in &files[..index] {
            if let Err(removal) = fs::remove_file(published) {
                error.push_str(&format!("\n{}: could not remove: {removal}", published.display()));
            }
        }
        return Err(error);
    }
    Ok(())
}

fn write_new(output: &Path, contents: &str, temporary: &mut Vec<PathBuf>) -> Result<(), String> {
    let (mut file, path) = create_temporary(output)?;
    let written = file.write_all(contents.as_bytes());
    drop(file);

    // A hard link publishes the complete file and fails if the output already exists.
    let result = written.and_then(|()| fs::hard_link(&path, output));
    temporary.push(path);
    result.map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => format!("{}: output already exists", output.display()),
        _ => format!("{}: {error}", output.display()),
    })
}

fn create_temporary(output: &Path) -> Result<(fs::File, PathBuf), String> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let directory = output.parent().unwrap_or_else(|| Path::new("."));
    loop {
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!(".mu-import-monsters-{}-{number}.part", std::process::id());
        let path = directory.join(name);
        match fs::File::create_new(&path) {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{}: could not create temporary file: {error}", path.display())),
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;

#[cfg(test)]
#[path = "import_monsters/tests.rs"]
mod tests;

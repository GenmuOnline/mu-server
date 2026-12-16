//! Reads the protocol profiles of `protocols/` and writes the Rust, the tests and the pages made from them.

mod check;
mod encode;
mod error;
mod model;
mod names;
mod pages;
mod rust;
mod tests_out;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use error::Problem;

use check::{Loaded, check_message, check_unique};
use model::{Message, Profile};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Write,
    Check,
}

/// Every file the profiles make, by path from the root.
type Outputs = BTreeMap<PathBuf, String>;

/// Writes what the files say, or in `Check` mode only says which files would change.
pub fn run(root: &Path, mode: Mode) -> Result<Vec<PathBuf>, Problem> {
    let outputs = generate(root)?;
    let stale = stale_files(root, &outputs)?;
    let mut changed: Vec<PathBuf> = outputs
        .iter()
        .filter(|(path, text)| fs::read_to_string(root.join(path)).ok().as_deref() != Some(text.as_str()))
        .map(|(path, _)| path.clone())
        .collect();
    changed.extend(stale.iter().cloned());
    if mode == Mode::Write {
        apply(root, &outputs, &changed, &stale)?;
    }
    Ok(changed)
}

fn apply(root: &Path, outputs: &Outputs, changed: &[PathBuf], stale: &[PathBuf]) -> Result<(), Problem> {
    for path in stale {
        let full = root.join(path);
        fs::remove_file(&full).map_err(|error| io_problem(&full, &error))?;
    }
    for path in changed.iter().filter(|path| !stale.contains(path)) {
        let full = root.join(path);
        if let Some(folder) = full.parent() {
            fs::create_dir_all(folder).map_err(|error| io_problem(folder, &error))?;
        }
        let text = outputs.get(path).map_or("", String::as_str);
        fs::write(&full, text).map_err(|error| io_problem(&full, &error))?;
    }
    Ok(())
}

fn io_problem(path: &Path, error: &std::io::Error) -> Problem {
    Problem::new(&path.display().to_string(), error.to_string())
}

fn generate(root: &Path) -> Result<Outputs, Problem> {
    let mut outputs = Outputs::new();
    for folder in profile_folders(root)? {
        let profile = read_profile(root, &folder)?;
        let mut types = Vec::new();
        for name in &profile.types {
            let messages = load_type(root, &folder, name)?;
            outputs.extend(type_outputs(root, &profile, name, &messages)?);
            types.push((name.clone(), messages));
        }
        let constants = format!("crates/protocol/src/profiles/{}/profile.rs", profile.module);
        outputs.insert(PathBuf::from(constants), format_rust(root, &rust::profile(&profile))?);
        let index = PathBuf::from(format!("docs/protocols/{}/README.md", profile.profile));
        outputs.insert(index, pages::index_page(&profile, &types));
    }
    Ok(outputs)
}

fn profile_folders(root: &Path) -> Result<Vec<PathBuf>, Problem> {
    let base = root.join("protocols");
    let entries = fs::read_dir(&base).map_err(|error| io_problem(&base, &error))?;
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join("profile.toml").is_file())
        .collect();
    folders.sort();
    Ok(folders)
}

fn read_profile(root: &Path, folder: &Path) -> Result<Profile, Problem> {
    parse::<Profile>(root, &folder.join("profile.toml"))
}

fn parse<T: serde::de::DeserializeOwned>(root: &Path, path: &Path) -> Result<T, Problem> {
    let name = relative(root, path);
    let text = fs::read_to_string(path).map_err(|error| io_problem(path, &error))?;
    toml::from_str(&text).map_err(|error| Problem::new(&name, error.to_string()))
}

fn load_type(root: &Path, folder: &Path, name: &str) -> Result<Vec<Loaded>, Problem> {
    let directory = folder.join(name);
    let entries = fs::read_dir(&directory).map_err(|error| io_problem(&directory, &error))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "toml"))
        .collect();
    files.sort();
    let mut loaded = Vec::new();
    for path in files {
        let message: Message = parse(root, &path)?;
        let file = relative(root, &path);
        check_message(&file, &message)?;
        check_examples(root, &file, &message)?;
        loaded.push(Loaded { file, message });
    }
    check_unique(&loaded)?;
    Ok(loaded)
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).display().to_string()
}

fn check_examples(root: &Path, file: &str, message: &Message) -> Result<(), Problem> {
    for (index, example) in message.example.iter().enumerate() {
        let number = index + 1;
        let fail = |text: String| Problem::new(file, format!("example {number}: {text}"));
        let claimed = encode::bytes_of_example(message, &example.bytes).map_err(fail)?;
        if !message.manual {
            let encoded = encode::encode(message, &example.value).map_err(fail)?;
            if let Some(difference) = encode::first_difference(&encoded, &claimed) {
                return Err(fail(format!("the bytes do not match the value at {difference}")));
            }
        }
        tests_out::expression(message, &example.value).map_err(fail)?;
        let written = encode::parse_hex(&example.bytes).map_err(fail)?;
        check_source(root, &example.source, &written).map_err(fail)?;
    }
    Ok(())
}

fn check_source(root: &Path, source: &str, claimed: &[u8]) -> Result<(), String> {
    if !source.ends_with(".hex") {
        return Ok(());
    }
    let text = fs::read_to_string(root.join(source)).map_err(|error| format!("cannot read {source}: {error}"))?;
    if encode::parse_hex(&text)? == claimed {
        Ok(())
    } else {
        Err(format!("the bytes differ from those of {source}"))
    }
}

fn type_outputs(root: &Path, profile: &Profile, name: &str, messages: &[Loaded]) -> Result<Outputs, Problem> {
    let mut outputs = Outputs::new();
    let code = rust::module(messages);
    let tests = tests_out::module(&profile.module, name, messages);
    let source_path = format!("crates/protocol/src/profiles/{}/{name}.rs", profile.module);
    let tests_path = format!("crates/protocol/tests/{}_{name}.rs", profile.module);
    outputs.insert(PathBuf::from(source_path), format_rust(root, &code)?);
    outputs.insert(PathBuf::from(tests_path), format_rust(root, &tests)?);
    for item in messages {
        let page = format!(
            "docs/protocols/{}/{name}/{}",
            profile.profile,
            pages::file_name(&item.message)
        );
        outputs.insert(PathBuf::from(page), pages::message_page(&item.file, &item.message));
    }
    Ok(outputs)
}

/// The same `rustfmt` and settings as the rest of the repository.
fn format_rust(root: &Path, code: &str) -> Result<String, Problem> {
    let fail = |text: String| Problem::new("rustfmt", text);
    let mut child = Command::new("rustfmt")
        .args(["--edition", "2024", "--emit", "stdout"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| fail(format!("cannot run rustfmt: {error}")))?;
    let mut stdin = child.stdin.take().ok_or_else(|| fail("no stdin".to_owned()))?;
    let input = code.to_owned();
    let writer = std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    let output = child.wait_with_output().map_err(|error| fail(error.to_string()))?;
    let _ = writer.join();
    if !output.status.success() {
        return Err(fail(String::from_utf8_lossy(&output.stderr).into_owned()));
    }
    String::from_utf8(output.stdout).map_err(|error| fail(error.to_string()))
}

/// Pages of a profile that no message makes any more.
fn stale_files(root: &Path, outputs: &Outputs) -> Result<Vec<PathBuf>, Problem> {
    let mut stale = Vec::new();
    for folder in profile_folders(root)? {
        let name = read_profile(root, &folder)?.profile;
        let base = PathBuf::from(format!("docs/protocols/{name}"));
        collect_pages(root, &base, outputs, &mut stale);
    }
    Ok(stale)
}

fn collect_pages(root: &Path, directory: &Path, outputs: &Outputs, stale: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(root.join(directory)) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let path = directory.join(entry.file_name());
        if entry.path().is_dir() {
            collect_pages(root, &path, outputs, stale);
        } else if !outputs.contains_key(&path) {
            stale.push(path);
        }
    }
}

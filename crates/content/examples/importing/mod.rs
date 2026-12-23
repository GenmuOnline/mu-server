//! What the importers share: reading a source file, naming a bad line and publishing the output.

use std::fmt::{self, Display};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicUsize, Ordering};

// The names carry stray bytes outside UTF-8, so those are replaced rather than rejected.
pub(crate) fn read(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Debug)]
pub(crate) struct LineError {
    line: usize,
    message: String,
}

impl LineError {
    pub(crate) fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }

    pub(crate) fn in_file(self, path: &Path) -> String {
        format!("{}:{}: {}", path.display(), self.line, self.message)
    }
}

impl Display for LineError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.message)
    }
}

pub(crate) fn meaningful_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().zip(1..).filter_map(|(line, number)| {
        let content = line.split_once("//").map_or(line, |(before, _)| before).trim();
        (!content.is_empty()).then_some((number, content))
    })
}

pub(crate) fn parse_number<T: FromStr>(line: usize, column: &str, value: &str) -> Result<T, LineError>
where
    T::Err: Display,
{
    value
        .parse()
        .map_err(|error| LineError::new(line, format!("{column} `{value}`: {error}")))
}

// A cleanup error must not roll back just one of two completed links.
pub(crate) fn publish_all(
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
        let name = format!(".mu-import-{}-{number}.part", std::process::id());
        let path = directory.join(name);
        match fs::File::create_new(&path) {
            Ok(file) => return Ok((file, path)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(format!("{}: could not create temporary file: {error}", path.display())),
        }
    }
}

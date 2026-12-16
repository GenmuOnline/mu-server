use std::io::IsTerminal;
use std::path::{Path, PathBuf};

use tracing::Level;
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::{SubscriberInitExt, TryInitError};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSettings {
    pub level: Level,
    /// Where to keep one file a day, besides the console.
    pub directory: Option<PathBuf>,
    /// 0 keeps them all.
    pub files_kept: usize,
}

/// Dropping it writes what the file still has waiting, so it lives as long as the program.
#[must_use = "the log file stops when this is dropped"]
pub struct LogGuard {
    _file: Option<WorkerGuard>,
}

#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("cannot create the log folder {}: {source}", directory.display())]
    Directory { directory: PathBuf, source: std::io::Error },
    #[error("cannot write the log in {}: {source}", directory.display())]
    File { directory: PathBuf, source: InitError },
    #[error("the log was already started: {0}")]
    AlreadyStarted(#[from] TryInitError),
}

/// Sends the events to the console and, if there is a directory, to a JSON file a day named after `program`.
pub fn start_logging(program: &str, settings: &LogSettings) -> Result<LogGuard, LogError> {
    let (file_layer, file_guard) = match &settings.directory {
        Some(directory) => {
            let (writer, guard) = file_writer(program, directory, settings.files_kept)?;
            (Some(fmt::layer().json().with_writer(writer)), Some(guard))
        }
        None => (None, None),
    };
    let console = fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal());
    tracing_subscriber::registry()
        .with(LevelFilter::from_level(settings.level))
        .with(console)
        .with(file_layer)
        .try_init()?;
    Ok(LogGuard { _file: file_guard })
}

fn file_writer(program: &str, directory: &Path, files_kept: usize) -> Result<(NonBlocking, WorkerGuard), LogError> {
    // The appender looks for old files to remove before it creates the folder, and complains if there is none.
    std::fs::create_dir_all(directory).map_err(|source| LogError::Directory {
        directory: directory.to_owned(),
        source,
    })?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(program)
        .filename_suffix("jsonl")
        .max_log_files(files_kept)
        .build(directory)
        .map_err(|source| LogError::File {
            directory: directory.to_owned(),
            source,
        })?;
    Ok(tracing_appender::non_blocking(appender))
}

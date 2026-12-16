use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use tracing::Level;
use tracing_appender::non_blocking::{ErrorCounter, NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::fmt;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::{SubscriberInitExt, TryInitError};

use crate::console::{LogSink, colors_wanted};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSettings {
    pub level: Level,
    /// Where to keep one file a day, besides the console.
    pub directory: Option<PathBuf>,
    /// 0 keeps them all.
    pub files_kept: usize,
    /// How many lines may wait for the file; the next ones are lost and counted.
    pub waiting_lines: NonZeroUsize,
}

/// Dropping it writes what the file still has waiting, so it lives as long as the program.
#[must_use = "the log file stops when this is dropped"]
pub struct LogGuard {
    _file: Option<WorkerGuard>,
    lost: Option<ErrorCounter>,
    console: LogSink,
}

impl LogGuard {
    pub fn lost_lines(&self) -> usize {
        self.lost.as_ref().map_or(0, ErrorCounter::dropped_lines) + self.console.dropped()
    }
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

/// Sends the events to the console (the error output, above the prompt if there is one) and, if there is a directory, to a JSON file a day named after `program`.
pub fn start_logging(program: &str, settings: &LogSettings, console: &LogSink) -> Result<LogGuard, LogError> {
    let (file_layer, guard) = match &settings.directory {
        Some(directory) => {
            let (writer, file) = file_writer(program, directory, settings)?;
            let lost = writer.error_counter();
            let guard = LogGuard {
                _file: Some(file),
                lost: Some(lost),
                console: console.clone(),
            };
            (Some(fmt::layer().json().with_writer(writer)), guard)
        }
        None => (
            None,
            LogGuard {
                _file: None,
                lost: None,
                console: console.clone(),
            },
        ),
    };
    let console = fmt::layer().with_writer(console.writer()).with_ansi(colors_wanted());
    tracing_subscriber::registry()
        .with(LevelFilter::from_level(settings.level))
        .with(console)
        .with(file_layer)
        .try_init()?;
    Ok(guard)
}

fn file_writer(
    program: &str,
    directory: &Path,
    settings: &LogSettings,
) -> Result<(NonBlocking, WorkerGuard), LogError> {
    // The appender looks for old files to remove before it creates the folder, and complains if there is none.
    std::fs::create_dir_all(directory).map_err(|source| LogError::Directory {
        directory: directory.to_owned(),
        source,
    })?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(program)
        .filename_suffix("jsonl")
        .max_log_files(settings.files_kept)
        .build(directory)
        .map_err(|source| LogError::File {
            directory: directory.to_owned(),
            source,
        })?;
    let writer = NonBlockingBuilder::default().buffered_lines_limit(settings.waiting_lines.get());
    Ok(writer.finish(appender))
}

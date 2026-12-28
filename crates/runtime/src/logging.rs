use std::collections::BTreeMap;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use tracing::level_filters::LevelFilter;
use tracing_appender::non_blocking::{ErrorCounter, NonBlocking, NonBlockingBuilder, WorkerGuard};
use tracing_appender::rolling::{InitError, RollingFileAppender, Rotation};
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt;
use tracing_subscriber::fmt::writer::BoxMakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::{SubscriberInitExt, TryInitError};

use crate::console::{LogSink, colors_wanted};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSettings {
    pub level: LevelFilter,
    pub targets: BTreeMap<String, LevelFilter>,
    /// Where to keep one file a day, besides the console.
    pub directory: Option<PathBuf>,
    /// 0 keeps them all.
    pub files_kept: usize,
    /// How many lines may wait for the file; the next ones are lost and counted.
    pub waiting_lines: NonZeroUsize,
}

/// Keep the background writers alive until shutdown.
#[must_use = "background logging stops when this is dropped"]
pub struct LogGuard {
    writers: Vec<(WorkerGuard, ErrorCounter)>,
    console: LogSink,
}

impl LogGuard {
    pub fn lost_lines(&self) -> usize {
        self.writers.iter().map(|(_, lost)| lost.dropped_lines()).sum::<usize>() + self.console.dropped()
    }

    fn background(&mut self, (writer, guard): (NonBlocking, WorkerGuard)) -> NonBlocking {
        self.writers.push((guard, writer.error_counter()));
        writer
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
    let mut guard = LogGuard {
        writers: Vec::new(),
        console: console.clone(),
    };
    let file_layer = match &settings.directory {
        Some(directory) => {
            let writer = guard.background(file_writer(program, directory, settings)?);
            Some(fmt::layer().json().with_writer(writer))
        }
        None => None,
    };
    let writer = if console.has_editor() {
        BoxMakeWriter::new(console.writer())
    } else {
        let stderr = NonBlockingBuilder::default()
            .buffered_lines_limit(settings.waiting_lines.get())
            .finish(std::io::stderr());
        BoxMakeWriter::new(guard.background(stderr))
    };
    let console = fmt::layer().with_writer(writer).with_ansi(colors_wanted());
    let levels = Targets::new()
        .with_default(settings.level)
        .with_target("audit", LevelFilter::INFO)
        .with_targets(settings.targets.clone());
    tracing_subscriber::registry()
        .with(levels)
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

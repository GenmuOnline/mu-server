use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{Labels, Settings};

pub(super) struct Capture {
    pub(super) path: PathBuf,
    pub(super) started: Instant,
    duration: Duration,
    shared: Arc<WriterState>,
}

struct WriterState {
    progress: Mutex<Progress>,
    closed: tokio::sync::Notify,
}

struct Progress {
    sender: Option<SyncSender<String>>,
    bytes: usize,
    max_bytes: usize,
    lost: u64,
    reason: Option<&'static str>,
    finished: bool,
}

impl Progress {
    fn stop(&mut self, reason: &'static str) {
        self.sender.take();
        self.reason.get_or_insert(reason);
    }
}

impl Capture {
    pub(super) fn start(settings: &Settings, labels: &Labels) -> io::Result<Arc<Self>> {
        let header = labels.header();
        if header.len() > settings.max_bytes.get() {
            return Err(io::Error::other(
                "protocol_trace.max_bytes is smaller than the file header",
            ));
        }
        fs::create_dir_all(&settings.directory)?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = settings
            .directory
            .join(format!("mu-world-trace-{timestamp}-{}.tsv", std::process::id()));
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path)?;
        file.write_all(header.as_bytes())?;
        let (sender, receiver) = mpsc::sync_channel(settings.waiting_lines.get());
        let duration = Duration::from_secs(u64::from(settings.seconds.get()));
        let capture = Arc::new(Self {
            path,
            started: Instant::now(),
            duration,
            shared: Arc::new(WriterState {
                progress: Mutex::new(Progress {
                    sender: Some(sender),
                    bytes: header.len(),
                    max_bytes: settings.max_bytes.get(),
                    lost: 0,
                    reason: None,
                    finished: false,
                }),
                closed: tokio::sync::Notify::new(),
            }),
        });
        let progress = Arc::clone(&capture.shared);
        let started = capture.started;
        std::thread::Builder::new()
            .name("protocol-trace".into())
            .spawn(move || write_rows(file, receiver, &progress, started, duration))?;
        Ok(capture)
    }

    pub(super) fn record(&self, line: String) {
        let mut progress = self.shared.progress.lock().unwrap_or_else(PoisonError::into_inner);
        if self.started.elapsed() >= self.duration {
            progress.stop("time limit reached");
            return;
        }
        let Some(sender) = &progress.sender else {
            return;
        };
        let bytes = progress.bytes.saturating_add(line.len());
        if bytes > progress.max_bytes {
            progress.lost = progress.lost.saturating_add(1);
            progress.stop("size limit reached");
        } else if sender.try_send(line).is_ok() {
            progress.bytes = bytes;
        } else {
            progress.lost = progress.lost.saturating_add(1);
        }
    }

    pub(super) fn stop(&self, reason: &'static str) {
        self.shared
            .progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .stop(reason);
    }

    pub(super) fn running(&self) -> bool {
        self.shared
            .progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .sender
            .is_some()
    }

    pub(super) fn finished(&self) -> bool {
        self.shared
            .progress
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .finished
    }

    pub(super) async fn wait(&self) {
        if !self.finished() {
            self.shared.closed.notified().await;
        }
    }

    pub(super) fn status(&self) -> String {
        let progress = self.shared.progress.lock().unwrap_or_else(PoisonError::into_inner);
        let status = match (progress.reason, progress.finished) {
            (None, _) => "recording".to_owned(),
            (Some(reason), false) => format!("finishing ({reason})"),
            (Some(reason), true) => format!("closed ({reason})"),
        };
        format!(
            "protocol trace {status}; {} bytes queued, {} lines lost; {}",
            progress.bytes,
            progress.lost,
            content::diagnostic_path(&self.path)
        )
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop("trace released");
    }
}

fn write_rows(mut file: File, receiver: Receiver<String>, state: &WriterState, started: Instant, duration: Duration) {
    let result = receive_rows(&mut file, &receiver, started, duration);
    let reason = if result.is_ok() {
        "time limit reached"
    } else {
        "write failed"
    };
    state
        .progress
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .stop(reason);
    let drained = result.and_then(|()| {
        for row in receiver.try_iter() {
            file.write_all(row.as_bytes())?;
        }
        file.flush()
    });
    let mut progress = state.progress.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = drained {
        tracing::warn!(%error, "protocol trace incomplete");
        progress.reason = Some("write failed");
    }
    progress.finished = true;
    state.closed.notify_one();
}

fn receive_rows(file: &mut File, receiver: &Receiver<String>, started: Instant, duration: Duration) -> io::Result<()> {
    loop {
        let remaining = duration.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Ok(());
        }
        let Ok(row) = receiver.recv_timeout(remaining) else {
            return Ok(());
        };
        file.write_all(row.as_bytes())?;
    }
}

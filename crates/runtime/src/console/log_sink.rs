use std::collections::VecDeque;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use reedline::ExternalOutput;
use tracing_subscriber::fmt::MakeWriter;

#[cfg(feature = "screen")]
use crate::screen::RecentLogs;

/// Where the log lines for the console go: above the prompt while there is one, the error output otherwise.
#[derive(Debug, Clone)]
pub struct LogSink {
    queue: Option<Arc<Queue>>,
}

#[derive(Debug)]
struct Queue {
    lines: Mutex<VecDeque<String>>,
    #[cfg(feature = "screen")]
    recent: Mutex<RecentLogs>,
    capacity: usize,
    dropped: AtomicUsize,
    open: AtomicBool,
}

impl LogSink {
    pub(super) fn standard() -> Self {
        Self { queue: None }
    }

    pub(super) fn waiting(capacity: usize) -> Self {
        let queue = Queue {
            lines: Mutex::default(),
            #[cfg(feature = "screen")]
            recent: Mutex::new(RecentLogs::new(0)),
            capacity,
            dropped: AtomicUsize::new(0),
            open: AtomicBool::new(true),
        };
        Self {
            queue: Some(Arc::new(queue)),
        }
    }

    /// Never blocks: a log line must not slow down a player. What does not fit is counted.
    pub fn line(&self, text: String) {
        match &self.queue {
            Some(queue) if queue.open.load(Ordering::Acquire) => queue.push(text),
            _ => eprintln!("{text}"),
        }
    }

    pub fn dropped(&self) -> usize {
        self.queue
            .as_ref()
            .map_or(0, |queue| queue.dropped.load(Ordering::Relaxed))
    }

    pub(crate) fn has_editor(&self) -> bool {
        self.queue.is_some()
    }

    pub fn writer(&self) -> LogWriter {
        LogWriter(self.clone())
    }

    /// For the editor, which prints them above the prompt while it waits for a key.
    pub(super) fn for_the_editor(&self) -> Option<EditorOutput> {
        self.queue.as_ref().map(|queue| EditorOutput(Arc::clone(queue)))
    }

    /// After this the lines go to the error output; what was waiting is returned to be printed.
    pub(super) fn close(&self) -> Vec<String> {
        let Some(queue) = &self.queue else {
            return Vec::new();
        };
        queue.open.store(false, Ordering::Release);
        queue.take()
    }

    pub(crate) fn take(&self) -> Vec<String> {
        self.queue.as_ref().map(|queue| queue.take()).unwrap_or_default()
    }

    #[cfg(feature = "screen")]
    pub(super) fn keep_recent(&self) {
        if let Some(queue) = &self.queue {
            *queue.recent.lock().unwrap_or_else(PoisonError::into_inner) = RecentLogs::new(queue.capacity);
        }
    }

    #[cfg(feature = "screen")]
    pub(crate) fn capacity(&self) -> usize {
        self.queue.as_ref().map_or(0, |queue| queue.capacity)
    }

    #[cfg(feature = "screen")]
    pub(crate) fn recent(&self) -> Option<std::sync::MutexGuard<'_, RecentLogs>> {
        let queue = self.queue.as_ref()?;
        Some(queue.recent.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Queue {
    fn push(&self, text: String) {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() < self.capacity {
            lines.push_back(text);
        } else {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn take(&self) -> Vec<String> {
        let drained: Vec<_> = self
            .lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain(..)
            .collect();
        #[cfg(feature = "screen")]
        self.recent
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .extend(drained.iter().cloned());
        drained
    }
}

pub(super) struct EditorOutput(Arc<Queue>);

impl ExternalOutput for EditorOutput {
    fn drain(&mut self) -> io::Result<Vec<String>> {
        Ok(self.0.take())
    }
}

pub struct LogWriter(LogSink);

pub struct LogLine {
    sink: LogSink,
    text: Vec<u8>,
}

impl<'a> MakeWriter<'a> for LogWriter {
    type Writer = LogLine;

    fn make_writer(&'a self) -> Self::Writer {
        LogLine {
            sink: self.0.clone(),
            text: Vec::new(),
        }
    }
}

impl Write for LogLine {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for LogLine {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.text);
        self.sink.line(text.trim_end_matches('\n').to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn written(sink: &LogSink, text: &str) {
        let writer = sink.writer();
        let mut line = writer.make_writer();
        line.write_all(text.as_bytes()).expect("a buffer accepts it");
    }

    #[test]
    fn a_log_line_waits_for_the_prompt_without_its_newline() {
        let sink = LogSink::waiting(4);
        written(&sink, "INFO listening\n");
        assert_eq!(sink.take(), ["INFO listening"]);
    }

    #[test]
    fn a_full_queue_drops_the_new_lines_and_counts_them() {
        let sink = LogSink::waiting(2);
        for number in 0..5 {
            sink.line(format!("line {number}"));
        }
        assert_eq!(
            (sink.take(), sink.dropped()),
            (vec!["line 0".into(), "line 1".into()], 3)
        );
    }

    #[test]
    fn closing_hands_back_what_waited_and_stops_queueing() {
        let sink = LogSink::waiting(4);
        sink.line("stopping".into());
        assert_eq!(sink.close(), ["stopping"]);
        sink.line("stopped".into());
        assert_eq!(sink.take(), Vec::<String>::new());
    }
}

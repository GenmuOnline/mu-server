//! What the operator types and what the program answers: an editor with history and Tab on a terminal, plain lines otherwise.

mod commands;
mod editing;
mod lines;
mod log_sink;
mod terminal;

use std::num::NonZeroUsize;
use std::path::PathBuf;

use tokio::io::{AsyncBufRead, BufReader};
use tokio::sync::mpsc;

pub use commands::{CommandSpec, help_text};
pub use lines::read_console;
pub use log_sink::LogSink;
pub(crate) use terminal::colors_wanted;

const LINES_WAITING: usize = 16;

/// What the program says to the operator for a line; `None` when the command prints nothing.
pub type Reply = Option<String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSettings {
    /// False keeps the plain lines even on a terminal.
    pub interactive: bool,
    /// Where the editor keeps what was typed; without it the history ends with the program.
    pub history_file: Option<PathBuf>,
    pub history_lines: NonZeroUsize,
    /// How many log lines may wait for the prompt; the next ones are lost and counted.
    pub waiting_lines: NonZeroUsize,
}

pub struct Console {
    logs: LogSink,
    input: Input,
}

enum Input {
    Terminal(Box<terminal::Terminal>),
    Reader(Box<dyn AsyncBufRead + Unpin + Send>),
}

impl Console {
    /// The editor when the program runs in a terminal; lines from the standard input when it is a service or a container.
    pub fn standard(commands: &'static [CommandSpec], program: &str, settings: &ConsoleSettings) -> Self {
        if !terminal::available(settings) {
            return Self::reader(BufReader::new(tokio::io::stdin()));
        }
        let logs = LogSink::waiting(settings.waiting_lines.get());
        let terminal = terminal::Terminal::new(commands, program, settings, &logs);
        Self {
            logs,
            input: Input::Terminal(Box::new(terminal)),
        }
    }

    pub fn reader(input: impl AsyncBufRead + Unpin + Send + 'static) -> Self {
        Self {
            logs: LogSink::standard(),
            input: Input::Reader(Box::new(input)),
        }
    }

    pub fn log_sink(&self) -> LogSink {
        self.logs.clone()
    }

    /// Starts reading. Call it once nothing can fail to start, so the terminal is never left waiting for a key.
    pub fn start(self) -> Lines {
        let (sender, received) = mpsc::channel(LINES_WAITING);
        let editing = match self.input {
            Input::Terminal(terminal) => Some(terminal.start(sender)),
            Input::Reader(input) => {
                tokio::spawn(read_console(input, sender));
                None
            }
        };
        Lines {
            received: Some(received),
            editing,
        }
    }
}

pub struct Lines {
    received: Option<mpsc::Receiver<String>>,
    editing: Option<terminal::Editing>,
}

impl Lines {
    /// Waits forever once the console is gone, so that only a signal ends the program.
    pub async fn next(&mut self) -> String {
        if let Some(line) = self.receive().await {
            return line;
        }
        self.received = None;
        std::future::pending().await
    }

    /// The only place that prints an answer, so it never lands in the middle of what is being typed.
    pub fn answer(&self, reply: Reply) {
        match &self.editing {
            Some(editing) => editing.answer(reply),
            None => {
                if let Some(text) = reply {
                    println!("{text}");
                }
            }
        }
    }

    /// Leaves the terminal as it was; call it on every way out, with the last log lines already written.
    pub fn close(self) {
        if let Some(editing) = self.editing {
            editing.close();
        }
    }

    async fn receive(&mut self) -> Option<String> {
        self.received.as_mut()?.recv().await
    }
}

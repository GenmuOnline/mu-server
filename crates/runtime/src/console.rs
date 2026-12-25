//! What the operator types and what the program answers: an editor with history and Tab on a terminal, plain lines otherwise.

mod commands;
mod editing;
mod lines;
mod log_sink;
mod palette;
mod secret;
mod terminal;

use std::num::NonZeroUsize;
use std::path::PathBuf;

use tokio::io::{AsyncBufRead, BufReader};
use tokio::sync::mpsc;

pub use commands::{CommandSpec, help_text};
pub use lines::read_console;
pub use log_sink::LogSink;
pub use secret::Secret;
pub(crate) use terminal::colors_wanted;

const LINES_WAITING: usize = 16;

/// What the program says to the operator for a line; `None` when the command prints nothing.
pub type Reply = Option<String>;

/// The colors used by the interactive console.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ConsoleTheme {
    #[default]
    Jade,
    Violet,
    Amber,
    Mono,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSettings {
    /// False keeps the plain lines even on a terminal.
    pub interactive: bool,
    pub theme: ConsoleTheme,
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

    /// Retains the recent console log for the panel, bounded by the configured waiting lines.
    #[cfg(feature = "screen")]
    pub fn with_panel_history(self) -> Self {
        self.logs.keep_recent();
        self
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
    /// Only the terminal editor can stop and ask an operator for confirmation.
    pub fn is_interactive(&self) -> bool {
        self.editing.is_some()
    }

    /// Waits forever once the console is gone, so that only a signal ends the program.
    pub async fn next(&mut self) -> String {
        if let Some(line) = self.receive().await {
            return line;
        }
        self.received = None;
        std::future::pending().await
    }

    /// Asks for a line that is never shown, logged or kept in the history. `None` if the operator gives up or the console is gone.
    pub async fn ask_secret(&mut self, prompt: &str) -> Option<Secret> {
        let typed = match &mut self.editing {
            Some(editing) => editing.ask_secret(prompt).await,
            None => {
                println!("{prompt}:");
                self.receive().await
            }
        };
        typed.map(Secret::new)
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

    /// Call it before the last answers of an ending program, so none of them brings the prompt back.
    pub fn stop_prompting(&self) {
        if let Some(editing) = &self.editing {
            editing.stop_prompting();
        }
    }

    /// Sends an operator question to the terminal even when stdout is redirected.
    pub fn prompt(&self, question: String) {
        match &self.editing {
            Some(editing) => editing.prompt(question),
            None => eprintln!("{question}"),
        }
    }

    /// Opens a live panel until the operator returns to the prompt or the program stops.
    #[cfg(feature = "screen")]
    pub fn show_panel(&self, read: impl Fn() -> crate::Panel + Send + 'static) {
        match &self.editing {
            Some(editing) => editing.show_panel(Box::new(read)),
            None => self.answer(Some("`panel` needs an interactive terminal".into())),
        }
    }

    /// Leaves the terminal as it was; call it on every way out, with the last log lines already written.
    pub fn close(self) {
        drop(self.editing);
    }

    async fn receive(&mut self) -> Option<String> {
        self.received.as_mut()?.recv().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_secret_is_the_next_line_and_the_commands_go_on_after_it() {
        let mut lines = Console::reader(&b"account create Test\nhunter2\nstatus\n"[..]).start();

        let command = lines.next().await;
        let secret = lines.ask_secret("password").await;
        let after = lines.next().await;

        assert_eq!(command, "account create Test");
        assert_eq!(secret.as_ref().map(Secret::expose), Some("hunter2"));
        assert_eq!(after, "status");
    }

    #[tokio::test]
    async fn no_secret_comes_when_the_input_ends() {
        let mut lines = Console::reader(&b""[..]).start();

        assert!(lines.ask_secret("password").await.is_none());
    }
}

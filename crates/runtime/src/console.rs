//! What the operator types and what the program answers: an editor with history and Tab on a terminal, plain lines otherwise.

mod commands;
mod editing;
mod lines;
mod output;
mod terminal;

use std::io::IsTerminal;
use std::sync::mpsc::Sender;

use tokio::io::{AsyncBufRead, BufReader};
use tokio::sync::mpsc;

pub use commands::{CommandSpec, help_text};
pub use lines::read_console;
pub use output::Output;

const LINES_WAITING: usize = 16;

pub struct Console {
    output: Output,
    input: Input,
}

enum Input {
    Terminal(Box<terminal::Terminal>),
    Reader(Box<dyn AsyncBufRead + Unpin + Send>),
}

impl Console {
    /// The editor when the program runs in a terminal; lines from the standard input when it is a service or a container.
    pub fn standard(commands: &'static [CommandSpec], program: &str) -> Self {
        if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
            return Self::terminal(commands, program);
        }
        Self::reader(BufReader::new(tokio::io::stdin()))
    }

    pub fn terminal(commands: &'static [CommandSpec], program: &str) -> Self {
        let (terminal, output) = terminal::Terminal::new(commands, program);
        Self {
            output,
            input: Input::Terminal(Box::new(terminal)),
        }
    }

    pub fn reader(input: impl AsyncBufRead + Unpin + Send + 'static) -> Self {
        Self {
            output: Output::standard(),
            input: Input::Reader(Box::new(input)),
        }
    }

    pub fn output(&self) -> Output {
        self.output.clone()
    }

    /// Starts reading. Call it once nothing can fail to start, so the terminal is never left waiting for a key.
    pub fn start(self) -> Lines {
        let (sender, received) = mpsc::channel(LINES_WAITING);
        let ready = match self.input {
            Input::Terminal(terminal) => Some(terminal.start(sender)),
            Input::Reader(input) => {
                tokio::spawn(read_console(input, sender));
                None
            }
        };
        Lines {
            received: Some(received),
            ready,
        }
    }
}

pub struct Lines {
    received: Option<mpsc::Receiver<String>>,
    ready: Option<Sender<()>>,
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

    /// Tells the editor to show its prompt again: the command has printed its answer.
    pub fn answered(&self) {
        if let Some(ready) = &self.ready {
            let _ = ready.send(());
        }
    }

    async fn receive(&mut self) -> Option<String> {
        self.received.as_mut()?.recv().await
    }
}

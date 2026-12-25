use std::borrow::Cow;
use std::io::{IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use reedline::{
    DefaultPrompt, DefaultPromptSegment, FileBackedHistory, Prompt, PromptEditMode, PromptHistorySearch, Reedline,
    ReedlineMenu, Signal,
};
use tokio::sync::mpsc;

#[cfg(feature = "screen")]
use crate::screen::{self, ReadPanel};

use super::commands::CommandSpec;
use super::editing::{CommandHighlighter, CommandHinter};
use super::log_sink::LogSink;
use super::palette::{Palette, PaletteKeys};
use super::secret::Mask;
use super::{ConsoleSettings, ConsoleTheme, Reply};

const COMMAND_INDICATOR: &str = " ❯ ";
const EXIT: &str = "quit";
const POLL: Duration = Duration::from_millis(50);

pub(super) struct Terminal {
    editor: Reedline,
    prompt: CommandPrompt,
    logs: LogSink,
    break_signal: Arc<AtomicBool>,
    /// Set once the program is ending: answers are still printed, nothing more is asked.
    leaving: Arc<AtomicBool>,
    #[cfg(feature = "screen")]
    theme: ConsoleTheme,
}

struct CommandPrompt(DefaultPrompt);

impl Prompt for CommandPrompt {
    fn render_prompt_left(&self) -> Cow<'_, str> {
        self.0.render_prompt_left()
    }

    fn render_prompt_right(&self) -> Cow<'_, str> {
        self.0.render_prompt_right()
    }

    fn render_prompt_indicator(&self, mode: PromptEditMode) -> Cow<'_, str> {
        match mode {
            PromptEditMode::Default | PromptEditMode::Emacs => Cow::Borrowed(COMMAND_INDICATOR),
            _ => self.0.render_prompt_indicator(mode),
        }
    }

    fn render_prompt_multiline_indicator(&self) -> Cow<'_, str> {
        self.0.render_prompt_multiline_indicator()
    }

    fn render_prompt_history_search_indicator(&self, search: PromptHistorySearch) -> Cow<'_, str> {
        self.0.render_prompt_history_search_indicator(search)
    }
}

/// What the program tells the editor after a line: the answer, or that it needs a secret.
enum Turn {
    Answer(Reply),
    Prompt(String),
    Secret(String),
    #[cfg(feature = "screen")]
    Panel(ReadPanel),
}

/// What the program keeps to answer the editor and to close it.
pub(super) struct Editing {
    turns: Sender<Turn>,
    secrets: mpsc::Receiver<Option<String>>,
    break_signal: Arc<AtomicBool>,
    leaving: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// The editor needs a terminal on input and on the error output, where it draws, and a TERM that can move the cursor.
pub(super) fn available(settings: &ConsoleSettings) -> bool {
    let term_is_dumb = std::env::var("TERM").is_ok_and(|term| term == "dumb");
    settings.interactive && std::io::stdin().is_terminal() && std::io::stderr().is_terminal() && !term_is_dumb
}

/// Colors only on a terminal, and never if the operator asked for none (https://no-color.org).
pub(crate) fn colors_wanted() -> bool {
    let no_color = std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty());
    std::io::stderr().is_terminal() && !no_color
}

impl Terminal {
    pub(super) fn new(
        commands: &'static [CommandSpec],
        program: &str,
        settings: &ConsoleSettings,
        logs: &LogSink,
    ) -> Self {
        let break_signal = Arc::new(AtomicBool::new(false));
        let prompt = CommandPrompt(DefaultPrompt::new(
            DefaultPromptSegment::Basic(program.to_owned()),
            DefaultPromptSegment::Empty,
        ));
        let theme = if colors_wanted() {
            settings.theme
        } else {
            ConsoleTheme::Mono
        };
        let editor = editor(commands, settings, logs, &break_signal, theme);
        Self {
            editor,
            prompt,
            logs: logs.clone(),
            break_signal,
            leaving: Arc::default(),
            #[cfg(feature = "screen")]
            theme,
        }
    }

    /// Reads on its own thread, because the editor blocks.
    pub(super) fn start(self, lines: mpsc::Sender<String>) -> Editing {
        let (turns, receiver) = channel();
        let (secrets_sender, secrets) = mpsc::channel(1);
        let break_signal = Arc::clone(&self.break_signal);
        let leaving = Arc::clone(&self.leaving);
        let thread = thread::spawn(move || {
            let logs = self.logs.clone();
            let channels = Channels {
                lines,
                secrets: secrets_sender,
                turns: receiver,
            };
            read_until_the_end(self, &channels);
            print_all(&logs.take());
            if let Err(error) = write_queued_answers(&channels.turns, &mut std::io::stdout().lock()) {
                eprintln!("cannot print the last answers: {error}");
            }
            print_all(&logs.close());
        });
        Editing {
            turns,
            secrets,
            break_signal,
            leaving,
            thread: Some(thread),
        }
    }
}

impl Editing {
    pub(super) fn prompt(&self, question: String) {
        let _ = self.turns.send(Turn::Prompt(question));
    }

    pub(super) fn stop_prompting(&self) {
        self.leaving.store(true, Ordering::Release);
    }

    pub(super) fn answer(&self, reply: Reply) {
        let _ = self.turns.send(Turn::Answer(reply));
    }

    #[cfg(feature = "screen")]
    pub(super) fn show_panel(&self, read: ReadPanel) {
        let _ = self.turns.send(Turn::Panel(read));
    }

    /// `None` when the operator gave up with Ctrl+C or Ctrl+D, or the editor is gone.
    pub(super) async fn ask_secret(&mut self, prompt: &str) -> Option<String> {
        self.turns.send(Turn::Secret(prompt.to_owned())).ok()?;
        self.secrets.recv().await.flatten()
    }
}

impl Drop for Editing {
    fn drop(&mut self) {
        self.break_signal.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn editor(
    commands: &'static [CommandSpec],
    settings: &ConsoleSettings,
    logs: &LogSink,
    break_signal: &Arc<AtomicBool>,
    theme: ConsoleTheme,
) -> Reedline {
    let editor = Reedline::create()
        .with_break_signal(Arc::clone(break_signal))
        .with_ansi_colors(theme != ConsoleTheme::Mono)
        .with_partial_completions(true)
        .with_persistent_menus(true)
        .with_menu(ReedlineMenu::EngineCompleter(Box::new(Palette::new(
            commands,
            theme,
            COMMAND_INDICATOR,
        ))))
        .with_edit_mode(Box::new(PaletteKeys::new()))
        .with_hinter(Box::new(CommandHinter::new(commands)))
        .with_highlighter(Box::new(CommandHighlighter::new(commands, theme)));
    let editor = match logs.for_the_editor() {
        Some(output) => editor.with_external_printer(output),
        None => editor,
    };
    with_history(editor, settings)
}

fn with_history(editor: Reedline, settings: &ConsoleSettings) -> Reedline {
    let Some(file) = settings.history_file.clone() else {
        return editor;
    };
    match FileBackedHistory::with_file(settings.history_lines.get(), file) {
        Ok(history) => editor.with_history(Box::new(history)),
        Err(error) => {
            eprintln!("cannot keep the history of the console: {error}");
            editor
        }
    }
}

/// The ways the editor thread talks to the program.
struct Channels {
    lines: mpsc::Sender<String>,
    secrets: mpsc::Sender<Option<String>>,
    turns: Receiver<Turn>,
}

fn read_until_the_end(mut terminal: Terminal, channels: &Channels) {
    while may_prompt(&terminal, channels) {
        let line = match terminal.editor.read_line(&terminal.prompt) {
            Ok(Signal::Success(line)) => line,
            Ok(Signal::CtrlC(_)) => EXIT.to_owned(),
            Ok(Signal::CtrlD) => {
                println!("type `{EXIT}` to stop the server");
                continue;
            }
            Ok(_) => return,
            Err(error) => {
                eprintln!("the console stopped, the server keeps running: {error}");
                return;
            }
        };
        if channels.lines.blocking_send(line).is_err() || !wait_for_the_answer(&terminal, channels) {
            return;
        }
        if terminal.break_signal.load(Ordering::Acquire) {
            return;
        }
    }
}

/// Once the program is leaving, prints what is left until the console closes instead of prompting.
fn may_prompt(terminal: &Terminal, channels: &Channels) -> bool {
    if !terminal.leaving.load(Ordering::Acquire) {
        return true;
    }
    while wait_for_the_answer(terminal, channels) {}
    false
}

/// Prints what happens meanwhile, so the prompt does not hide the log. False when the program is done with the console.
fn wait_for_the_answer(terminal: &Terminal, channels: &Channels) -> bool {
    while !terminal.break_signal.load(Ordering::Acquire) {
        match channels.turns.recv_timeout(POLL) {
            Ok(Turn::Answer(reply)) => {
                print_all(&terminal.logs.take());
                if let Some(text) = reply {
                    println!("{text}");
                }
                return true;
            }
            Ok(Turn::Prompt(question)) => {
                print_all(&terminal.logs.take());
                eprintln!("{question}");
                return true;
            }
            Ok(Turn::Secret(prompt)) => {
                let typed = read_secret(&prompt, &terminal.break_signal);
                if channels.secrets.blocking_send(typed).is_err() {
                    return false;
                }
            }
            #[cfg(feature = "screen")]
            Ok(Turn::Panel(read)) => return show_panel(terminal, &read),
            Err(RecvTimeoutError::Timeout) => print_all(&terminal.logs.take()),
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
    false
}

/// The answers that arrived while the program was ending, before the console closes.
fn write_queued_answers(turns: &Receiver<Turn>, output: &mut impl Write) -> std::io::Result<()> {
    for turn in turns.try_iter() {
        if let Turn::Answer(Some(text)) = turn {
            writeln!(output, "{text}")?;
        }
    }
    output.flush()
}

#[cfg(feature = "screen")]
fn show_panel(terminal: &Terminal, read: &ReadPanel) -> bool {
    if let Err(error) = screen::run(read, &terminal.logs, terminal.theme, &terminal.break_signal) {
        eprintln!("the panel stopped: {error}");
    }
    !terminal.break_signal.load(Ordering::Acquire)
}

/// An editor of its own, so what is typed never reaches the history of the commands or the screen.
fn read_secret(prompt: &str, break_signal: &Arc<AtomicBool>) -> Option<String> {
    let mut editor = Reedline::create()
        .with_break_signal(Arc::clone(break_signal))
        .with_ansi_colors(false)
        .with_highlighter(Box::new(Mask));
    let prompt = DefaultPrompt::new(
        DefaultPromptSegment::Basic(prompt.to_owned()),
        DefaultPromptSegment::Empty,
    );
    match editor.read_line(&prompt) {
        Ok(Signal::Success(line)) => Some(line),
        _ => None,
    }
}

fn print_all(lines: &[String]) {
    for line in lines {
        eprintln!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaving_program_gets_its_answer_taken_without_another_prompt() {
        let settings = ConsoleSettings {
            interactive: true,
            theme: ConsoleTheme::Mono,
            history_file: None,
            history_lines: std::num::NonZeroUsize::MIN,
            waiting_lines: std::num::NonZeroUsize::MIN,
        };
        let terminal = Terminal::new(&[], "test", &settings, &LogSink::waiting(1));
        let (lines, _lines) = mpsc::channel(1);
        let (secrets, _secrets) = mpsc::channel(1);
        let (turns, receiver) = channel();
        let channels = Channels {
            lines,
            secrets,
            turns: receiver,
        };
        terminal.leaving.store(true, Ordering::Release);
        let _ = turns.send(Turn::Answer(Some("applied".to_owned())));
        drop(turns);

        assert!(!may_prompt(&terminal, &channels));
        assert!(channels.turns.try_recv().is_err());
    }

    #[test]
    fn closing_writes_the_queued_answers_once_and_asks_for_nothing() -> std::io::Result<()> {
        let (turns, receiver) = channel();
        let queued = [
            Turn::Answer(Some("applied".to_owned())),
            Turn::Prompt("confirm?".to_owned()),
            Turn::Answer(None),
            Turn::Answer(Some("refused".to_owned())),
        ];
        for turn in queued {
            let _ = turns.send(turn);
        }
        let mut output = Vec::new();

        write_queued_answers(&receiver, &mut output)?;
        write_queued_answers(&receiver, &mut output)?;

        assert_eq!(output, b"applied\nrefused\n");
        Ok(())
    }
}

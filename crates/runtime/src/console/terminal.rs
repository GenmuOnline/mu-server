use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use reedline::{
    ColumnarMenu, DefaultCompleter, DefaultPrompt, DefaultPromptSegment, Emacs, ExternalPrinter, KeyCode, KeyModifiers,
    MenuBuilder, Reedline, ReedlineEvent, ReedlineMenu, Signal, default_emacs_keybindings,
};
use tokio::sync::mpsc;

use super::commands::CommandSpec;
use super::editing::{CommandHighlighter, CommandHinter};
use super::output::Output;

const MENU: &str = "completion_menu";
const PRINTER_LINES_WAITING: usize = 256;
const EXIT: &str = "quit";

pub(super) struct Terminal {
    editor: Reedline,
    prompt: DefaultPrompt,
}

impl Terminal {
    pub(super) fn new(commands: &'static [CommandSpec], program: &str) -> (Self, Output) {
        let printer = ExternalPrinter::<String>::new(PRINTER_LINES_WAITING);
        let output = Output::through_the_prompt(printer.sender());
        let prompt = DefaultPrompt::new(
            DefaultPromptSegment::Basic(program.to_owned()),
            DefaultPromptSegment::Empty,
        );
        let editor = editor(commands, printer);
        (Self { editor, prompt }, output)
    }

    /// Reads on its own thread, because the editor blocks. The returned sender lets it prompt again.
    pub(super) fn start(self, lines: mpsc::Sender<String>) -> Sender<()> {
        let (answered, ready) = channel();
        thread::spawn(move || read_until_the_end(self, &lines, &ready));
        answered
    }
}

fn editor(commands: &'static [CommandSpec], printer: ExternalPrinter<String>) -> Reedline {
    let names = commands.iter().map(|command| command.name.to_owned()).collect();
    let mut keybindings = default_emacs_keybindings();
    keybindings.add_binding(
        KeyModifiers::NONE,
        KeyCode::Tab,
        ReedlineEvent::UntilFound(vec![ReedlineEvent::Menu(MENU.to_owned()), ReedlineEvent::MenuNext]),
    );
    Reedline::create()
        .with_external_printer(printer)
        .with_completer(Box::new(DefaultCompleter::new_with_wordlen(names, 1)))
        .with_menu(ReedlineMenu::EngineCompleter(Box::new(
            ColumnarMenu::default().with_name(MENU),
        )))
        .with_edit_mode(Box::new(Emacs::new(keybindings)))
        .with_hinter(Box::new(CommandHinter::new(commands)))
        .with_highlighter(Box::new(CommandHighlighter::new(commands)))
}

fn read_until_the_end(mut terminal: Terminal, lines: &mpsc::Sender<String>, ready: &Receiver<()>) {
    loop {
        let line = match terminal.editor.read_line(&terminal.prompt) {
            Ok(Signal::Success(line)) => line,
            Ok(_) => EXIT.to_owned(),
            Err(error) => {
                eprintln!("the console stopped: {error}");
                return;
            }
        };
        if lines.blocking_send(line).is_err() || ready.recv().is_err() {
            return;
        }
    }
}

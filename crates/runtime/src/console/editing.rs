use nu_ansi_term::{Color, Style};
use reedline::{Highlighter, Hinter, History, StyledText};

use super::commands::{CommandSpec, command_starting_with, is_command};

/// Suggests the rest of the command being typed; the right arrow accepts it.
pub(super) struct CommandHinter {
    commands: &'static [CommandSpec],
    hint: String,
}

impl CommandHinter {
    pub(super) fn new(commands: &'static [CommandSpec]) -> Self {
        Self {
            commands,
            hint: String::new(),
        }
    }
}

impl Hinter for CommandHinter {
    fn handle(
        &mut self,
        line: &str,
        _pos: usize,
        _history: &dyn History,
        use_ansi_coloring: bool,
        _cwd: &str,
    ) -> String {
        self.hint = command_starting_with(self.commands, line)
            .and_then(|command| command.name.get(line.len()..))
            .unwrap_or_default()
            .to_owned();
        if use_ansi_coloring {
            Style::new().fg(Color::DarkGray).paint(&self.hint).to_string()
        } else {
            self.hint.clone()
        }
    }

    fn complete_hint(&self) -> String {
        self.hint.clone()
    }

    fn next_hint_token(&self) -> String {
        self.hint.clone()
    }
}

/// Paints the first word green when it is a command and red when it is not.
pub(super) struct CommandHighlighter {
    commands: &'static [CommandSpec],
}

impl CommandHighlighter {
    pub(super) fn new(commands: &'static [CommandSpec]) -> Self {
        Self { commands }
    }

    fn style_of(&self, word: &str) -> Style {
        if word.is_empty() {
            Style::new()
        } else if is_command(self.commands, word) {
            Style::new().fg(Color::Green).bold()
        } else {
            Style::new().fg(Color::Red)
        }
    }
}

impl Highlighter for CommandHighlighter {
    fn highlight(&self, line: &str, _cursor: usize) -> StyledText {
        let (indent, rest) = line.split_at(line.len() - line.trim_start().len());
        let (word, arguments) = rest.split_at(rest.find(char::is_whitespace).unwrap_or(rest.len()));
        let mut styled = StyledText::new();
        styled.push((Style::new(), indent.to_owned()));
        styled.push((self.style_of(word), word.to_owned()));
        styled.push((Style::new(), arguments.to_owned()));
        styled
    }
}

#[cfg(test)]
mod tests {
    use reedline::FileBackedHistory;

    use super::*;

    const COMMANDS: &[CommandSpec] = &[CommandSpec {
        name: "worlds",
        summary: "the worlds",
    }];

    fn hint_for(line: &str) -> String {
        let history = FileBackedHistory::default();
        CommandHinter::new(COMMANDS).handle(line, line.len(), &history, false, "")
    }

    #[test]
    fn hints_the_rest_of_the_command() {
        assert_eq!(hint_for("wo"), "rlds");
        assert_eq!(hint_for("worlds"), "");
        assert_eq!(hint_for("zzz"), "");
    }

    #[test]
    fn the_right_arrow_takes_the_hint() {
        let history = FileBackedHistory::default();
        let mut hinter = CommandHinter::new(COMMANDS);
        hinter.handle("wor", 3, &history, false, "");
        assert_eq!(hinter.complete_hint(), "lds");
    }

    fn colored(line: &str) -> Vec<(Option<Color>, String)> {
        let highlighter = CommandHighlighter::new(COMMANDS);
        let styled = highlighter.highlight(line, 0);
        styled
            .buffer
            .into_iter()
            .filter(|(_, text)| !text.is_empty())
            .map(|(style, text)| (style.foreground, text))
            .collect()
    }

    #[test]
    fn a_known_command_is_green_and_its_arguments_plain() {
        assert_eq!(
            colored("  Worlds all"),
            [
                (None, "  ".to_owned()),
                (Some(Color::Green), "Worlds".to_owned()),
                (None, " all".to_owned())
            ]
        );
    }

    #[test]
    fn an_unknown_command_is_red() {
        assert_eq!(colored("reboot"), [(Some(Color::Red), "reboot".to_owned())]);
    }
}

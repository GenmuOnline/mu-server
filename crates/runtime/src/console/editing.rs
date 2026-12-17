use nu_ansi_term::{Color, Style};
use reedline::{Highlighter, Hinter, History, StyledText};

use super::palette::{prefix, search::search};
use super::{CommandSpec, ConsoleTheme};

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
        pos: usize,
        _history: &dyn History,
        use_ansi_coloring: bool,
        _cwd: &str,
    ) -> String {
        self.hint = if pos == line.len() {
            prefix(self.commands, line).unwrap_or_default().to_owned()
        } else {
            String::new()
        };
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

/// Highlights the command path and leaves argument text plain.
pub(super) struct CommandHighlighter {
    commands: &'static [CommandSpec],
    theme: ConsoleTheme,
}

impl CommandHighlighter {
    pub(super) fn new(commands: &'static [CommandSpec], theme: ConsoleTheme) -> Self {
        Self { commands, theme }
    }

    fn is_family(&self, word: &str) -> bool {
        self.commands.iter().any(|command| {
            command
                .name
                .split_once(' ')
                .is_some_and(|(family, _)| family.eq_ignore_ascii_case(word))
        })
    }

    fn style_of(&self, command: bool) -> Style {
        let accent = match self.theme {
            ConsoleTheme::Jade => Color::Green,
            ConsoleTheme::Violet => Color::Purple,
            ConsoleTheme::Amber => Color::Yellow,
            ConsoleTheme::Mono => return Style::new(),
        };
        if command { accent.bold() } else { Color::Red.normal() }
    }
}

impl Highlighter for CommandHighlighter {
    fn highlight(&self, line: &str, _cursor: usize) -> StyledText {
        let result = search(self.commands, line, line.len());
        let rest = line.trim_start();
        let indent = line.len() - rest.len();
        let exact = result.exact.is_some();
        let path_length = if exact {
            result.replace.end - indent
        } else {
            first_word_length(rest)
        };
        let (path, mut tail) = rest.split_at(path_length);
        let family = !exact && self.is_family(path);

        let mut styled = StyledText::new();
        styled.push((Style::new(), line[..indent].to_owned()));
        styled.push((self.style_of(exact || family), path.to_owned()));
        if family {
            let words = tail.trim_start();
            let (action, arguments) = words.split_at(first_word_length(words));
            styled.push((Style::new(), tail[..tail.len() - words.len()].to_owned()));
            styled.push((self.style_of(false), action.to_owned()));
            tail = arguments;
        }
        styled.push((Style::new(), tail.to_owned()));
        styled
    }
}

fn first_word_length(line: &str) -> usize {
    line.find(char::is_whitespace).unwrap_or(line.len())
}

#[cfg(test)]
mod tests {
    use reedline::FileBackedHistory;

    use super::*;

    const COMMANDS: &[CommandSpec] = &[
        CommandSpec {
            name: "worlds",
            arguments: "",
            summary: "the worlds",
            example: "worlds",
        },
        CommandSpec {
            name: "account ban",
            arguments: "<account> [days]",
            summary: "Omit days to ban until lifted.",
            example: "account ban Nora 7",
        },
    ];

    fn hint_for(line: &str) -> String {
        let history = FileBackedHistory::default();
        CommandHinter::new(COMMANDS).handle(line, line.len(), &history, false, "")
    }

    #[test]
    fn hints_the_rest_of_the_command() {
        assert_eq!(hint_for("wo"), "rlds");
        assert_eq!(hint_for("WO"), "rlds");
        assert_eq!(hint_for("worlds"), "");
        assert_eq!(hint_for("worlds "), "");
        assert_eq!(hint_for("zzz"), "");
        assert_eq!(hint_for(""), "");
    }

    #[test]
    fn the_right_arrow_takes_the_hint() {
        let history = FileBackedHistory::default();
        let mut hinter = CommandHinter::new(COMMANDS);
        hinter.handle("wor", 3, &history, false, "");
        assert_eq!(hinter.complete_hint(), "lds");
    }

    fn colored(line: &str) -> Vec<(Option<Color>, String)> {
        let highlighter = CommandHighlighter::new(COMMANDS, ConsoleTheme::Jade);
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
    fn a_recognized_family_stays_green_while_the_action_is_partial() {
        assert_eq!(
            colored("ACcount b Nora"),
            [
                (Some(Color::Green), "ACcount".to_owned()),
                (None, " ".to_owned()),
                (Some(Color::Red), "b".to_owned()),
                (None, " Nora".to_owned()),
            ]
        );
    }

    #[test]
    fn a_partial_family_stays_red() {
        assert_eq!(colored("acc"), [(Some(Color::Red), "acc".to_owned())]);
    }

    #[test]
    fn an_unknown_command_is_red() {
        assert_eq!(colored("reboot"), [(Some(Color::Red), "reboot".to_owned())]);
    }

    #[test]
    fn a_partial_command_is_red_until_completed() {
        assert_eq!(colored("Wor"), [(Some(Color::Red), "Wor".to_owned())]);
    }
}

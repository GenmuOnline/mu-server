/// A command the console offers: what Tab completes and what `help` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub summary: &'static str,
}

const GAP: usize = 3;

pub fn help_text(commands: &[CommandSpec]) -> String {
    let width = commands.iter().map(|command| command.name.len()).max().unwrap_or(0) + GAP;
    let lines: Vec<String> = commands
        .iter()
        .map(|command| format!("{:<width$}{}", command.name, command.summary))
        .collect();
    lines.join("\n")
}

/// The command that starts with what was typed, if the line is still only its first word.
pub fn command_starting_with<'a>(commands: &'a [CommandSpec], typed: &str) -> Option<&'a CommandSpec> {
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let typed = typed.to_ascii_lowercase();
    commands.iter().find(|command| command.name.starts_with(&typed))
}

pub fn is_command(commands: &[CommandSpec], word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    commands.iter().any(|command| command.name == word)
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: &[CommandSpec] = &[
        CommandSpec {
            name: "worlds",
            summary: "the worlds",
        },
        CommandSpec {
            name: "quit",
            summary: "stop",
        },
    ];

    #[test]
    fn the_help_lines_up_the_summaries() {
        assert_eq!(help_text(COMMANDS), "worlds   the worlds\nquit     stop");
    }

    #[test]
    fn suggests_the_command_the_first_word_starts() {
        assert_eq!(command_starting_with(COMMANDS, "wor").map(|c| c.name), Some("worlds"));
        assert_eq!(command_starting_with(COMMANDS, "QU").map(|c| c.name), Some("quit"));
    }

    #[test]
    fn suggests_nothing_for_an_empty_line_a_second_word_or_a_stranger() {
        assert_eq!(command_starting_with(COMMANDS, ""), None);
        assert_eq!(command_starting_with(COMMANDS, "worlds "), None);
        assert_eq!(command_starting_with(COMMANDS, "xyz"), None);
    }

    #[test]
    fn knows_a_command_whatever_its_case() {
        assert!(is_command(COMMANDS, "Quit"));
        assert!(!is_command(COMMANDS, "qui"));
    }
}

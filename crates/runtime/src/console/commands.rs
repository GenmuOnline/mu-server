/// A command the console offers: what Tab completes and what `help` lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CommandSpec {
    pub name: &'static str,
    pub arguments: &'static str,
    pub summary: &'static str,
    pub example: &'static str,
}

impl CommandSpec {
    pub fn usage(&self) -> String {
        if self.arguments.is_empty() {
            self.name.to_owned()
        } else {
            format!("{} {}", self.name, self.arguments)
        }
    }
}

const GAP: usize = 3;

pub fn help_text(commands: &[CommandSpec]) -> String {
    let usages: Vec<_> = commands.iter().map(CommandSpec::usage).collect();
    let width = usages.iter().map(String::len).max().unwrap_or(0) + GAP;
    let lines: Vec<String> = commands
        .iter()
        .zip(usages)
        .map(|(command, usage)| format!("{usage:<width$}{}", command.summary))
        .collect();
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMANDS: &[CommandSpec] = &[
        CommandSpec {
            name: "worlds",
            arguments: "",
            summary: "the worlds",
            example: "worlds",
        },
        CommandSpec {
            name: "quit",
            arguments: "",
            summary: "stop",
            example: "quit",
        },
    ];

    #[test]
    fn the_help_lines_up_the_summaries() {
        assert_eq!(help_text(COMMANDS), "worlds   the worlds\nquit     stop");
    }
}

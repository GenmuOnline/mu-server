//! The commands typed in the console of `mu-world`, and the help that lists them.

use std::time::Duration;

use runtime::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Status,
    Panel,
    Players,
    /// `None` stops at once.
    Shutdown {
        after: Option<Duration>,
    },
    Help,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("unknown command `{0}`; type `help`")]
    Unknown(String),
    #[error("`{typed}` is not a number of seconds; usage: {}", SHUTDOWN.usage())]
    BadSeconds { typed: String },
    #[error("usage: {}", SHUTDOWN.usage())]
    ShutdownUsage,
    #[error("usage: panel")]
    PanelUsage,
}

const SHUTDOWN: CommandSpec = CommandSpec {
    name: "shutdown",
    arguments: "[seconds]",
    summary: "Stop after the given seconds. Omit seconds to stop immediately.",
    example: "shutdown 30",
};

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "status",
        arguments: "",
        summary: "Show the world, whether it is listed, and its players.",
        example: "status",
    },
    CommandSpec {
        name: "panel",
        arguments: "",
        summary: "Open the live world panel in an interactive terminal.",
        example: "panel",
    },
    CommandSpec {
        name: "players",
        arguments: "",
        summary: "List the characters in this world.",
        example: "players",
    },
    SHUTDOWN,
    CommandSpec {
        name: "help",
        arguments: "",
        summary: "List commands and their usage.",
        example: "help",
    },
    CommandSpec {
        name: "quit",
        arguments: "",
        summary: "Stop at once.",
        example: "quit",
    },
];

/// `None` for a blank line, which asks for nothing.
pub fn parse_command(line: &str) -> Option<Result<Command, CommandError>> {
    let mut words = line.split_whitespace();
    let word = words.next()?;
    let arguments: Vec<&str> = words.collect();
    Some(match word.to_ascii_lowercase().as_str() {
        "status" => Ok(Command::Status),
        "panel" if arguments.is_empty() => Ok(Command::Panel),
        "panel" => Err(CommandError::PanelUsage),
        "players" => Ok(Command::Players),
        "shutdown" => parse_shutdown(&arguments),
        "help" => Ok(Command::Help),
        "quit" => Ok(Command::Quit),
        _ => Err(CommandError::Unknown(word.to_owned())),
    })
}

fn parse_shutdown(arguments: &[&str]) -> Result<Command, CommandError> {
    match arguments {
        [] => Ok(Command::Shutdown { after: None }),
        [typed] => typed
            .parse::<u64>()
            .map(|seconds| Command::Shutdown {
                after: Some(Duration::from_secs(seconds)),
            })
            .map_err(|_| CommandError::BadSeconds {
                typed: (*typed).to_owned(),
            }),
        _ => Err(CommandError::ShutdownUsage),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, CommandError> {
        parse_command(line).expect("the line asks for something")
    }

    #[test]
    fn players_is_in_the_catalog_and_the_parser() {
        assert!(COMMANDS.iter().any(|command| command.name == "players"));
        assert_eq!(parsed("players"), Ok(Command::Players));
    }

    #[test]
    fn knows_every_command() {
        assert_eq!(
            [
                parsed("status"),
                parsed("panel"),
                parsed("help"),
                parsed("quit"),
                parsed("shutdown")
            ],
            [
                Ok(Command::Status),
                Ok(Command::Panel),
                Ok(Command::Help),
                Ok(Command::Quit),
                Ok(Command::Shutdown { after: None })
            ]
        );
    }

    #[test]
    fn a_shutdown_may_wait_some_seconds() {
        assert_eq!(
            parsed("Shutdown  45"),
            Ok(Command::Shutdown {
                after: Some(Duration::from_secs(45))
            })
        );
    }

    #[test]
    fn a_shutdown_needs_whole_seconds() {
        for typed in ["-3", "soon", "1.5"] {
            let message = parsed(&format!("shutdown {typed}"))
                .expect_err("not seconds")
                .to_string();
            assert!(
                message.contains(&format!("`{typed}`")) && message.contains("shutdown [seconds]"),
                "{message}"
            );
        }
    }

    #[test]
    fn a_shutdown_takes_one_time_at_most() {
        assert_eq!(parsed("shutdown 5 10"), Err(CommandError::ShutdownUsage));
    }

    #[test]
    fn shows_shutdown_usage_for_extra_arguments() {
        let message = parsed("shutdown 5 10").expect_err("too many arguments").to_string();
        assert_eq!(message, "usage: shutdown [seconds]");
    }

    #[test]
    fn help_lists_its_own_command_usages() {
        let help = runtime::help_text(COMMANDS);
        for name in ["status", "panel", "help", "quit"] {
            assert!(help.lines().any(|line| line.starts_with(&format!("{name} "))), "{help}");
        }
        assert!(help.contains("shutdown [seconds]"), "{help}");
        assert!(!help.contains("account"), "{help}");
    }

    #[test]
    fn the_catalog_examples_are_valid_commands() {
        for command in COMMANDS {
            assert!(
                matches!(parse_command(command.example), Some(Ok(_))),
                "{}",
                command.example
            );
        }
    }

    #[test]
    fn names_an_unknown_command() {
        assert_eq!(
            parse_command("reboot now"),
            Some(Err(CommandError::Unknown("reboot".into())))
        );
    }

    #[test]
    fn a_blank_line_asks_for_nothing() {
        assert_eq!(parse_command("  \t "), None);
    }
}

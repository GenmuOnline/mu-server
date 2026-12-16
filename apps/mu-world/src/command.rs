//! The commands typed in the console of `mu-world`, and the help that lists them.

use std::time::Duration;

use runtime::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Status,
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
    #[error("`{typed}` is not a number of seconds; usage: {SHUTDOWN_USAGE}")]
    BadSeconds { typed: String },
    #[error("usage: {SHUTDOWN_USAGE}")]
    ShutdownUsage,
}

const SHUTDOWN_USAGE: &str = "shutdown [seconds]";

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "status",
        summary: "the world, whether it is listed, and its players",
    },
    CommandSpec {
        name: "shutdown",
        summary: "stop after the seconds given, or at once without them",
    },
    CommandSpec {
        name: "help",
        summary: "this list",
    },
    CommandSpec {
        name: "quit",
        summary: "stop at once",
    },
];

/// `None` for a blank line, which asks for nothing.
pub fn parse_command(line: &str) -> Option<Result<Command, CommandError>> {
    let mut words = line.split_whitespace();
    let word = words.next()?;
    let arguments: Vec<&str> = words.collect();
    Some(match word.to_ascii_lowercase().as_str() {
        "status" => Ok(Command::Status),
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
    fn knows_every_command() {
        assert_eq!(
            [parsed("status"), parsed("help"), parsed("quit"), parsed("shutdown")],
            [
                Ok(Command::Status),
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
                message.contains(&format!("`{typed}`")) && message.contains(SHUTDOWN_USAGE),
                "{message}"
            );
        }
    }

    #[test]
    fn a_shutdown_takes_one_time_at_most() {
        assert_eq!(parsed("shutdown 5 10"), Err(CommandError::ShutdownUsage));
    }

    #[test]
    fn the_list_names_every_command() {
        for command in COMMANDS {
            assert!(matches!(parse_command(command.name), Some(Ok(_))), "{}", command.name);
        }
        assert_eq!(COMMANDS.len(), 4);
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

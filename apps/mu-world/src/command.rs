//! The commands typed in the console of `mu-world`, and the help that lists them.

use std::num::NonZeroU32;
use std::time::Duration;

use runtime::CommandSpec;

pub use crate::protocol_trace::Command as TraceCommand;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Status,
    Panel,
    Players,
    Reload,
    Trace(TraceCommand),
    VipStatus {
        account: String,
    },
    VipGrant {
        account: String,
        package: String,
        days: NonZeroU32,
        global: bool,
        overlap: bool,
    },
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
    #[error("usage: vip status <account> | vip grant <account> <package> <days> [world|global] [renew|overlap]")]
    VipUsage,
    #[error("usage: panel")]
    PanelUsage,
    #[error("usage: reload")]
    ReloadUsage,
    #[error("usage: trace start <character> | trace status | trace stop")]
    TraceUsage,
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
    CommandSpec {
        name: "reload",
        arguments: "",
        summary: "Read the configuration and the MUna modules again; apply the reward rates and the rules.",
        example: "reload",
    },
    CommandSpec {
        name: "trace",
        arguments: "start <character> | status | stop",
        summary: "Record play messages for one connected character.",
        example: "trace status",
    },
    SHUTDOWN,
    CommandSpec {
        name: "vip status",
        arguments: "<account>",
        summary: "Show VIP terms and configured bonuses.",
        example: "vip status account",
    },
    CommandSpec {
        name: "vip grant",
        arguments: "<account> <package> <days> [world|global] [renew|overlap]",
        summary: "Grant VIP membership.",
        example: "vip grant account gold 30",
    },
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
        "reload" if arguments.is_empty() => Ok(Command::Reload),
        "reload" => Err(CommandError::ReloadUsage),
        "shutdown" => parse_shutdown(&arguments),
        "trace" => parse_trace(&arguments),
        "vip" => parse_vip(&arguments),
        "help" => Ok(Command::Help),
        "quit" => Ok(Command::Quit),
        _ => Err(CommandError::Unknown(word.to_owned())),
    })
}

fn parse_trace(arguments: &[&str]) -> Result<Command, CommandError> {
    let order = match arguments {
        ["start", name] => TraceCommand::Start((*name).to_owned()),
        ["status"] => TraceCommand::Status,
        ["stop"] => TraceCommand::Stop,
        _ => return Err(CommandError::TraceUsage),
    };
    Ok(Command::Trace(order))
}

fn parse_vip(arguments: &[&str]) -> Result<Command, CommandError> {
    match arguments {
        ["status", account] => Ok(Command::VipStatus {
            account: (*account).to_owned(),
        }),
        ["grant", account, package, days, rest @ ..] => {
            let days = days.parse::<NonZeroU32>().map_err(|_| CommandError::VipUsage)?;
            let (global, overlap) = match rest {
                [] | ["world"] | ["world", "renew"] => (false, false),
                ["global"] | ["global", "renew"] => (true, false),
                ["world", "overlap"] => (false, true),
                ["global", "overlap"] => (true, true),
                ["renew"] => (false, false),
                ["overlap"] => (false, true),
                _ => return Err(CommandError::VipUsage),
            };
            Ok(Command::VipGrant {
                account: (*account).to_owned(),
                package: (*package).to_owned(),
                days,
                global,
                overlap,
            })
        }
        _ => Err(CommandError::VipUsage),
    }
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
    fn vip_commands_validate_days_and_options() {
        assert!(matches!(
            parsed("vip grant Nora gold 30"),
            Ok(Command::VipGrant {
                global: false,
                overlap: false,
                ..
            })
        ));
        assert!(matches!(
            parsed("vip grant Nora gold 30 global overlap"),
            Ok(Command::VipGrant {
                global: true,
                overlap: true,
                ..
            })
        ));
        for line in [
            "vip grant Nora gold 0",
            "vip grant Nora gold -1",
            "vip grant Nora gold 30 elsewhere",
            "vip status",
        ] {
            assert_eq!(parsed(line), Err(CommandError::VipUsage));
        }
    }

    #[test]
    fn players_is_in_the_catalog_and_the_parser() {
        assert!(COMMANDS.iter().any(|command| command.name == "players"));
        assert_eq!(parsed("players"), Ok(Command::Players));
    }

    #[test]
    fn trace_commands_select_one_character_or_control_the_capture() {
        assert!(parsed("trace start TestKnight").is_ok());
        assert!(parsed("trace status").is_ok());
        assert!(parsed("trace stop").is_ok());
        assert!(parsed("trace start").is_err());
        assert!(parsed("trace stop now").is_err());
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
        assert!(help.contains("vip status <account>"), "{help}");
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
    fn help_describes_what_reload_reads_and_applies() {
        let help = runtime::help_text(COMMANDS);
        let line = help.lines().find(|line| line.starts_with("reload "));
        let summary = "Read the configuration and the MUna modules again; apply the reward rates and the rules.";
        assert!(line.is_some_and(|line| line.contains(summary)), "{help}");
    }

    #[test]
    fn reload_takes_no_arguments() {
        assert_eq!(parsed("Reload"), Ok(Command::Reload));
        let message = parsed("reload now").expect_err("no arguments").to_string();
        assert_eq!(message, "usage: reload");
    }

    #[test]
    fn a_blank_line_asks_for_nothing() {
        assert_eq!(parse_command("  \t "), None);
    }
}

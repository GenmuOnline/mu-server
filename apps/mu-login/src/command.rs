//! The commands typed in the console of `mu-login`, and the help that lists them.

use std::num::NonZeroU32;

use runtime::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Worlds,
    Status,
    Reload,
    Account(AccountCommand),
    Help,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountCommand {
    Create {
        account: String,
    },
    Password {
        account: String,
    },
    /// `None` bans until it is lifted.
    Ban {
        account: String,
        days: Option<NonZeroU32>,
    },
    Unban {
        account: String,
    },
    Show {
        account: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("unknown command `{0}`; type `help`")]
    Unknown(String),
    #[error("usage:\n{ACCOUNT_USAGE}")]
    AccountUsage,
    #[error("`{typed}` is not a number of days, 1 or more; usage: {BAN_USAGE}")]
    BadDays { typed: String },
}

const BAN_USAGE: &str = "account ban <account> [days]";
const ACCOUNT_USAGE: &str = "  account create <account>\n  account password <account>\n  account ban <account> [days]\n  account unban <account>\n  account show <account>";

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "worlds",
        summary: "the worlds and their state",
    },
    CommandSpec {
        name: "status",
        summary: "connections, how many were closed for each reason, and log lines lost",
    },
    CommandSpec {
        name: "reload",
        summary: "read the configuration file again",
    },
    CommandSpec {
        name: "account",
        summary: "create, password, ban, unban or show an account (the password is asked on the next line)",
    },
    CommandSpec {
        name: "help",
        summary: "this list",
    },
    CommandSpec {
        name: "quit",
        summary: "stop the server",
    },
];

/// `None` for a blank line, which asks for nothing.
pub fn parse_command(line: &str) -> Option<Result<Command, CommandError>> {
    let mut words = line.split_whitespace();
    let word = words.next()?;
    let arguments: Vec<&str> = words.collect();
    Some(match word.to_ascii_lowercase().as_str() {
        "worlds" => Ok(Command::Worlds),
        "status" => Ok(Command::Status),
        "reload" => Ok(Command::Reload),
        "account" => parse_account(&arguments).map(Command::Account),
        "help" => Ok(Command::Help),
        "quit" => Ok(Command::Quit),
        _ => Err(CommandError::Unknown(word.to_owned())),
    })
}

fn parse_account(arguments: &[&str]) -> Result<AccountCommand, CommandError> {
    let (action, rest) = arguments.split_first().ok_or(CommandError::AccountUsage)?;
    let action = action.to_ascii_lowercase();
    match (action.as_str(), rest) {
        ("create", [account]) => Ok(AccountCommand::Create {
            account: (*account).to_owned(),
        }),
        ("password", [account]) => Ok(AccountCommand::Password {
            account: (*account).to_owned(),
        }),
        ("ban", [account]) => Ok(AccountCommand::Ban {
            account: (*account).to_owned(),
            days: None,
        }),
        ("ban", [account, days]) => Ok(AccountCommand::Ban {
            account: (*account).to_owned(),
            days: Some(parse_days(days)?),
        }),
        ("unban", [account]) => Ok(AccountCommand::Unban {
            account: (*account).to_owned(),
        }),
        ("show", [account]) => Ok(AccountCommand::Show {
            account: (*account).to_owned(),
        }),
        _ => Err(CommandError::AccountUsage),
    }
}

fn parse_days(typed: &str) -> Result<NonZeroU32, CommandError> {
    typed.parse().map_err(|_| CommandError::BadDays {
        typed: typed.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Command, CommandError> {
        parse_command(line).expect("the line asks for something")
    }

    fn account(name: &str) -> String {
        name.to_owned()
    }

    #[test]
    fn knows_every_command() {
        let parsed: Vec<_> = ["worlds", "status", "reload", "help", "quit"].map(parse_command).into();
        let expected = [
            Command::Worlds,
            Command::Status,
            Command::Reload,
            Command::Help,
            Command::Quit,
        ];
        assert_eq!(parsed, expected.map(|command| Some(Ok(command))));
    }

    #[test]
    fn knows_every_account_command() {
        let days = NonZeroU32::new(7);
        assert_eq!(
            [
                parsed("account create Test"),
                parsed("account password Test"),
                parsed("account ban Test"),
                parsed("account ban Test 7"),
                parsed("account unban Test"),
                parsed("ACCOUNT  Show   Test"),
            ],
            [
                Ok(Command::Account(AccountCommand::Create {
                    account: account("Test")
                })),
                Ok(Command::Account(AccountCommand::Password {
                    account: account("Test")
                })),
                Ok(Command::Account(AccountCommand::Ban {
                    account: account("Test"),
                    days: None
                })),
                Ok(Command::Account(AccountCommand::Ban {
                    account: account("Test"),
                    days
                })),
                Ok(Command::Account(AccountCommand::Unban {
                    account: account("Test")
                })),
                Ok(Command::Account(AccountCommand::Show {
                    account: account("Test")
                })),
            ]
        );
    }

    #[test]
    fn names_what_a_command_lacks() {
        for (line, expected) in [
            ("account", "account create <account>"),
            ("account create", "account create <account>"),
            ("account show Test extra", "account show <account>"),
            ("account delete Test", "account unban <account>"),
        ] {
            let message = parsed(line).expect_err("the line lacks something").to_string();
            assert!(message.contains(expected), "{line}: {message}");
        }
    }

    #[test]
    fn a_ban_needs_a_whole_number_of_days() {
        for typed in ["0", "-3", "two", "1.5"] {
            let message = parsed(&format!("account ban Test {typed}"))
                .expect_err("not a number of days")
                .to_string();
            assert!(
                message.contains(&format!("`{typed}`")) && message.contains(BAN_USAGE),
                "{message}"
            );
        }
    }

    #[test]
    fn the_list_names_every_command() {
        for command in COMMANDS {
            let line = if command.name == "account" {
                "account show a"
            } else {
                command.name
            };
            assert!(matches!(parse_command(line), Some(Ok(_))), "{}", command.name);
        }
        assert_eq!(COMMANDS.len(), 6);
    }

    #[test]
    fn ignores_extra_spaces_and_case() {
        assert_eq!(parse_command("   Reload  \t"), Some(Ok(Command::Reload)));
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

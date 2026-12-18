//! The commands typed in the console of `mu-login`, and the help that lists them.

use std::num::NonZeroU32;

use runtime::CommandSpec;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Worlds,
    Status,
    #[cfg(feature = "panel")]
    Panel,
    Reload,
    Account(AccountCommand),
    RestoreCharacter {
        name: String,
    },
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
    #[error("usage:\n{}", account_usages())]
    AccountUsage,
    #[cfg(feature = "panel")]
    #[error("usage: panel")]
    PanelUsage,
    #[error("usage: {}", CHARACTER_RESTORE.usage())]
    CharacterUsage,
    #[error("`{typed}` is not a number of days, 1 or more; usage: {}", ACCOUNT_BAN.usage())]
    BadDays { typed: String },
}

const ACCOUNT_BAN: CommandSpec = CommandSpec {
    name: "account ban",
    arguments: "<account> [days]",
    summary: "Ban an account. Omit days to ban until lifted.",
    example: "account ban Nora 7",
};

const CHARACTER_RESTORE: CommandSpec = CommandSpec {
    name: "character restore",
    arguments: "<name>",
    summary: "Restore a deleted character to its account.",
    example: "character restore Nora",
};

pub const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        name: "worlds",
        arguments: "",
        summary: "List the worlds and their state.",
        example: "worlds",
    },
    CommandSpec {
        name: "status",
        arguments: "",
        summary: "Show connections, closure reasons and lost log lines.",
        example: "status",
    },
    #[cfg(feature = "panel")]
    CommandSpec {
        name: "panel",
        arguments: "",
        summary: "Watch live world list requests and selections.",
        example: "panel",
    },
    CommandSpec {
        name: "reload",
        arguments: "",
        summary: "Read the configuration file again.",
        example: "reload",
    },
    CommandSpec {
        name: "account create",
        arguments: "<account>",
        summary: "Create an account. The password and personal code are prompted for privately.",
        example: "account create Nora",
    },
    CommandSpec {
        name: "account show",
        arguments: "<account>",
        summary: "Show an account and its ban status.",
        example: "account show Nora",
    },
    CommandSpec {
        name: "account password",
        arguments: "<account>",
        summary: "Change an account password. The new password is prompted for privately.",
        example: "account password Nora",
    },
    ACCOUNT_BAN,
    CommandSpec {
        name: "account unban",
        arguments: "<account>",
        summary: "Lift an account ban.",
        example: "account unban Nora",
    },
    CHARACTER_RESTORE,
    CommandSpec {
        name: "help",
        arguments: "",
        summary: "List commands and their usage.",
        example: "help",
    },
    CommandSpec {
        name: "quit",
        arguments: "",
        summary: "Stop the server.",
        example: "quit",
    },
];

fn account_usages() -> String {
    COMMANDS
        .iter()
        .filter(|command| command.name.starts_with("account "))
        .map(|command| format!("  {}", command.usage()))
        .collect::<Vec<_>>()
        .join("\n")
}

/// `None` for a blank line, which asks for nothing.
pub fn parse_command(line: &str) -> Option<Result<Command, CommandError>> {
    let (word, arguments) = split_first_word(line.trim());
    if word.is_empty() {
        return None;
    }
    Some(match word.to_ascii_lowercase().as_str() {
        "worlds" => Ok(Command::Worlds),
        "status" => Ok(Command::Status),
        #[cfg(feature = "panel")]
        "panel" if arguments.is_empty() => Ok(Command::Panel),
        #[cfg(feature = "panel")]
        "panel" => Err(CommandError::PanelUsage),
        "reload" => Ok(Command::Reload),
        "account" => parse_account(arguments).map(Command::Account),
        "character" => parse_character(arguments),
        "help" => Ok(Command::Help),
        "quit" => Ok(Command::Quit),
        _ => Err(CommandError::Unknown(word.to_owned())),
    })
}

fn split_first_word(line: &str) -> (&str, &str) {
    let (word, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    (word, rest.trim_start())
}

fn parse_character(arguments: &str) -> Result<Command, CommandError> {
    let (action, name) = split_first_word(arguments);
    if action.eq_ignore_ascii_case("restore") && !name.is_empty() {
        Ok(Command::RestoreCharacter { name: name.to_owned() })
    } else {
        Err(CommandError::CharacterUsage)
    }
}

fn parse_account(arguments: &str) -> Result<AccountCommand, CommandError> {
    let arguments: Vec<_> = arguments.split_whitespace().collect();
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
    fn shows_account_usages_in_help_order() {
        let help = runtime::help_text(COMMANDS);
        let usages: Vec<_> = help
            .lines()
            .filter(|line| line.starts_with("account "))
            .map(|line| line.split_once("   ").unwrap().0)
            .collect();
        for line in [
            "account",
            "account create",
            "account show Test extra",
            "account delete Test",
        ] {
            let message = parsed(line).expect_err("the line lacks something").to_string();
            let (heading, usages_in_error) = message.split_once('\n').unwrap();
            assert_eq!(heading, "usage:");
            let usages_in_error: Vec<_> = usages_in_error.lines().map(str::trim).collect();
            assert_eq!(usages_in_error, usages, "{line}: {message}");
        }
    }

    #[test]
    fn a_ban_needs_a_whole_number_of_days() {
        for typed in ["0", "-3", "two", "1.5"] {
            let message = parsed(&format!("account ban Test {typed}"))
                .expect_err("not a number of days")
                .to_string();
            assert!(
                message.contains(&format!("`{typed}`")) && message.contains("account ban <account> [days]"),
                "{message}"
            );
        }
    }

    #[test]
    fn help_lists_its_own_command_usages() {
        let help = runtime::help_text(COMMANDS);
        for name in ["worlds", "status", "reload", "help", "quit"] {
            assert!(help.lines().any(|line| line.starts_with(&format!("{name} "))), "{help}");
        }
        assert!(help.contains("account create <account>"), "{help}");
        assert!(help.contains("account show <account>"), "{help}");
        assert!(help.contains("account password <account>"), "{help}");
        assert!(help.contains("account ban <account> [days]"), "{help}");
        assert!(help.contains("account unban <account>"), "{help}");
        assert!(!help.contains("shutdown"), "{help}");
    }

    #[test]
    fn help_explains_what_an_account_ban_does() {
        let help = runtime::help_text(COMMANDS);
        let ban = help.lines().find(|line| line.starts_with("account ban ")).unwrap();
        assert!(ban.ends_with("Ban an account. Omit days to ban until lifted."), "{ban}");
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

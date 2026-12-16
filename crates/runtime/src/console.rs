use tokio::io::{AsyncBufRead, AsyncBufReadExt};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Worlds,
    Status,
    Reload,
    Help,
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown command `{0}`; type `help`")]
pub struct UnknownCommand(pub String);

/// `None` for a blank line, which asks for nothing.
pub fn parse_command(line: &str) -> Option<Result<Command, UnknownCommand>> {
    let word = line.split_whitespace().next()?;
    Some(match word.to_ascii_lowercase().as_str() {
        "worlds" => Ok(Command::Worlds),
        "status" => Ok(Command::Status),
        "reload" => Ok(Command::Reload),
        "help" => Ok(Command::Help),
        "quit" => Ok(Command::Quit),
        _ => Err(UnknownCommand(word.to_owned())),
    })
}

/// Sends what is typed until the input ends, as it does when the program runs as a service.
pub async fn read_commands(input: impl AsyncBufRead + Unpin, commands: mpsc::Sender<Result<Command, UnknownCommand>>) {
    let mut lines = input.lines();
    while let Ok(Some(line)) = lines.next_line().await {
        let Some(command) = parse_command(&line) else { continue };
        if commands.send(command).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn ignores_extra_spaces_and_case() {
        assert_eq!(parse_command("   Reload  \t"), Some(Ok(Command::Reload)));
    }

    #[test]
    fn names_an_unknown_command() {
        assert_eq!(parse_command("reboot now"), Some(Err(UnknownCommand("reboot".into()))));
    }

    #[test]
    fn a_blank_line_asks_for_nothing() {
        assert_eq!(parse_command("  \t "), None);
    }

    #[tokio::test]
    async fn reads_one_command_per_line_until_the_input_ends() {
        let (sender, mut received) = mpsc::channel(8);
        read_commands(&b"status\n\nfoo\nquit"[..], sender).await;
        let mut commands = Vec::new();
        while let Some(command) = received.recv().await {
            commands.push(command);
        }
        assert_eq!(
            commands,
            [
                Ok(Command::Status),
                Err(UnknownCommand("foo".into())),
                Ok(Command::Quit)
            ]
        );
    }
}

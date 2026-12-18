use std::future::{Future, pending};
use std::pin::Pin;
use std::time::Duration;

use storage::Database;

use super::{Command, Registration, Reply, command};

pub(super) enum Request {
    Execute(Command),
    Respond(Reply),
}

pub(super) enum Confirmation {
    Idle,
    Checking(Pin<Box<dyn Future<Output = (Command, bool)> + Send>>),
    Waiting(Command),
}

impl Confirmation {
    pub(super) fn request(&mut self, line: &str, interactive_limit: Option<Duration>, database: &Database) -> Request {
        if let Self::Waiting(command) = std::mem::replace(self, Self::Idle) {
            return if line.trim() == "confirm" {
                Request::Execute(command)
            } else {
                Request::Respond(Reply::Answer("shutdown cancelled".into()))
            };
        }
        let command = match command::parse_command(line) {
            Some(Ok(command)) => command,
            Some(Err(error)) => return Request::Respond(Reply::Answer(error.to_string())),
            None => return Request::Respond(Reply::Nothing),
        };
        if !interactive_limit.is_some_and(|limit| starts_shutdown(&command, limit)) {
            return Request::Execute(command);
        }

        // A cut can precede the first failed renewal. Keep servicing admissions during the check.
        let database = database.clone();
        *self = Self::Checking(Box::pin(async move {
            let reachable = database.check_connection().await.is_ok();
            (command, reachable)
        }));
        Request::Respond(Reply::Continue)
    }

    pub(super) async fn checked(&mut self, registration: &tokio::sync::watch::Receiver<Registration>) -> Request {
        let Self::Checking(check) = self else {
            return pending().await;
        };
        let (command, reachable) = check.await;
        if reachable
            && !matches!(
                *registration.borrow(),
                Registration::Unreachable | Registration::Refused
            )
        {
            *self = Self::Idle;
            return Request::Execute(command);
        }
        *self = Self::Waiting(command);
        Request::Respond(Reply::Prompt(
            "Cannot verify database access. Shutting down may lose unsaved progress.\n\
             Type `confirm` to proceed. Any other input cancels shutdown."
                .into(),
        ))
    }
}

fn starts_shutdown(command: &Command, limit: Duration) -> bool {
    match command {
        Command::Quit | Command::Shutdown { after: None } => true,
        Command::Shutdown { after: Some(after) } => *after <= limit,
        _ => false,
    }
}

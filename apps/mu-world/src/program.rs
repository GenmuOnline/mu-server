//! Wires the configuration, the console and the world's registration together.

use std::path::PathBuf;
use std::time::Duration;

use runtime::{Console, Lines};
use storage::{Database, PoolLimits, StorageError};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::command::{self, Command};
use crate::config::{self, Config, ConfigError};
use crate::countdown::Countdown;
use crate::registry::{Outcome, Presence, Registration, Registry};
use crate::report::{self, WorldState};

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Log(#[from] runtime::LogError),
    #[error("the variable `{variable}` that holds the database address is not set")]
    DatabaseAddressMissing { variable: String },
    #[error("the database is not ready: {0}")]
    Database(#[from] StorageError),
    #[error("the world cannot be announced: {0}")]
    Announcement(StorageError),
}

const PROGRAM: &str = "mu-world";

struct Program {
    config: Config,
    log: runtime::LogGuard,
    registration: watch::Receiver<Registration>,
    presence: watch::Receiver<Presence>,
}

enum Reply {
    Nothing,
    Answer(String),
    Stop(StopReason),
}

#[derive(Debug, PartialEq, Eq)]
enum StopReason {
    Quit,
    Shutdown,
    Signal,
    Replaced,
    Refused(StorageError),
    RegistryFailed,
}

impl StopReason {
    /// The registry task ended by itself, so there is nothing to wait for.
    fn registry_is_done(&self) -> bool {
        matches!(self, Self::Replaced | Self::Refused(_) | Self::RegistryFailed)
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Shutdown => "shutdown",
            Self::Signal => "signal",
            Self::Replaced => "replaced",
            Self::Refused(_) => "refused",
            Self::RegistryFailed => "registry failed",
        }
    }

    /// Only a refused world ends with an error: it was never listed, so whoever started it must look.
    fn into_result(self) -> Result<(), StartError> {
        match self {
            Self::Refused(refusal) => Err(StartError::Announcement(refusal)),
            _ => Ok(()),
        }
    }
}

/// Runs until it is asked to stop, another `mu-world` takes its number or the database refuses the world.
pub async fn run(config_path: PathBuf) -> Result<(), StartError> {
    let config = config::load(&config_path)?;
    let (console, log) = open_console_and_log(&config)?;
    let database = open_database(&config).await?;
    announce_help();
    let shutdown = CancellationToken::new();
    let (registration, presence, mut registry) = start_registering(&config, database, shutdown.clone());
    let program = Program {
        config,
        log,
        registration,
        presence,
    };
    let mut lines = console.start();
    let reason = program.wait_for_a_reason(&mut lines, &mut registry).await;
    stop(&reason, &shutdown, registry).await;
    lines.close();
    reason.into_result()
}

/// The world leaves the table before the program ends.
async fn stop(reason: &StopReason, shutdown: &CancellationToken, registry: JoinHandle<Outcome>) {
    announce_stopping(reason);
    shutdown.cancel();
    if !reason.registry_is_done() {
        let _ = registry.await;
    }
    announce_stopped();
}

fn announce_stopping(reason: &StopReason) {
    info!(reason = reason.name(), "stopping");
}

fn announce_stopped() {
    info!("stopped");
}

fn announce_help() {
    info!("type `help` for the commands");
}

fn open_console_and_log(config: &Config) -> Result<(Console, runtime::LogGuard), StartError> {
    let console = Console::standard(
        command::COMMANDS,
        PROGRAM,
        &runtime::ConsoleSettings::from(&config.console),
    );
    let log = runtime::start_logging(PROGRAM, &runtime::LogSettings::from(&config.log), &console.log_sink())?;
    Ok((console, log))
}

/// Fails at once when the database is not there: a world that cannot be listed would only look alive.
async fn open_database(config: &Config) -> Result<Database, StartError> {
    let variable = &config.database.url_env;
    let url = std::env::var(variable).map_err(|_| StartError::DatabaseAddressMissing {
        variable: variable.clone(),
    })?;
    let database = Database::connect(&url, PoolLimits::from(&config.database)).await?;
    database.migrate().await?;
    Ok(database)
}

type Registering = (
    watch::Receiver<Registration>,
    watch::Receiver<Presence>,
    JoinHandle<Outcome>,
);

fn start_registering(config: &Config, database: Database, shutdown: CancellationToken) -> Registering {
    let (registration, registration_seen) = watch::channel(Registration::Waiting);
    // Nothing takes players yet, so the receiver keeps this value after its sender is gone.
    let (_, presence) = watch::channel(Presence::CLOSED);
    let registry = Registry {
        database,
        world: config.into(),
        settings: (&config.registry).into(),
        presence: presence.clone(),
        registration,
    };
    (registration_seen, presence, tokio::spawn(registry.run(shutdown)))
}

impl Program {
    async fn wait_for_a_reason(&self, lines: &mut Lines, registry: &mut JoinHandle<Outcome>) -> StopReason {
        // Listening for the whole loop, so a signal that arrives during a command is not lost.
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        let mut countdown = Countdown::new(self.config.shutdown.longest_countdown());
        loop {
            let line = tokio::select! {
                () = &mut termination => return StopReason::Signal,
                ended = &mut *registry => return stop_for(ended),
                () = countdown.finished() => return StopReason::Shutdown,
                line = lines.next() => line,
            };
            match self.handle(&line, &mut countdown) {
                Reply::Stop(reason) => return reason,
                Reply::Answer(text) => lines.answer(Some(text)),
                Reply::Nothing => lines.answer(None),
            }
        }
    }

    fn handle(&self, line: &str, countdown: &mut Countdown) -> Reply {
        match command::parse_command(line) {
            Some(Ok(command)) => self.execute(command, countdown),
            Some(Err(problem)) => Reply::Answer(problem.to_string()),
            None => Reply::Nothing,
        }
    }

    fn execute(&self, command: Command, countdown: &mut Countdown) -> Reply {
        match command {
            Command::Status => Reply::Answer(self.status(countdown)),
            Command::Shutdown { after: None } | Command::Quit => Reply::Stop(StopReason::Quit),
            Command::Shutdown { after: Some(after) } => start_countdown(countdown, after),
            Command::Help => Reply::Answer(runtime::help_text(command::COMMANDS)),
        }
    }

    fn status(&self, countdown: &Countdown) -> String {
        report::describe_status(&WorldState {
            world: &self.config.world,
            listen: self.config.client.listen,
            registration: *self.registration.borrow(),
            presence: *self.presence.borrow(),
            stopping_in: countdown.remaining(),
            lost_log_lines: self.log.lost_lines(),
        })
    }
}

fn start_countdown(countdown: &mut Countdown, after: Duration) -> Reply {
    match countdown.start(after) {
        Ok(()) => {
            info!(seconds = after.as_secs(), "the world stops after the countdown");
            Reply::Answer(format!("stopping in {} s", after.as_secs()))
        }
        Err(too_long) => Reply::Answer(format!(
            "{too_long} (shutdown.longest_countdown_seconds); `quit` stops at once"
        )),
    }
}

fn stop_for(ended: Result<Outcome, tokio::task::JoinError>) -> StopReason {
    match ended {
        Ok(Outcome::Replaced) => StopReason::Replaced,
        Ok(Outcome::Refused(refusal)) => StopReason::Refused(refusal),
        // Only a stop request ends it with `Stopped`, and nobody asked yet.
        Ok(Outcome::Stopped) | Err(_) => StopReason::RegistryFailed,
    }
}

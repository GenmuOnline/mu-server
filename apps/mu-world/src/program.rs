//! Starts the game after registration and retires it after the last connection.

use crate::session::GameServices;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use runtime::{Console, Lines};
use storage::{Database, PoolLimits, StorageError};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::command::{self, Command};
use crate::config::{self, Config, ConfigError};
use crate::countdown::Countdown;
use crate::registry::{Outcome, Presence, Registration, Registry};
use crate::report::{self, WorldState};
use crate::server::Server;
use crate::simulation::Simulation;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error("cannot compile the character name pattern: {0}")]
    CharacterPattern(#[from] regex::Error),
    #[error(transparent)]
    Log(#[from] runtime::LogError),
    #[error(transparent)]
    Generation(#[from] config::GenerationError),
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: std::net::SocketAddr,
        source: std::io::Error,
    },
    #[error("the world thread stopped unexpectedly")]
    WorldStopped,
    #[error("the registry stopped unexpectedly")]
    RegistryStopped,
    #[error("cannot clean up the world: {0}")]
    Cleanup(StorageError),
    #[error("could not finish shutdown within {0} seconds")]
    ShutdownTimeout(u64),
    #[error("the variable `{variable}` that holds the database address is not set")]
    DatabaseAddressMissing { variable: String },
    #[error("the database is not ready: {0}")]
    Database(#[from] StorageError),
    #[error("the world cannot be announced: {0}")]
    Announcement(StorageError),
}

const PROGRAM: &str = "mu-world";

struct Program<'a> {
    config: Config,
    database: Database,
    game: Arc<GameServices>,
    log: &'a runtime::LogGuard,
    registration: watch::Receiver<Registration>,
    owner: oneshot::Receiver<storage::RunId>,
    presence: watch::Sender<Presence>,
    simulation: Simulation,
    server: Option<Server>,
}

enum Reply {
    Continue,
    Nothing,
    Answer(String),
    Stop(StopReason),
}

impl Reply {
    fn respond(self, lines: &mut Lines) -> Option<StopReason> {
        match self {
            Self::Stop(reason) => return Some(reason),
            Self::Answer(text) => lines.answer(Some(text)),
            Self::Nothing => lines.answer(None),
            Self::Continue => {}
        }
        None
    }
}

#[derive(Debug)]
enum StopReason {
    Quit,
    Shutdown,
    Signal,
    Replaced,
    Refused(StorageError),
    RegistryFailed,
    WorldStopped,
    Listen(std::net::SocketAddr, std::io::Error),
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
            Self::WorldStopped => "world thread stopped",
            Self::Listen(_, _) => "cannot listen",
        }
    }

    fn into_result(self) -> Result<(), StartError> {
        match self {
            Self::Refused(refusal) => Err(StartError::Announcement(refusal)),
            Self::RegistryFailed => Err(StartError::RegistryStopped),
            Self::WorldStopped => Err(StartError::WorldStopped),
            Self::Listen(address, source) => Err(StartError::Listen { address, source }),
            _ => Ok(()),
        }
    }
}

/// Runs until it is asked to stop, another `mu-world` takes its number or the database refuses the world.
pub async fn run(config_path: PathBuf) -> Result<(), StartError> {
    let config = config::load(&config_path)?;
    let mut generation = config.load_generation()?;
    let (console, log) = open_console_and_log(&config)?;
    let database = open_database(&config).await?;
    let simulation = Simulation::start(&config, &mut generation);
    let game = Arc::new(GameServices::new(
        &config,
        &generation,
        database.clone(),
        simulation.handle.clone(),
    )?);
    announce_help();
    let shutdown = CancellationToken::new();
    let (registration, owner, presence, mut registry) = start_registering(&config, database.clone(), shutdown.clone());
    let timeout = config.shutdown.timeout_seconds.get();
    let mut program = Program {
        game,
        simulation,
        server: None,
        owner,
        database,
        config,
        log: &log,
        registration,
        presence,
    };
    let mut lines = console.start();
    let reason = program.wait_for_a_reason(&mut lines, &mut registry).await;
    announce_stopping(&reason);
    let stopped = tokio::time::timeout(Duration::from_secs(timeout), program.stop(&reason, registry, &shutdown)).await;
    shutdown.cancel();
    let stopped = stopped.map_err(|_| StartError::ShutdownTimeout(timeout)).flatten();
    if stopped.is_ok() {
        announce_stopped();
    }
    lines.close();
    stopped?;
    reason.into_result()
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
    oneshot::Receiver<storage::RunId>,
    watch::Sender<Presence>,
    JoinHandle<Outcome>,
);

fn start_registering(config: &Config, database: Database, shutdown: CancellationToken) -> Registering {
    let (registration, registration_seen) = watch::channel(Registration::Waiting);
    let (presence, updates) = watch::channel(Presence::CLOSED);
    let registry = Registry {
        database,
        world: config.into(),
        settings: (&config.registry).into(),
        presence: updates,
        registration,
    };
    let (ready, owner) = oneshot::channel();
    let task = tokio::spawn(registry.run_with_owner(shutdown, move |run| {
        let _ = ready.send(run);
    }));
    (registration_seen, owner, presence, task)
}

impl Program<'_> {
    async fn wait_for_a_reason(&mut self, lines: &mut Lines, registry: &mut JoinHandle<Outcome>) -> StopReason {
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        let mut countdown = Countdown::new(self.config.shutdown.longest_countdown());
        let mut count = self.simulation.handle.subscribe_player_count();
        loop {
            let reply = tokio::select! {
                () = &mut termination => return StopReason::Signal,
                ended = &mut *registry => return stop_for(ended),
                reply = self.next_reply(lines, &mut countdown, &mut count) => reply,
            };
            if let Some(reason) = reply.respond(lines) {
                return reason;
            }
        }
    }

    async fn next_reply(
        &mut self,
        lines: &mut Lines,
        countdown: &mut Countdown,
        count: &mut watch::Receiver<u32>,
    ) -> Reply {
        tokio::select! {
            seconds = countdown.next_notice(self.config.shutdown.notice_last_seconds) => self.notify_or_stop(seconds),
            changed = count.changed() => self.update_count(changed, count),
            Ok(()) = self.registration.changed(), if self.server.is_none() && countdown.remaining().is_none() => {
                self.open_if_registered().await
            }
            line = lines.next() => self.handle(&line, countdown).await,
        }
    }

    fn update_count(&self, changed: Result<(), watch::error::RecvError>, count: &mut watch::Receiver<u32>) -> Reply {
        if changed.is_err() {
            return Reply::Stop(StopReason::WorldStopped);
        }
        // The simulation reports its liveness. Admission also counts players in character selection.
        count.borrow_and_update();
        Reply::Continue
    }

    fn notify_or_stop(&self, seconds: Option<u64>) -> Reply {
        let Some(seconds) = seconds else {
            return Reply::Stop(StopReason::Shutdown);
        };
        self.announce_countdown(seconds);
        Reply::Continue
    }

    async fn open_if_registered(&mut self) -> Reply {
        if *self.registration.borrow_and_update() != Registration::Registered {
            return Reply::Continue;
        }
        let Ok(run) = self.owner.try_recv() else {
            return Reply::Stop(StopReason::RegistryFailed);
        };
        match Server::start(
            self.presence.clone(),
            &self.config,
            self.database.clone(),
            (self.simulation.handle.clone(), run),
            self.game.clone(),
        )
        .await
        {
            Ok(server) => {
                self.server = Some(server);
                self.presence.send_modify(|current| current.is_accepting_players = true);
                Reply::Continue
            }
            Err(error) => Reply::Stop(StopReason::Listen(self.config.client.listen, error)),
        }
    }

    fn announce_countdown(&self, seconds: u64) {
        if let Some(server) = &self.server {
            server.announce(&self.config.shutdown.notice, seconds, self.config.client.text_encoding);
        }
    }

    async fn stop(
        mut self,
        reason: &StopReason,
        registry: JoinHandle<Outcome>,
        shutdown: &CancellationToken,
    ) -> Result<(), StartError> {
        self.presence.send_replace(Presence::CLOSED);
        if let Some(server) = self.server.take() {
            server.stop().await;
        }
        self.simulation.stop().await;
        shutdown.cancel();
        if reason.registry_is_done() {
            return Ok(());
        }
        match registry.await {
            Ok(Outcome::Stopped | Outcome::Replaced) => Ok(()),
            Ok(Outcome::CleanupFailed(problem)) => Err(StartError::Cleanup(problem)),
            Ok(Outcome::Refused(problem)) => Err(StartError::Announcement(problem)),
            Err(_) => Err(StartError::RegistryStopped),
        }
    }

    async fn handle(&mut self, line: &str, countdown: &mut Countdown) -> Reply {
        match command::parse_command(line) {
            Some(Ok(command)) => self.execute(command, countdown).await,
            Some(Err(problem)) => Reply::Answer(problem.to_string()),
            None => Reply::Nothing,
        }
    }

    async fn execute(&mut self, command: Command, countdown: &mut Countdown) -> Reply {
        match command {
            Command::Status => Reply::Answer(self.status(countdown)),
            Command::Players => Reply::Answer(self.players()),
            Command::Shutdown { after: None } | Command::Quit => Reply::Stop(StopReason::Quit),
            Command::Shutdown { after: Some(after) } => self.start_countdown(countdown, after).await,
            Command::Help => Reply::Answer(runtime::help_text(command::COMMANDS)),
        }
    }

    fn players(&self) -> String {
        let names = self.simulation.handle.players();
        let mut lines = vec![format!("players: {} of {}", names.len(), self.config.world.max_players)];
        lines.extend(names);
        lines.join("\n")
    }

    async fn start_countdown(&mut self, countdown: &mut Countdown, after: Duration) -> Reply {
        if let Err(too_long) = countdown.start(after) {
            return Reply::Answer(format!(
                "{too_long} (shutdown.longest_countdown_seconds); `quit` stops at once"
            ));
        }
        self.presence
            .send_modify(|current| current.is_accepting_players = false);
        if let Some(server) = &mut self.server {
            server.stop_accepting().await;
            self.announce_countdown(after.as_secs());
        }
        info!(seconds = after.as_secs(), "the world stops after the countdown");
        Reply::Answer(format!("stopping in {} s", after.as_secs()))
    }

    fn status(&self, countdown: &Countdown) -> String {
        let status = report::describe_status(&WorldState {
            world: &self.config.world,
            listen: self.config.client.listen,
            registration: *self.registration.borrow(),
            presence: *self.presence.borrow(),
            stopping_in: countdown.remaining(),
            lost_log_lines: self.log.lost_lines(),
        });
        let Some(server) = &self.server else { return status };
        let cuts = server.presence.counts();
        format!(
            "{status}\nsessions: {} left, {} reconnected, {} expired, {} replaced",
            cuts.left, cuts.reconnected, cuts.expired, cuts.replaced
        )
    }
}

fn stop_for(ended: Result<Outcome, tokio::task::JoinError>) -> StopReason {
    match ended {
        Ok(Outcome::Replaced) => StopReason::Replaced,
        Ok(Outcome::Refused(refusal)) => StopReason::Refused(refusal),
        // Only a stop request ends it with `Stopped`, and nobody asked yet.
        Ok(Outcome::Stopped | Outcome::CleanupFailed(_)) | Err(_) => StopReason::RegistryFailed,
    }
}

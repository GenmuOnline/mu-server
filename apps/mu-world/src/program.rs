//! Starts the game after registration and retires it after the last connection.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use content::Generation;
use runtime::{Console, Lines, Stats};
use storage::{Database, PoolLimits, Population, StorageError};
use tokio::sync::{oneshot, watch};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::info;

use crate::command::{self, Command};
use crate::config::{self, Config, ConfigError};
use crate::countdown::Countdown;
use crate::preparation::PreparedWorld;
use crate::registry::{Outcome, Presence, Registration, Registry};
use crate::report::{self, WorldState};
use crate::server::Server;
use crate::session::{GameServices, Services, SessionRules};
use crate::simulation::Simulation;
use crate::supervision::{Failure, watch_world};

mod admission;
use admission::Admission;
mod catalog;
mod confirmation;
use confirmation::{Confirmation, Request};
mod panel;
mod reload;
use panel::WorldPanel;
use reload::Reloads;
mod vip;
use vip::{VipConsole, wait_vip_job};

// The migrations publish its first revision, so finding none means the database is wrong.
const SEEDED_GENERATION: &str = "season-1";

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
    #[error("generation {SEEDED_GENERATION} has no published population in the database")]
    MissingPopulation,
    #[error("cannot activate population revision {revision}: {SEEDED_GENERATION} needs species and spawn areas")]
    EmptyPopulation { revision: i64 },
    #[error("cannot activate population revision {revision}: {source}")]
    Population {
        revision: i64,
        source: content::ContentError,
    },
    #[error("cannot configure {0}")]
    GameRules(String),
    #[error("cannot start the world thread: {0}")]
    WorldThread(#[source] std::io::Error),
    #[error("cannot start the watchdog: {0}")]
    Watchdog(#[source] std::io::Error),
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: std::net::SocketAddr,
        source: std::io::Error,
    },
    #[error(transparent)]
    Failure(#[from] Failure),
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
    #[error("the database schema is not ready: {0}")]
    Schema(#[from] ::config::SchemaUpdateError),
    #[error("the item catalog cannot be used with the shared database: {0}")]
    InventoryCatalog(#[from] storage::InventoryCatalogError),
    #[error("the skill catalog cannot be used with the shared database: {0}")]
    SavedSkill(#[from] catalog::SavedSkillError),
    #[error("the world cannot be announced: {0}")]
    Announcement(StorageError),
}

const PROGRAM: &str = "mu-world";

struct Program<'a> {
    config: Config,
    database: Database,
    vip: Arc<content::VipCatalog>,
    vip_job: Option<JoinHandle<String>>,
    vip_grant_pending: bool,
    game: Arc<GameServices>,
    log: &'a runtime::LogGuard,
    registration: watch::Receiver<Registration>,
    admission: Admission,
    owner: oneshot::Receiver<storage::RunId>,
    presence: watch::Sender<Presence>,
    simulation: Simulation,
    server: Option<Server>,
    connections: Stats,
    reloads: Reloads,
    /// What the countdown closed and has not answered yet.
    closed_reload: Option<String>,
    /// A piped line that has to wait for the VIP order ahead of it.
    held: Option<String>,
}

enum Reply {
    Continue,
    Nothing,
    Answer(String),
    Prompt(String),
    Panel(WorldPanel),
    Stop(StopReason),
}

impl Reply {
    fn respond(self, lines: &mut Lines) -> Option<StopReason> {
        match self {
            Self::Stop(reason) => return Some(reason),
            Self::Answer(text) => lines.answer(Some(text)),
            Self::Prompt(question) => lines.prompt(question),
            Self::Panel(panel) => lines.show_panel(move || panel.read()),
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
    Crash(Failure),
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
            Self::Crash(_) => "failure",
            Self::Listen(_, _) => "cannot listen",
        }
    }

    fn into_result(self) -> Result<(), StartError> {
        match self {
            Self::Refused(refusal) => Err(StartError::Announcement(refusal)),
            Self::RegistryFailed => Err(StartError::RegistryStopped),
            Self::Replaced => Err(Failure::Replaced.into()),
            Self::Crash(failure) => Err(failure.into()),
            Self::Listen(address, source) => Err(StartError::Listen { address, source }),
            _ => Ok(()),
        }
    }
}

/// The editor declarations of the configured generation, without opening or running anything.
pub fn muna_types(config_path: &Path) -> Result<String, StartError> {
    let config = config::load(config_path)?;
    let content = config.read_content()?;
    if let Some(settings) = &content.muna {
        crate::muna::check_api(settings).map_err(|error| config.muna_closed(error))?;
    }
    Ok(crate::muna::declarations(&content.generation))
}

/// Runs until it is asked to stop, another `mu-world` takes its number or the database refuses the world.
pub async fn run(config_path: PathBuf) -> Result<(), StartError> {
    let config = config::load(&config_path)?;
    let PreparedWorld {
        mut generation,
        rules,
        startup,
    } = PreparedWorld::of(&config)?;
    let (console, log) = open_console_and_log(&config)?;
    let database = database_for(&config, &mut generation).await?;
    let (simulation, watch) = start_world(&config, &mut generation, &rules)?;
    let game = Arc::new(GameServices::new(
        &config,
        &generation,
        database.clone(),
        simulation.handle.clone(),
        rules,
    )?);
    announce_help();
    let shutdown = CancellationToken::new();
    let (registration, owner, presence, admission, mut registry) =
        start_registering(&config, database.clone(), shutdown.clone());

    let mut program = Program {
        vip: Arc::new(std::mem::take(&mut generation.vip)),
        vip_job: None,
        vip_grant_pending: false,
        reloads: Reloads::new(startup, game.published(), simulation.handle.clone()),
        game,
        closed_reload: None,
        held: None,
        simulation,
        server: None,
        connections: Stats::default(),
        owner,
        database,
        config,
        log: &log,
        registration,
        presence,
        admission,
    };
    let mut lines = console.start();
    let reason = program.wait_for_a_reason(&mut lines, &mut registry, watch).await;
    announce_stopping(&reason);
    lines.stop_prompting();
    program.report_reload(&reason, &mut lines);
    let timeout = Duration::from_secs(match reason {
        StopReason::Crash(_) | StopReason::RegistryFailed => program.config.supervision.crash_drain_seconds.get(),
        _ => program.config.shutdown.timeout_seconds.get(),
    });
    let stopped = program.stop_with_deadline(&reason, registry, &shutdown, timeout).await;
    shutdown.cancel();
    if stopped.is_ok() {
        announce_stopped();
    }
    lines.close();
    stopped?;
    reason.into_result()
}

/// The simulation and the watchdog that ends the program when it stops turning.
fn start_world(
    config: &Config,
    generation: &mut Generation,
    rules: &SessionRules,
) -> Result<(Simulation, impl Future<Output = Failure> + use<>), StartError> {
    let simulation = Simulation::start(config, generation, rules.experience_rule()).map_err(StartError::WorldThread)?;
    let limit = Duration::from_secs(config.supervision.watchdog_seconds.get());
    let watch = watch_world(simulation.handle.clone(), limit).map_err(StartError::Watchdog)?;
    Ok((simulation, watch))
}

fn announce_stopping(reason: &StopReason) {
    if let StopReason::Crash(failure) = reason {
        announce_failure(*failure);
    }
    info!(reason = reason.name(), "stopping");
}

fn announce_failure(failure: Failure) {
    tracing::error!(%failure, "stopping after a failure");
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
    )
    .with_panel_history();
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
    ::config::bring_up_to_date(&database, config.database.schema_updates, ::config::When::AtStart).await?;
    Ok(database)
}

/// The database with its population in `generation` and the catalog of this world registered.
async fn database_for(config: &Config, generation: &mut Generation) -> Result<Database, StartError> {
    let database = open_database(config).await?;
    load_population(&database, generation, &config.world.generation).await?;
    config.check_monster_death_rules(generation)?;
    // Before registering, so that a refused start leaves the database as it was.
    catalog::check_saved_skills(
        &database,
        (generation.skills(), generation.skill_places()),
        config.limits.saved_skill_diagnostic_rows,
    )
    .await?;
    catalog::warn_unobtainable_skills(generation);
    catalog::register(&database, generation.items()).await?;
    Ok(database)
}

/// Reads the publication once, before the simulation exists.
async fn load_population(
    database: &Database,
    generation: &mut Generation,
    folder: &std::path::Path,
) -> Result<(), StartError> {
    let content = folder.join("content");
    if content.join("monsters.toml").is_file() || content.join("spawns.toml").is_file() {
        info!("using PostgreSQL for monsters and spawn areas, ignoring monsters.toml and spawns.toml");
    }
    let published = database.population(&generation.name, None).await?;
    activate_population(generation, published)
}

fn activate_population(generation: &mut Generation, published: Option<Population>) -> Result<(), StartError> {
    let Some(Population {
        revision,
        monsters,
        rows,
    }) = published
    else {
        if generation.name == SEEDED_GENERATION {
            return Err(StartError::MissingPopulation);
        }
        info!(generation = %generation.name, "no published monsters for this generation");
        return Ok(());
    };
    generation
        .apply_population(&monsters, &rows)
        .map_err(|source| StartError::Population { revision, source })?;
    if generation.name == SEEDED_GENERATION && (generation.monsters.is_empty() || generation.spawns.is_empty()) {
        return Err(StartError::EmptyPopulation { revision });
    }
    info!(
        revision,
        species = generation.monsters.len(),
        zones = generation.spawns.len(),
        "published population loaded"
    );
    Ok(())
}

type Registering = (
    watch::Receiver<Registration>,
    oneshot::Receiver<storage::RunId>,
    watch::Sender<Presence>,
    Admission,
    JoinHandle<Outcome>,
);

fn publish_local_run(run: storage::RunId) {
    use std::io::Write;

    let Some(path) = std::env::var_os("MU_JOINT_RUN_FILE").map(PathBuf::from) else {
        return;
    };
    if let Err(error) = std::fs::File::create_new(&path).and_then(|mut file| write!(file, "{run}")) {
        tracing::warn!(path = %content::diagnostic_path(&path), %error, "cannot identify this run to mu-login");
    }
}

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
    let (admission, renewals) = Admission::new(config.registry.close_after());
    let task = tokio::spawn(registry.run_with_owner(shutdown, Some(renewals), move |run| {
        let _ = ready.send(run);
    }));
    (registration_seen, owner, presence, admission, task)
}

impl Program<'_> {
    async fn wait_for_a_reason(
        &mut self,
        lines: &mut Lines,
        registry: &mut JoinHandle<Outcome>,
        watch: impl Future<Output = Failure>,
    ) -> StopReason {
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        let mut confirmation = Confirmation::Idle;
        let mut countdown = Countdown::new(self.config.shutdown.longest_countdown());
        tokio::pin!(watch);
        loop {
            let reply = tokio::select! {
                () = &mut termination => return StopReason::Signal,
                ended = &mut *registry => return stop_for(ended),
                failure = &mut watch => return StopReason::Crash(failure),
                reply = self.next_reply(lines, &mut countdown, &mut confirmation) => reply,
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
        confirmation: &mut Confirmation,
    ) -> Reply {
        let registration = self.registration.clone();
        let interactive_limit = (lines.is_interactive() && countdown.remaining().is_none())
            .then(|| self.config.shutdown.longest_countdown());
        let failed = self
            .server
            .as_ref()
            .map(|server| server.presence.database_failure())
            .unwrap_or_default();
        let vip_pending = self.vip_job.is_some();
        let interactive = lines.is_interactive();
        // A pending reload reads on, so that a second one is refused at once.
        let reads_on = interactive || !vip_pending || (self.reloads.is_pending() && self.held.is_none());
        let request = tokio::select! {
            result = wait_vip_job(&mut self.vip_job), if vip_pending => {
                self.vip_job = None;
                self.vip_grant_pending = false;
                return Reply::Answer(result);
            }
            seconds = countdown.next_notice(self.config.shutdown.notice_last_seconds) => return self.notify_or_stop(seconds),
            () = failed.cancelled() => return Reply::Stop(StopReason::Crash(Failure::DatabaseTaskPanicked)),
            Ok(()) = self.registration.changed(), if self.server.is_none() && countdown.remaining().is_none() => {
                return self.open_if_registered()
            }
            reply = self.admission.update(self.server.as_ref(), &self.presence, &registration), if self.server.is_some() && countdown.remaining().is_none() => return reply,
            request = confirmation.checked(&registration) => request,
            answer = self.reloads.answer() => return Reply::Answer(answer),
            line = next_line(&mut self.held, lines, vip_pending), if reads_on => {
                self.take_line(line, confirmation, interactive_limit, !interactive && vip_pending)
            }
        };
        match request {
            Request::Execute(command) => self.execute(command, countdown).await,
            Request::Respond(reply) => reply,
        }
    }

    fn take_line(
        &mut self,
        line: String,
        confirmation: &mut Confirmation,
        interactive_limit: Option<Duration>,
        behind_vip: bool,
    ) -> Request {
        if behind_vip && waits_for_vip(&line) {
            self.held = Some(line);
            return Request::Respond(Reply::Continue);
        }
        confirmation.request(&line, interactive_limit, &self.database)
    }

    /// What a pending `reload` still has to say when the program ends.
    fn report_reload(&mut self, reason: &StopReason, lines: &mut Lines) {
        let panicked = matches!(reason, StopReason::Crash(Failure::WorldPanicked));
        let closed = self.closed_reload.take();
        if let Some(answer) = closed.or_else(|| self.reloads.stop(panicked)) {
            lines.answer(Some(answer));
        }
    }

    fn notify_or_stop(&self, seconds: Option<u64>) -> Reply {
        let Some(seconds) = seconds else {
            return Reply::Stop(StopReason::Shutdown);
        };
        self.announce_countdown(seconds);
        Reply::Continue
    }

    fn open_if_registered(&mut self) -> Reply {
        if *self.registration.borrow_and_update() != Registration::Registered {
            return Reply::Continue;
        }
        let Ok(run) = self.owner.try_recv() else {
            return Reply::Stop(StopReason::RegistryFailed);
        };
        let services = Services::new(
            &self.config,
            self.presence.clone(),
            self.database.clone(),
            (self.simulation.handle.clone(), run),
            self.game.clone(),
        );
        match Server::start(&self.config, services, self.connections.clone()) {
            Ok(server) => {
                publish_local_run(run);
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

    async fn stop_with_deadline(
        self,
        reason: &StopReason,
        registry: JoinHandle<Outcome>,
        shutdown: &CancellationToken,
        timeout: Duration,
    ) -> Result<(), StartError> {
        let world = self.simulation.handle.clone();
        // Keep the simulation alive until the cached names have been reported.
        let stop = self.stop(reason, registry, shutdown, timeout);
        tokio::pin!(stop);
        match tokio::time::timeout(timeout, &mut stop).await {
            Ok(result) => result,
            Err(_) => {
                for character in world.players() {
                    tracing::error!(%character, reason = reason.name(), "character still in the world at shutdown deadline");
                }
                Err(StartError::ShutdownTimeout(timeout.as_secs()))
            }
        }
    }

    async fn stop(
        mut self,
        reason: &StopReason,
        registry: JoinHandle<Outcome>,
        shutdown: &CancellationToken,
        timeout: Duration,
    ) -> Result<(), StartError> {
        self.cancel_vip_job();
        self.admission.stop();
        self.presence.send_replace(Presence::CLOSED);
        let database_failure = self.server.as_ref().map(|server| server.presence.database_failure());
        if let Some(server) = self.server.take() {
            if matches!(reason, StopReason::Crash(_)) || reason.registry_is_done() {
                server.presence.stop_reading_simulation();
            }
            server.stop(timeout).await;
        }
        // A stuck native thread cannot be joined. The process exits after the database drains.
        let joined = if matches!(reason, StopReason::Crash(Failure::WorldStalled { .. })) {
            drop(self.simulation);
            true
        } else {
            self.simulation.stop().await
        };
        shutdown.cancel();
        if !reason.registry_is_done() {
            finish_registry(registry).await?;
        }
        if !joined {
            return Err(Failure::WorldPanicked.into());
        }
        if database_failure.is_some_and(|failed| failed.is_cancelled()) {
            return Err(Failure::DatabaseTaskPanicked.into());
        }
        Ok(())
    }

    fn cancel_vip_job(&mut self) {
        if let Some(job) = self.vip_job.take() {
            job.abort();
            if self.vip_grant_pending {
                tracing::warn!("VIP grant interrupted; its outcome is unknown; check status before retrying");
            }
        }
    }

    async fn execute(&mut self, command: Command, countdown: &mut Countdown) -> Reply {
        match command {
            Command::Status => Reply::Answer(self.status(countdown)),
            Command::Panel => Reply::Panel(WorldPanel::new(self)),
            Command::Players => Reply::Answer(self.players()),
            Command::Reload => self.reloads.request().map_or(Reply::Continue, Reply::Answer),
            Command::Trace(order) => match &mut self.server {
                Some(server) => Reply::Answer(server.trace(order).await),
                None => Reply::Answer("the world is not accepting connections yet".to_owned()),
            },
            command @ (Command::VipStatus { .. } | Command::VipGrant { .. }) => {
                if self.vip_job.is_some() {
                    return Reply::Answer("a VIP operation is already pending".to_owned());
                } else {
                    self.start_vip_job(command);
                }
                Reply::Continue
            }
            Command::Shutdown { after: None } | Command::Quit => Reply::Stop(StopReason::Quit),
            Command::Shutdown { after: Some(after) } => self.start_countdown(countdown, after).await,
            Command::Help => Reply::Answer(runtime::help_text(command::COMMANDS)),
        }
    }

    fn start_vip_job(&mut self, command: Command) {
        self.vip_grant_pending = matches!(command, Command::VipGrant { .. });
        let job = VipConsole {
            database: self.database.clone(),
            vip: self.vip.clone(),
            world: storage::WorldId::new(self.config.world.id),
            presence: self.server.as_ref().map(|server| server.presence.clone()),
        };
        let timeout = Duration::from_secs(self.config.database.acquire_seconds.get());
        self.vip_job = Some(tokio::spawn(async move {
            let grant = matches!(command, Command::VipGrant { .. });
            match tokio::time::timeout(timeout, job.run(command)).await {
                Ok(answer) => answer,
                Err(_) if grant => {
                    "VIP grant timed out; its outcome is unknown; check status before retrying".to_owned()
                }
                Err(_) => "VIP status timed out".to_owned(),
            }
        }));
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
        // Decided before any wait, and kept here in case a signal drops this future.
        self.closed_reload = self.reloads.close();
        self.admission.stop();
        self.presence
            .send_modify(|current| current.is_accepting_players = false);
        if let Some(server) = &mut self.server {
            server.stop_accepting().await;
            self.announce_countdown(after.as_secs());
        }
        info!(seconds = after.as_secs(), "the world stops after the countdown");
        let stopping = format!("stopping in {} s", after.as_secs());
        Reply::Answer(match self.closed_reload.take() {
            Some(cancelled) => format!("{cancelled}\n{stopping}"),
            None => stopping,
        })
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

/// The line held back, once nothing runs ahead of it, or the next one typed.
async fn next_line(held: &mut Option<String>, lines: &mut Lines, vip_pending: bool) -> String {
    if !vip_pending && let Some(line) = held.take() {
        return line;
    }
    lines.next().await
}

/// VIP orders keep their order, and the end of the input does not overtake them.
fn waits_for_vip(line: &str) -> bool {
    matches!(
        command::parse_command(line),
        Some(Ok(Command::VipStatus { .. }
            | Command::VipGrant { .. }
            | Command::Quit
            | Command::Shutdown { after: None }))
    )
}

async fn finish_registry(registry: JoinHandle<Outcome>) -> Result<(), StartError> {
    match registry.await {
        Ok(Outcome::Stopped) => Ok(()),
        Ok(Outcome::Replaced) => Err(Failure::Replaced.into()),
        Ok(Outcome::CleanupFailed(problem)) => Err(StartError::Cleanup(problem)),
        Ok(Outcome::Refused(problem)) => Err(StartError::Announcement(problem)),
        Err(_) => Err(StartError::RegistryStopped),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ending_but_asked_is_a_failure_exit_code() {
        assert!(StopReason::Quit.into_result().is_ok());
        for end in [
            StopReason::Replaced,
            StopReason::Crash(Failure::WorldPanicked),
            StopReason::Crash(Failure::DatabaseTaskPanicked),
            StopReason::Crash(Failure::WorldStalled { last_message: "walk" }),
            StopReason::RegistryFailed,
        ] {
            assert!(end.into_result().is_err());
        }
    }

    #[cfg(feature = "obfuscation")]
    fn database_generation() -> Generation {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../config/mu-world.example.toml");
        let config = config::load(&file).expect("the example configuration should load");
        config
            .load_database_generation()
            .expect("the example generation should load")
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn only_the_seeded_generation_cannot_start_without_a_publication() {
        let mut generation = database_generation();
        let error = activate_population(&mut generation, None).expect_err("season-1 is seeded");
        assert!(error.to_string().contains("season-1"), "{error}");
        generation.name = "another".to_owned();
        activate_population(&mut generation, None).expect("a generation without monsters");
        assert!(generation.monsters.is_empty());
        assert!(generation.spawns.is_empty());
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn an_empty_publication_cannot_silently_remove_all_season_one_monsters() {
        let empty = Population {
            revision: 8,
            monsters: "[]".to_owned(),
            rows: "[]".to_owned(),
        };
        let error = activate_population(&mut database_generation(), Some(empty)).expect_err("empty catalog");
        assert!(error.to_string().contains("revision 8"), "{error}");
    }

    #[cfg(feature = "obfuscation")]
    #[test]
    fn a_broken_publication_stops_the_start_naming_its_revision() {
        let broken = Population {
            revision: 7,
            monsters: "[]".to_owned(),
            rows: "not json".to_owned(),
        };
        let error = activate_population(&mut database_generation(), Some(broken)).expect_err("broken rows");
        assert!(error.to_string().contains("revision 7"), "{error}");
    }
}

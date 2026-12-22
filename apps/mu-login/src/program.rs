//! Wires the configuration, the server and the console together.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use protocol::{ClientLayer, Plain};
use runtime::{Console, Limits, Lines, Service, Stats, Transport};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::accounts;
use crate::characters;
use crate::command::{self, Command};
use crate::config::{self, ClientConfig, Config, ConfigError};
use crate::directory::Directory;
use crate::item_history;
use crate::listing::ListingRules;
use crate::refresh;
use crate::reload;
use crate::report;
use crate::session::LoginSession;
use crate::startup::Startup;
use crate::store::{Store, StoreError};

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Log(#[from] runtime::LogError),
    #[error(transparent)]
    Database(#[from] StoreError),
    #[error("cannot listen on {address}: {source}")]
    Listen {
        address: std::net::SocketAddr,
        source: std::io::Error,
    },
}

const PROGRAM: &str = "mu-login";

struct Program {
    config_path: PathBuf,
    config: Config,
    directory: Arc<watch::Sender<Arc<Directory>>>,
    stats: Stats,
    #[cfg(feature = "panel")]
    traffic: crate::panel::Traffic,
    log: runtime::LogGuard,
    store: Option<Arc<Store>>,
}

enum Outcome {
    #[cfg(feature = "panel")]
    Panel,
    Nothing,
    Answer(String),
    Stop,
}

#[derive(Debug, Clone, Copy)]
enum StopReason {
    Quit,
    Signal,
}

impl StopReason {
    fn name(self) -> &'static str {
        match self {
            Self::Quit => "quit",
            Self::Signal => "signal",
        }
    }
}

/// Runs until `quit`, Ctrl+C or the terminate signal. Without a console the server keeps running.
pub async fn run(config_path: PathBuf) -> Result<(), StartError> {
    let (program, listener, receiver, console) = prepare(config_path).await?;
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(start_serving(&program, listener, receiver, shutdown.clone()));
    let refresher = start_refreshing(&program, shutdown.clone());
    let purger = start_purging(&program, shutdown.clone());
    let cleaner = start_cleaning(&program, shutdown.clone());
    let mut lines = console.start();
    let reason = program.wait_for_the_end(&mut lines).await;
    stop(reason, &shutdown, server).await;
    let _ = refresher.await;
    if let Some(purger) = purger {
        let _ = purger.await;
    }
    if let Some(cleaner) = cleaner {
        let _ = cleaner.await;
    }
    announce_stopped();
    lines.close();
    Ok(())
}

async fn stop(reason: StopReason, shutdown: &CancellationToken, server: JoinHandle<()>) {
    info!(reason = reason.name(), "stopping");
    shutdown.cancel();
    let _ = server.await;
}

fn announce_stopped() {
    info!("stopped");
}

type Prepared = (Program, TcpListener, watch::Receiver<Arc<Directory>>, Console);

async fn prepare(config_path: PathBuf) -> Result<Prepared, StartError> {
    let config = config::load(&config_path)?;
    let listener = bind(&config).await?;
    let (console, log) = open_console_and_log(&config)?;
    warn_about_open_files(config.limits.connections);
    announce_listening(&config);
    announce_help();
    let store = open_store(&config).await?;
    let (directory, receiver) = watch::channel(Arc::new(Directory::new(Vec::new())));
    let directory = Arc::new(directory);
    let program = Program {
        config_path,
        directory,
        stats: Stats::default(),
        #[cfg(feature = "panel")]
        traffic: crate::panel::Traffic::new(config.worlds.panel_request_rows),
        config,
        log,
        store,
    };
    Ok((program, listener, receiver, console))
}

fn announce_listening(config: &Config) {
    info!(address = %config.client.listen, "listening");
}

async fn open_store(config: &Config) -> Result<Option<Arc<Store>>, StartError> {
    let store =
        Store::open(&config.database)?.map(|store| Arc::new(store.with_startup(config.worlds.startup_wait_seconds)));
    if let Some(store) = &store {
        store.settle_schema_at_start().await?;
    }
    if store.is_none() {
        warn!(
            variable = config.database.url_env,
            "the variable is not set: account and character commands are unavailable and no world is listed"
        );
    }
    Ok(store)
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
    #[cfg(feature = "panel")]
    let console = console.with_panel_history();
    let log = runtime::start_logging(PROGRAM, &runtime::LogSettings::from(&config.log), &console.log_sink())?;
    Ok((console, log))
}

async fn bind(config: &Config) -> Result<TcpListener, StartError> {
    let address = config.client.listen;
    let listener = TcpListener::bind(address)
        .await
        .map_err(|source| StartError::Listen { address, source })?;
    Ok(listener)
}

fn warn_about_open_files(connections: usize) {
    let allowed = runtime::open_files_limit().and_then(|limit| usize::try_from(limit).ok());
    if let Some(allowed) = allowed.filter(|allowed| *allowed < connections) {
        warn!(
            allowed,
            connections, "the system lets this process open fewer files than the connection limit"
        );
    }
}

fn start_refreshing(program: &Program, shutdown: CancellationToken) -> JoinHandle<()> {
    let Some(store) = program.store.clone() else {
        return tokio::spawn(async {});
    };
    let worlds = program.config.worlds;
    let rules = ListingRules {
        seen_within: Duration::from_secs(worlds.seen_within_seconds.get()),
        highest_code: program.config.highest_world_code(),
        full_worlds: worlds.full_worlds(),
    };
    let every = Duration::from_secs(worlds.refresh_seconds.get());
    tokio::spawn(refresh::keep_current(
        store,
        every,
        rules,
        Arc::clone(&program.directory),
        shutdown,
    ))
}

fn start_purging(program: &Program, shutdown: CancellationToken) -> Option<JoinHandle<()>> {
    let store = program.store.clone()?;
    let settings = program.config.characters;
    Some(tokio::spawn(async move {
        let _ = shutdown
            .run_until_cancelled(characters::keep_purging(&store, settings))
            .await;
    }))
}

fn start_cleaning(program: &Program, shutdown: CancellationToken) -> Option<JoinHandle<()>> {
    let store = program.store.clone()?;
    let settings = program.config.item_history;
    Some(tokio::spawn(async move {
        let _ = shutdown
            .run_until_cancelled(item_history::keep_cleaning(&store, settings))
            .await;
    }))
}

fn start_serving(
    program: &Program,
    listener: TcpListener,
    directory: watch::Receiver<Arc<Directory>>,
    shutdown: CancellationToken,
) -> impl Future<Output = ()> + Send + 'static {
    let service = Service {
        transport: Transport {
            layer: layer_for(&program.config.client),
            encrypted: false,
        },
        limits: Limits::from(&program.config.limits),
        stats: program.stats.clone(),
    };
    let launcher = program.config.client.launcher_version;
    let startup = program.store.as_ref().and_then(|store| store.startup()).cloned();
    let ready = startup.as_deref().map(Startup::ready);
    let current = directory.clone();
    #[cfg(feature = "panel")]
    let traffic = program.traffic.clone();
    let server = runtime::serve(
        listener,
        service,
        move |_, _| {
            let session = LoginSession::new(directory.clone(), launcher).with_startup(ready.clone());
            #[cfg(feature = "panel")]
            let session = session.with_traffic(traffic.clone());
            session
        },
        shutdown.clone(),
    );
    async move {
        if let Some(startup) = startup {
            tokio::join!(server, startup.wait(current, shutdown));
        } else {
            server.await;
        }
    }
}

#[cfg(feature = "obfuscation")]
fn layer_for(client: &ClientConfig) -> Arc<dyn ClientLayer> {
    if client.obfuscation {
        Arc::new(obfuscation::LoginLayer)
    } else {
        Arc::new(Plain)
    }
}

// The configuration already rejected `obfuscation = true` in a build without it.
#[cfg(not(feature = "obfuscation"))]
fn layer_for(_client: &ClientConfig) -> Arc<dyn ClientLayer> {
    Arc::new(Plain)
}

impl Program {
    async fn wait_for_the_end(&self, lines: &mut Lines) -> StopReason {
        // Listening for the whole loop, so a signal that arrives during a command is not lost.
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        loop {
            let line = tokio::select! {
                () = &mut termination => return StopReason::Signal,
                line = lines.next() => line,
            };
            let outcome = tokio::select! {
                () = &mut termination => return StopReason::Signal,
                outcome = self.handle(&line, lines) => outcome,
            };
            match outcome {
                #[cfg(feature = "panel")]
                Outcome::Panel => lines.show_panel(self.traffic.panel(self.directory.subscribe(), self.stats.clone())),
                Outcome::Stop => return StopReason::Quit,
                Outcome::Answer(text) => lines.answer(Some(text)),
                Outcome::Nothing => lines.answer(None),
            }
        }
    }

    async fn handle(&self, line: &str, lines: &mut Lines) -> Outcome {
        match command::parse_command(line) {
            Some(Ok(command)) => self.execute(command, lines).await,
            Some(Err(problem)) => Outcome::Answer(problem.to_string()),
            None => Outcome::Nothing,
        }
    }

    async fn execute(&self, command: Command, lines: &mut Lines) -> Outcome {
        match command {
            Command::Worlds => Outcome::Answer(report::describe_worlds(&self.directory.borrow())),
            Command::Status => Outcome::Answer(report::describe_status(&self.stats, self.log.lost_lines())),
            #[cfg(feature = "panel")]
            Command::Panel => Outcome::Panel,
            Command::Reload => {
                self.reload();
                Outcome::Nothing
            }
            Command::Account(account) => Outcome::Answer(accounts::run(self.store.as_deref(), account, lines).await),
            Command::RestoreCharacter { name } => Outcome::Answer(
                characters::restore(self.store.as_deref(), &name, self.config.characters.per_account).await,
            ),
            Command::Help => Outcome::Answer(runtime::help_text(command::COMMANDS)),
            Command::Quit => Outcome::Stop,
        }
    }

    fn reload(&self) {
        match reload::reload(&self.config_path, &self.config) {
            Ok(restart_needed) => announce_reload(&restart_needed),
            Err(error) => warn!(%error, "reload failed"),
        }
    }
}

fn announce_reload(restart_needed: &[&str]) {
    if restart_needed.is_empty() {
        announce_nothing_to_restart();
    } else {
        announce_restart_needed(restart_needed);
    }
}

fn announce_nothing_to_restart() {
    info!("the file is good; nothing changed that needs a restart");
}

fn announce_restart_needed(restart_needed: &[&str]) {
    info!(
        restart_to_apply = restart_needed.join(", "),
        "the file is good; a restart applies the changes"
    );
}

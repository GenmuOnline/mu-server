//! Wires the configuration, the server and the console together.

use std::path::PathBuf;
use std::sync::Arc;

use protocol::{ClientLayer, Plain};
use runtime::{Console, Limits, Lines, Service, Stats};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::accounts;
use crate::command::{self, Command};
use crate::config::{self, ClientConfig, Config, ConfigError};
use crate::directory::Directory;
use crate::reload::{self, Reload};
use crate::report;
use crate::session::LoginSession;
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
    directory: watch::Sender<Arc<Directory>>,
    stats: Stats,
    log: runtime::LogGuard,
    store: Option<Store>,
}

enum Outcome {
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
    let mut lines = console.start();
    let reason = program.wait_for_the_end(&mut lines).await;
    stop(reason, &shutdown, server).await;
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
    let store = open_store(&config)?;
    let (directory, receiver) = watch::channel(Arc::new(config.directory()));
    let program = Program {
        config_path,
        config,
        directory,
        stats: Stats::default(),
        log,
        store,
    };
    Ok((program, listener, receiver, console))
}

fn announce_listening(config: &Config) {
    info!(address = %config.client.listen, worlds = config.worlds.len(), "listening");
}

fn open_store(config: &Config) -> Result<Option<Store>, StartError> {
    let store = Store::open(&config.database)?;
    if store.is_none() {
        warn!(
            variable = config.database.url_env,
            "the variable is not set: the account commands do not work"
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

fn start_serving(
    program: &Program,
    listener: TcpListener,
    directory: watch::Receiver<Arc<Directory>>,
    shutdown: CancellationToken,
) -> impl Future<Output = ()> + Send + 'static {
    let service = Service {
        layer: layer_for(&program.config.client),
        limits: Limits::from(&program.config.limits),
        stats: program.stats.clone(),
    };
    let launcher = program.config.client.launcher_version;
    runtime::serve(
        listener,
        service,
        move |_| LoginSession::new(directory.clone(), launcher),
        shutdown,
    )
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
            Command::Reload => {
                self.reload();
                Outcome::Nothing
            }
            Command::Account(account) => Outcome::Answer(accounts::run(self.store.as_ref(), account, lines).await),
            Command::Help => Outcome::Answer(runtime::help_text(command::COMMANDS)),
            Command::Quit => Outcome::Stop,
        }
    }

    fn reload(&self) {
        match reload::reload(&self.config_path, &self.config) {
            Ok(reloaded) => self.publish(reloaded),
            Err(error) => warn!(%error, "reload failed; the previous list stays"),
        }
    }

    fn publish(
        &self,
        Reload {
            directory,
            restart_needed,
        }: Reload,
    ) {
        let worlds = directory.worlds().len();
        self.directory.send_replace(Arc::new(directory));
        announce_reload(worlds, &restart_needed);
    }
}

fn announce_reload(worlds: usize, restart_needed: &[&str]) {
    if restart_needed.is_empty() {
        info!(worlds, "reloaded");
    } else {
        announce_restart_needed(worlds, restart_needed);
    }
}

fn announce_restart_needed(worlds: usize, restart_needed: &[&str]) {
    info!(worlds, restart_to_apply = restart_needed.join(", "), "reloaded");
}

//! Wires the configuration, the server and the console together.

use std::path::PathBuf;
use std::sync::Arc;

use protocol::{ClientLayer, Plain};
use runtime::{Console, Limits, Lines, Output, Service, Stats};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::command::{self, Command};
use crate::config::{self, ClientConfig, Config, ConfigError};
use crate::directory::Directory;
use crate::reload::{self, Reload};
use crate::report;
use crate::session::LoginSession;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Log(#[from] runtime::LogError),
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
    output: Output,
}

enum Control {
    Continue,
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
pub async fn run(config_path: PathBuf, console: Console) -> Result<(), StartError> {
    let (program, listener, receiver) = prepare(config_path, &console.output()).await?;
    let shutdown = CancellationToken::new();
    let server = tokio::spawn(start_serving(&program, listener, receiver, shutdown.clone()));
    let reason = program.wait_for_the_end(console.start()).await;
    stop(reason, &shutdown, server).await;
    announce_stopped();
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

async fn prepare(
    config_path: PathBuf,
    output: &Output,
) -> Result<(Program, TcpListener, watch::Receiver<Arc<Directory>>), StartError> {
    let config = config::load(&config_path)?;
    let listener = bind(&config).await?;
    let log = runtime::start_logging(PROGRAM, &runtime::LogSettings::from(&config.log), output)?;
    warn_about_open_files(config.limits.connections);
    info!(address = %config.client.listen, worlds = config.worlds.len(), "listening");
    output.line("type `help` for the commands");
    let (directory, receiver) = watch::channel(Arc::new(config.directory()));
    let program = Program {
        config_path,
        config,
        directory,
        stats: Stats::default(),
        log,
        output: output.clone(),
    };
    Ok((program, listener, receiver))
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
    async fn wait_for_the_end(&self, mut lines: Lines) -> StopReason {
        // Listening for the whole loop, so a signal that arrives during a command is not lost.
        let termination = runtime::termination_requested();
        tokio::pin!(termination);
        loop {
            tokio::select! {
                () = &mut termination => return StopReason::Signal,
                line = lines.next() => if let Control::Stop = self.handle(&line) {
                    return StopReason::Quit;
                } else {
                    lines.answered();
                },
            }
        }
    }

    fn handle(&self, line: &str) -> Control {
        match command::parse_command(line) {
            Some(Ok(command)) => self.execute(command),
            Some(Err(unknown)) => {
                self.output.line(unknown);
                Control::Continue
            }
            None => Control::Continue,
        }
    }

    fn execute(&self, command: Command) -> Control {
        match command {
            Command::Worlds => self.output.line(report::describe_worlds(&self.directory.borrow())),
            Command::Status => self
                .output
                .line(report::describe_status(&self.stats, self.log.lost_lines())),
            Command::Reload => self.reload(),
            Command::Help => self.output.line(runtime::help_text(command::COMMANDS)),
            Command::Quit => return Control::Stop,
        }
        Control::Continue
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
